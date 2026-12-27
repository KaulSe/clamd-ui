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
    NSAccessibility, NSBezelStyle, NSButton, NSCellImagePosition, NSControl, NSControlSize,
    NSImage, NSSwitch, NSTintProminence,
};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBox, NSBoxType, NSColor, NSGlassEffectView, NSTitlePosition,
    NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSObject, NSString};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{cell::RefCell, ptr::NonNull};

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
        if matches!(spec.kind, Kind::Files | Kind::Folder) {
            button.setControlSize(NSControlSize::Large);
            let name = if spec.kind == Kind::Files {
                "doc"
            } else {
                "folder"
            };
            let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                &NSString::from_str(name),
                None,
            );
            button.setImage(image.as_deref());
            button.setImagePosition(NSCellImagePosition::ImageLeading);
            button.setImageHugsTitle(true);
        }
        if matches!(spec.kind, Kind::Files | Kind::Primary) {
            button.setBezelColor(Some(&native_color(gpui_kit::rgb(0x007b6e))));
            button.setTintProminence(NSTintProminence::Primary);
        }
        if spec.kind == Kind::Danger {
            button.setHasDestructiveAction(true);
            button.setContentTintColor(Some(&NSColor::systemRedColor()));
        }
        button.into_super()
    };
    control.setAccessibilityLabel(Some(&NSString::from_str(&spec.name)));
    control.setWantsLayer(true);
    let size = control.intrinsicContentSize();
    let (width, height) = match spec.kind {
        Kind::Files | Kind::Folder => (size.width.max(140.), 38.),
        Kind::Preset => (size.width.max(106.), 34.),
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
    let state = window.use_keyed_state(spec.name.clone(), cx, |window, cx| mount(spec, window, cx));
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
        Kind::Files | Kind::Folder | Kind::Dismiss => spec.palette.tint,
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
