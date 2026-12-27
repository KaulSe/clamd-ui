//! AppKit draws the material under the transparent part of GPUI's Metal surface.
//! Keeping the surface on top preserves GPUI hit testing and keyboard focus.
use super::{Desktop, compact_layout, sidebar_width};
use crate::controls::{Action, Control, Kind};
use gpui_kit::{AnyWindowHandle, App, AsyncApp, Div, NativeView, Rgba, div, prelude::*, px};
use gpui_kit::{Context, Window};
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject, sel,
};
use objc2::{MainThreadMarker, available};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSButton, NSControl, NSSwitch, NSTintProminence,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBox, NSBoxType, NSColor, NSGlassEffectView, NSTitlePosition,
    NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSObject, NSString};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
};

pub fn supported() -> bool {
    available!(macos = 26.0)
}

fn layout(glass: &NSGlassEffectView, window: &Window) {
    let inset = 9.;
    let width = f64::from(sidebar_width(compact_layout(window)));
    let height = f64::from(f32::from(window.viewport_size().height));
    glass.setFrame(NSRect::new(
        NSPoint::new(inset, inset),
        NSSize::new(width - 2. * inset, (height - 2. * inset).max(0.)),
    ));
}

pub fn install(window: &mut Window, cx: &mut Context<Desktop>) -> bool {
    if !supported() {
        return false;
    }
    let Some(main_thread) = MainThreadMarker::new() else {
        return false;
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return false;
    };
    // SAFETY: GPUI lends its live AppKit NSView for this call on the main thread.
    // The parent retains its children and we never reparent or remove GPUI's view.
    let renderer = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let Some(parent) = (unsafe { renderer.superview() }) else {
        return false;
    };
    // Give the material a system-colored base so bright desktops don't wash out
    // the foreground in dark mode. AppKit resolves the color on appearance changes.
    let backdrop = NSBox::new(main_thread);
    backdrop.setBoxType(NSBoxType::Custom);
    backdrop.setTitlePosition(NSTitlePosition::NoTitle);
    backdrop.setBorderWidth(0.);
    backdrop.setFillColor(&NSColor::windowBackgroundColor().colorWithAlphaComponent(0.82));
    backdrop.setFrame(parent.bounds());
    backdrop.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    parent.addSubview_positioned_relativeTo(&backdrop, NSWindowOrderingMode::Below, Some(renderer));

    let glass = NSGlassEffectView::new(main_thread);
    glass.setCornerRadius(23.);
    layout(&glass, window);
    parent.addSubview_positioned_relativeTo(&glass, NSWindowOrderingMode::Below, Some(renderer));
    cx.observe_window_bounds(window, move |_, window, _| layout(&glass, window))
        .detach();
    true
}

struct Handler {
    app: AsyncApp,
    window: AnyWindowHandle,
    action: RefCell<Action>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ClamdUIControlTarget"]
    #[ivars = Handler]
    struct Target;

    impl Target {
        #[unsafe(method(activate:))]
        fn activate(&self, _sender: &AnyObject) {
            let handler = self.ivars();
            let window = handler.window;
            let action = handler.action.borrow().clone();
            // AppKit may be tracking a press inside GPUI's event dispatch.
            // Reenter the app only after the native action returns.
            handler.app.spawn(async move |cx| {
                let _ = window.update(cx, |_, window, cx| action(&(), window, cx));
            }).detach();
        }
    }
);

struct MountedControl {
    view: NativeView,
    target: Retained<Target>,
    control: Retained<NSControl>,
    width: f32,
    height: f32,
}

fn native_color(color: Rgba) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(color.r.into(), color.g.into(), color.b.into(), 1.)
}

