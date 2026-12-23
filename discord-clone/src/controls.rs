//! Small shared controls: a text button and a text field.

use runtime_core::{rx, ui, Element, KeyEvent, KeyOutcome, Position, Signal, StyleRules};

use crate::icon_button::{IconButton, IconButtonSize};
use crate::style_helpers::px;
use crate::text_button::TextButton;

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
