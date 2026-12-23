//! Small shared controls, and what a press or a key does on them.

use std::cell::Cell;
use std::rc::Rc;

use runtime_core::{
    component, long_press, pressable, rx, ui, Element, IntoElement, KeyEvent, KeyOutcome, LongPressRecognizer,
    Position, StyleRules, TouchEvent, TouchPhase, TouchResponse,
};

use crate::app::mobile::by_touch;
use crate::icon_button::{IconButton, IconButtonSize, Press};
use crate::style_helpers::{pct, px};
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

/// The layer around an open popup or dialog, which fills its parent: a press on
/// it, with any button, runs `on_press`, which closes them.
///
/// It answers to the click, as buttons do. A browser makes the click of a
/// finger's press only after the finger is up, for whatever is there then: with
/// the layer gone by that time, that is the button under it. So the click of the
/// press that opened a popup can come to the layer, which leaves it alone.
#[component]
pub fn CloseLayer(#[prop(static)] on_press: Press) -> Element {
    let fill = || StyleRules {
        position: Some(Position::Absolute),
        left: Some(px(0.0)),
        top: Some(px(0.0)),
        width: Some(pct(100.0)),
        height: Some(pct(100.0)),
        ..Default::default()
    };
    // The press began on the layer, or the keyboard is on it.
    let meant = Rc::new(Cell::new(false));
    let (began, focused, other_button) = (meant.clone(), meant.clone(), on_press.clone());
    let presses = ui! {
        view(style = fill()) {}
            .on_touch(move |ev| {
                if ev.phase != TouchPhase::Began {
                    return TouchResponse::IGNORED;
                }
                // Only the main button makes a click.
                if !runtime_shared::touch::pointer_button().is_primary() {
                    other_button.run();
                    return TouchResponse::CONSUMED;
                }
                began.set(true);
                TouchResponse::IGNORED
            })
    };
    let click = move || {
        if meant.get() {
            on_press.run();
        }
    };
    pressable(vec![presses], click)
        .with_style(fill())
        .a11y_label("Dismiss")
        .on_focus(move |on| focused.set(on))
        .into_element()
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

/// For the `on_touch` of something that has a menu: `menu` opens it, at the
/// place in the window where it is asked for. A mouse asks with its right
/// button, a finger by resting in its place for half a second. Every other
/// press is left to whatever else hears of it.
pub(crate) fn on_menu_press(menu: impl Fn(f32, f32) + 'static) -> impl Fn(&TouchEvent) -> TouchResponse + 'static {
    let menu = Rc::new(menu);
    let finger = Rc::new(Cell::new((0.0, 0.0)));
    let rest = {
        let (menu, finger) = (menu.clone(), finger.clone());
        long_press(LongPressRecognizer::default(), move || {
            let (x, y) = finger.get();
            menu(x, y);
        })
    };
    move |ev| {
        let (x, y) = (ev.window_position.x, ev.window_position.y);
        // A right press only ever delivers `Began`.
        if ev.phase == TouchPhase::Began && runtime_shared::touch::pointer_button().opens_context_menu() {
            menu(x, y);
            return TouchResponse::CONSUMED;
        }
        if !by_touch() {
            return TouchResponse::IGNORED;
        }
        finger.set((x, y));
        rest(ev)
    }
}

/// The same for something that also answers to an ordinary press: `act` runs
/// when it ends, and is told where.
pub(crate) fn on_press_or_menu(
    act: impl Fn(f32, f32) + 'static,
    menu: impl Fn(f32, f32) + 'static,
) -> impl Fn(&TouchEvent) -> TouchResponse + 'static {
    let menu = on_menu_press(menu);
    move |ev| {
        // Once the menu is open, the rest of the press belongs to it.
        let opened = menu(ev).consumed;
        if !opened && ev.phase == TouchPhase::Ended {
            act(ev.window_position.x, ev.window_position.y);
        }
        TouchResponse::CONSUMED
    }
}