fn mount(spec: &Control, window: &mut Window, cx: &mut App) -> Option<MountedControl> {
    let mtm = MainThreadMarker::new()?;
    let control: Retained<NSControl> = if let Kind::Switch(_) = spec.kind {
        NSSwitch::new(mtm).into_super()
    } else {
        let button = NSButton::new(mtm);
        button.setTitle(&NSString::from_str(&spec.label));
        button.setBezelStyle(NSBezelStyle::Glass);
        button.setBorderShape(objc2_app_kit::NSControlBorderShape::Capsule);
        if spec.kind == Kind::Primary {
            button.setBezelColor(Some(&native_color(gpui_kit::rgb(0x0869cc))));
            button.setTintProminence(NSTintProminence::Primary);
        }
        if spec.kind == Kind::Danger {
            button.setHasDestructiveAction(true);
            button.setContentTintColor(Some(&NSColor::systemRedColor()));
        }
        button.into_super()
    };
    control.setAccessibilityLabel(Some(&NSString::from_str(&spec.label)));
    control.setWantsLayer(true);
    let size = control.intrinsicContentSize();
    let (width, height) = match spec.kind {
        Kind::Switch(_) => (size.width, size.height),
        _ => (size.width.max(72.), 34.),
    };
    let handler = Handler {
        app: cx.to_async(),
        window: Window::window_handle(window),
        action: RefCell::new(spec.action.clone()),
    };
    let target = Target::alloc(mtm).set_ivars(handler);
    // SAFETY: NSObject initializes the allocated subclass, and the target
    // implements activate: with AppKit's single-sender action signature.
    let target: Retained<Target> = unsafe { msg_send![super(target), init] };
    unsafe {
        control.setTarget(Some(&target));
        control.setAction(Some(sel!(activate:)));
    }
    // SAFETY: The new NSControl is an unattached NSView. NativeView retains
    // and lays it out. MountedControl keeps its non-owning target alive.
    let view = unsafe { NativeView::new(NonNull::from(&*control).cast(), window, cx).ok()? };
    Some(MountedControl {
        view,
        target,
        control,
        width: width as f32,
        height: height as f32,
    })
}

pub fn control(spec: &Control, window: &mut Window, cx: &mut App) -> Option<Div> {
    let state =
        window.use_keyed_state(spec.label.clone(), cx, |window, cx| mount(spec, window, cx));
    let mounted = state.read(cx).as_ref()?;
    mounted.target.ivars().action.replace(spec.action.clone());
    mounted.control.setEnabled(spec.kind != Kind::Loading);
    if let Kind::Switch(on) = spec.kind {
        mounted
            .control
            .downcast_ref::<NSSwitch>()?
            .setState(on.into());
    }
    // NativeView punches a rectangular opening in GPUI's layer. Match the
    // surface visible at the rounded corners of the native control.
    let fill = match spec.kind {
        Kind::Dismiss => spec.palette.tint,
        _ => spec.palette.surface,
    };
    if let Some(layer) = mounted.control.layer() {
        layer.setBackgroundColor(Some(&native_color(fill).CGColor()));
    }
    Some(
        div().w(px(mounted.width)).h(px(mounted.height)).child(
            mounted
                .view
                .clone()
                .into_element()
                .tab_stop(spec.kind != Kind::Loading),
        ),
    )
}

use objc2::AnyThread;
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSFont, NSGradient, NSTrackingArea, NSTrackingAreaOptions,
    NSWindow, NSWindowStyleMask,
};
use std::rc::Rc;

struct ScanHover {
    app: AsyncApp,
    window: AnyWindowHandle,
    inside: Cell<bool>,
    highlight: Cell<f32>,
}

impl ScanHover {
    fn set_inside(&self, inside: bool) {
        if self.inside.replace(inside) != inside {
            let window = self.window;
            self.app
                .spawn(async move |cx| {
                    let _ = window.update(cx, |_, window, _| window.refresh());
                })
                .detach();
        }
    }
}

define_class!(
    #[unsafe(super(NSButton))]
    #[ivars = ScanHover]
    #[thread_kind = MainThreadOnly]
    #[name = "ClamdUIScanButton"]
    struct ScanButton;

    impl ScanButton {
        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event: &AnyObject) { self.ivars().set_inside(true); }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &AnyObject) { self.ivars().set_inside(false); }

        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            let diameter = self.bounds().size.width;
            let circle = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
                NSPoint::new(1., 1.), NSSize::new(diameter - 2., diameter - 2.)));
            let hover = f64::from(self.ivars().highlight.get());
            let (top, bottom) = if self.isHighlighted() { (0x0758a8, 0x064caa) }
                else { (0x2cbfe9, 0x0758c9) };
            if let Some(fill) = NSGradient::initWithStartingColor_endingColor(
                NSGradient::alloc(), &native_color(gpui_kit::rgb(top)),
                &native_color(gpui_kit::rgb(bottom))) {
                fill.drawInBezierPath_angle(&circle, 78. - 12. * hover);
            }
            // Fade a soft reflection across the upper edge, keeping the label stationary.
            if let Some(sheen) = NSGradient::initWithStartingColor_endingColor(
                NSGradient::alloc(), &NSColor::whiteColor().colorWithAlphaComponent(0.08 + 0.24 * hover),
                &NSColor::whiteColor().colorWithAlphaComponent(0.)) {
                sheen.drawInBezierPath_relativeCenterPosition(&circle, NSPoint::new(-0.3 + 0.35 * hover, -0.95));
            }
            NSColor::whiteColor().colorWithAlphaComponent(0.68 + 0.26 * hover).setStroke();
            circle.setLineWidth(2.);
            circle.stroke();
            // Let AppKit draw the label and focus feedback.
            unsafe { let _: () = msg_send![super(self), drawRect: dirty]; }
        }
    }
);

