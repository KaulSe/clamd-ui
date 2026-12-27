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
    Preset,
    Danger,
    Switch(bool),
    Loading,
    Dismiss,
}

pub type Action = Rc<dyn Fn(&(), &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Control {
    pub label: SharedString,
    pub name: SharedString,
    pub kind: Kind,
    pub palette: Palette,
    pub action: Action,
    top_margin: bool,
}

impl Palette {
    pub fn button(
        self,
        label: impl Into<SharedString>,
        action: impl Fn(&(), &mut Window, &mut App) + 'static,
    ) -> Control {
        let label = label.into();
        Control {
            name: label.clone(),
            label,
            palette: self,
            kind: Kind::Standard,
            action: Rc::new(action),
            top_margin: false,
        }
    }
}

impl Control {
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    pub fn accessibility_label(mut self, name: String) -> Self {
        self.name = name.into();
        self
    }

    pub fn with_top_margin(mut self) -> Self {
        self.top_margin = true;
        self
    }

    fn fallback(self) -> AnyElement {
        let action = self.action;
        if let Kind::Switch(checked) = self.kind {
            return Switch::new("launch-at-login")
                .accessibility_label(self.name)
                .checked(checked)
                .color(self.palette.accent)
                .on_change(move |_, window, cx| action(&(), window, cx))
                .into_any_element();
        }
        let button = Button::new(self.label.clone())
            .label(self.label)
            .accessibility_label(self.name)
            .rounded(px(20.))
            .h(px(34.))
            .px_4()
            .on_click(move |_, window, cx| action(&(), window, cx));
        match self.kind {
            Kind::Files => button.primary().h(px(38.)).icon(IconName::File),
            Kind::Folder => button.h(px(38.)).icon(IconName::Folder),
            Kind::Preset => button.min_w(px(106.)).border_color(self.palette.line),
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
        let wrapper = div().flex_shrink_0().when(self.top_margin, |d| d.mt_3());
        #[cfg(target_os = "macos")]
        if crate::glass::supported()
            && let Some(view) = crate::glass::control(&self, _window, _cx)
        {
            return wrapper.child(view);
        }
        wrapper.child(self.fallback())
    }
}
