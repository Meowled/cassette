//! Small shared controls: a text button, a text field and an on/off switch.

use runtime_core::{
    rx, ui, AlignItems, Element, FlexDirection, JustifyContent, KeyEvent, KeyOutcome, Position, Signal, StyleRules,
    Tokenized, TouchPhase, TouchResponse,
};

use crate::icon_button::{IconButton, IconButtonSize};
use crate::style_helpers::{col, px, rounded};
use crate::text_button::TextButton;
use crate::theme;

pub use crate::text_button::ButtonKind;

/// A [`TextButton`] for call sites that build their buttons outside `ui!`.
pub fn button_view(label: &str, kind: ButtonKind, on_press: impl Fn() + 'static) -> Element {
    let label = label.to_string();
    ui! { TextButton(label = label, kind = kind, on_press = on_press) }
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
    ui! { TextButton(test_id = test_id, label = rx!(label()), kind = kind, on_press = on_press) }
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

/// For a one-line field's `on_key_down`: Enter on its own runs `act`. An Enter
/// that takes a word from an input method belongs to that word.
pub fn on_enter(act: impl Fn() + 'static) -> impl Fn(&KeyEvent) -> KeyOutcome + 'static {
    move |ev| {
        if ev.key == "Enter" && !(ev.shift || ev.ctrl || ev.alt || ev.meta || ev.composing) {
            act();
            KeyOutcome::PreventDefault
        } else {
            KeyOutcome::Default
        }
    }
}

/// For the `on_key_down` of a focusable view that acts like a button: Enter
/// and Space run `act`.
pub fn on_press_key(act: impl Fn() + 'static) -> impl Fn(&KeyEvent) -> KeyOutcome + 'static {
    move |ev| {
        if matches!(ev.key.as_str(), "Enter" | " ") && !(ev.shift || ev.ctrl || ev.alt || ev.meta) {
            act();
            KeyOutcome::PreventDefault
        } else {
            KeyOutcome::Default
        }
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
