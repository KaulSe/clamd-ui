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
}

type Action = Rc<dyn Fn(&(), &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Control {
    label: SharedString,
    kind: Kind,
    palette: Palette,
    action: Action,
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
        }
    }
}

impl Control {
    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    fn element(self) -> AnyElement {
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
            .rounded(px(9.))
            .h(px(34.))
            .px_4()
            .on_click(move |_, window, cx| action(&(), window, cx));
        match self.kind {
            Kind::Files => button.px_3().h(px(38.)).icon(IconName::File),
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
        wrapper.child(self.element())
    }
}
