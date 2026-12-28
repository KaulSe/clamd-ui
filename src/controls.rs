use crate::ui::Palette;
use gpui_kit::{
    component::{
        IconName,
        button::{Button, ButtonVariants},
        switch::Switch,
    },
    prelude::*,
    *,
};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Standard,
    Primary,
    Files,
    Folder,
    Danger,
    Switch(bool),
    Loading,
    Dismiss,
}

pub type Action = Rc<dyn Fn(&(), &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Control {
    pub label: SharedString,
    pub kind: Kind,
    pub palette: Palette,
    pub action: Action,
    native: bool,
}

impl Palette {
    pub fn button(
        self,
        label: impl Into<SharedString>,
        action: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Control {
        let label = label.into();
        Control {
            label,
            palette: self,
            kind: Kind::Standard,
            action: Rc::new(action),
            native: true,
        }
    }
}

impl Control {
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    pub fn in_window(mut self) -> Self {
        self.native = false;
        self
    }

    fn fallback(self) -> AnyElement {
        let action = self.action;
        if let Kind::Switch(checked) = self.kind {
            return Switch::new(self.label.clone())
                .accessibility_label(self.label.clone())
                .checked(checked)
                .color(self.palette.accent)
                .on_change(move |_, window, cx| action(&(), window, cx))
                .into_any_element();
        }
        let button = Button::new(self.label.clone())
            .accessibility_label(self.label.clone())
            .label(self.label)
            .rounded(px(20.))
            .h(px(34.))
            .px_4()
            .on_click(move |_, window, cx| action(&(), window, cx));
        match self.kind {
            Kind::Files => button.primary().px_3().h(px(38.)).icon(IconName::File),
            Kind::Folder => button.px_3().h(px(38.)).icon(IconName::Folder),
            Kind::Danger => button.danger(),
            Kind::Primary => button.primary(),
            Kind::Loading => button.loading(true),
            _ => button,
        }
        .into_any_element()
    }
}

impl RenderOnce for Control {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let wrapper = div().flex_shrink_0();
        #[cfg(target_os = "macos")]
        if self.native
            && !matches!(self.kind, Kind::Files | Kind::Folder)
            && crate::glass::supported()
            && let Some(view) = crate::glass::control(&self, _window, _cx)
        {
            return wrapper.child(view);
        }
        wrapper.child(self.fallback())
    }
}