pub struct ScanWindow {
    panel: Retained<NSWindow>,
    button: Retained<ScanButton>,
    _target: Retained<Target>,
}

impl Drop for ScanWindow {
    fn drop(&mut self) {
        if let Some(parent) = self.panel.parentWindow() {
            parent.removeChildWindow(&self.panel);
        }
        self.panel.orderOut(None);
    }
}

impl ScanWindow {
    pub fn sync(
        desktop: &mut Desktop,
        window: &mut Window,
        diameter: f32,
        cx: &mut Context<Desktop>,
    ) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
            return;
        };
        // GPUI owns the live renderer for the duration of this render.
        let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        let Some(parent) = view.window() else { return };
        let frame = parent.frame();
        let size = f64::from(diameter);
        let y = frame.origin.y - size / 2.;
        // Use the in-window control when the Dock or screen edge would cover it.
        if window.is_fullscreen()
            || parent
                .screen()
                .is_none_or(|screen| y < screen.visibleFrame().origin.y)
        {
            desktop.scan_window = None;
            return;
        }
        let x = frame.origin.x
            + (frame.size.width + f64::from(sidebar_width(compact_layout(window))) - size) / 2.;
        let bounds = NSRect::new(NSPoint::new(x.round(), y), NSSize::new(size, size));
        let configured = desktop.preset_configured();
        let title = desktop.scan_title();
        let label = desktop.scan_label();
        let floating = desktop
            .scan_window
            .get_or_insert_with(|| Self::new(&parent, bounds, window, cx));
        let hover = floating.button.ivars();
        let amount = super::scan_highlight(hover.inside.get(), window, cx);
        if hover.highlight.replace(amount) != amount {
            NSView::setNeedsDisplay(&floating.button, true);
        }
        if floating.panel.frame() != bounds {
            floating.panel.setFrame_display(bounds, true);
        }
        floating.button.setTitle(&NSString::from_str(label));
        let font_size = if label == "Scan" { 19. } else { size * 0.145 };
        floating
            .button
            .setFont(Some(&NSFont::boldSystemFontOfSize(font_size)));
        let verb = if configured { "Start" } else { "Configure" };
        floating
            .button
            .setAccessibilityLabel(Some(&NSString::from_str(&format!("{verb} {}", title))));
    }

    fn new(parent: &NSWindow, frame: NSRect, window: &Window, cx: &mut Context<Desktop>) -> Self {
        let mtm = parent.mtm();
        // This borderless child is retained by ScanWindow and follows the parent
        // through moves and minimization. AppKit must not release it on close.
        let panel = unsafe {
            let panel = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            );
            panel.setReleasedWhenClosed(false);
            panel
        };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        let allocated = ScanButton::alloc(mtm).set_ivars(ScanHover {
            app: cx.to_async(),
            window: Window::window_handle(window),
            inside: Cell::new(false),
            highlight: Cell::new(0.),
        });
        // Initialize the NSButton superclass with the child window’s content bounds.
        let button: Retained<ScanButton> = unsafe {
            msg_send![super(allocated), initWithFrame: NSRect::new(NSPoint::new(0.,0.), frame.size)]
        };
        // The button owns the tracking area and implements both tracking selectors.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                button.bounds(),
                NSTrackingAreaOptions::MouseEnteredAndExited
                    | NSTrackingAreaOptions::ActiveAlways
                    | NSTrackingAreaOptions::InVisibleRect,
                Some(&button),
                None,
            )
        };
        button.addTrackingArea(&tracking);
        button.setBordered(false);
        button.setContentTintColor(Some(&NSColor::whiteColor()));
        let action: Action = Rc::new(cx.listener(|s, _, _, cx| {
            if matches!(s.page, "Overview" | "Scan") {
                s.start_preset();
                cx.notify();
            }
        }));
        let target = Target::alloc(mtm).set_ivars(Handler {
            app: cx.to_async(),
            window: Window::window_handle(window),
            action: RefCell::new(action),
        });
        // The target implements activate: and lives as long as the button.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        panel.setContentView(Some(&button));
        unsafe {
            button.setTarget(Some(&target));
            button.setAction(Some(sel!(activate:)));
            parent.addChildWindow_ordered(&panel, NSWindowOrderingMode::Above);
        }
        Self {
            panel,
            button,
            _target: target,
        }
    }
}
