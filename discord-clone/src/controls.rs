//! Small shared controls: a text button, a text field and an on/off switch.

use runtime_core::{
    pressable, rx, signal, ui, AlignItems, Element, FlexDirection, IntoElement, JustifyContent, Position, Signal,
    StyleRules, Tokenized, TouchPhase, TouchResponse,
};

use crate::icon_button::{IconButton, IconButtonSize};
use crate::style_helpers::{col, px, rounded};
use crate::styles::{ButtonLabel, ButtonLabelLine};
use crate::theme;

pub use crate::styles::ButtonBoxKind as ButtonKind;

/// A text button in one of the theme's button colours. `on_press` runs on
/// release, and on Enter or Space while the button has the focus.
pub fn button_view(label: &str, kind: ButtonKind, on_press: impl Fn() + 'static) -> Element {
    let label = label.to_string();
    text_button(None, kind, move || label.clone(), on_press)
}

/// The same button with a label that reads its state on every render — for
/// buttons whose text flips while the action is in flight ("Saving…" vs
/// "Save") — and a `test_id` for the Robot tools.
pub fn button_view_live(
    test_id: &'static str,
    kind: ButtonKind,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> Element {
    text_button(Some(test_id), kind, label, on_press)
}

fn text_button(
    test_id: Option<&'static str>,
    kind: ButtonKind,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> Element {
    let hovered = signal(false);
    // A pill answers the pointer with its fill; a link has none, so a line
    // comes under it.
    let line = rx!(if hovered.get() && matches!(kind, ButtonKind::Link) {
        ButtonLabelLine::Under
    } else {
        ButtonLabelLine::None
    });
    let text = ui! { text(style = ButtonLabel().kind(button_label_kind(kind)).line(line)) { move || label() } };
    let button = pressable(vec![text], on_press)
        .on_hover(move |over| hovered.set(over))
        .with_style(crate::styles::ButtonBox().kind(kind));
    match test_id {
        Some(id) => button.test_id(id).into_element(),
        None => button.into_element(),
    }
}

/// A dialog's close button, in the top right corner of its card.
pub fn modal_close_button(on_press: impl Fn() + 'static) -> Element {
    ui! {
        view(style = StyleRules {
            position: Some(Position::Absolute),
            right: Some(px(12.0)),
            top: Some(px(12.0)),
            ..Default::default()
        }) {
            IconButton(label = "Close", glyph = icons_lucide::X, size = IconButtonSize::Large, on_press = on_press)
        }
    }
}

/// The `ButtonLabel` colour for a box kind, so the text always matches its
/// pill (the framework's `text` nodes do not inherit their parent's colour).
pub fn button_label_kind(kind: ButtonKind) -> crate::styles::ButtonLabelKind {
    match kind {
        ButtonKind::Primary => crate::styles::ButtonLabelKind::Primary,
        ButtonKind::Secondary => crate::styles::ButtonLabelKind::Secondary,
        ButtonKind::Destructive => crate::styles::ButtonLabelKind::Destructive,
        ButtonKind::DestructiveConfirm => crate::styles::ButtonLabelKind::DestructiveConfirm,
        ButtonKind::Link => crate::styles::ButtonLabelKind::Link,
    }
}

/// A text input bound to `value` both ways: it shows `value`, and every
/// keystroke writes back into it (`value =` alone only fills the box).
pub fn text_field(value: Signal<String>, placeholder: &str, style: StyleRules) -> Element {
    let placeholder = placeholder.to_string();
    ui! {
        text_input(
            value = value,
            on_change = move |v: String| value.set(v),
            placeholder = placeholder,
            style = style,
        )
    }
}

/// An on/off switch showing `on`. When `enabled` is false it is greyed out
/// and ignores taps; otherwise a tap runs `on_tap`.
pub fn toggle(on: bool, enabled: bool, on_tap: impl Fn() + 'static) -> Element {
    ui! {
        view(style = StyleRules {
            width: Some(px(40.0)),
            height: Some(px(24.0)),
            padding_left: Some(px(3.0)),
            padding_right: Some(px(3.0)),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            justify_content: Some(if on { JustifyContent::FlexEnd } else { JustifyContent::FlexStart }),
            flex_shrink: Some(Tokenized::Literal(0.0)),
            background: Some(col(if on { theme::SUCCESS } else { theme::BUTTON_SECONDARY })),
            opacity: Some(Tokenized::Literal(if enabled { 1.0 } else { 0.5 })),
            ..rounded(12.0)
        }) {
            view(style = StyleRules {
                width: Some(px(18.0)),
                height: Some(px(18.0)),
                background: Some(col(theme::TEXT_ON_ACCENT)),
                ..rounded(9.0)
            }) {}
        }
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended && enabled {
                on_tap();
            }
            TouchResponse::CONSUMED
        })
    }
}
