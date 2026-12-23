//! `MoreButton`: the button at the end of somebody's row that opens their menu.

use std::rc::Rc;

use icons_lucide::ELLIPSIS_VERTICAL;
use runtime_core::{component, ui, Element, Ref, ViewHandle};

use crate::icon_button::{IconButton, IconButtonSize};

/// How far under the button the menu is asked for, which leaves a small gap: a
/// menu opens a little above the place it is asked for.
const MENU_DROP: f32 = 20.0;

/// `open` gets the place in the window where the menu goes, right under the
/// button.
#[component]
pub fn MoreButton(#[prop(static)] test_id: &'static str, #[prop(required)] open: Rc<dyn Fn(f32, f32)>) -> Element {
    let button: Ref<ViewHandle> = Ref::new();
    let press = move || {
        if let Some(at) = button.with(|button| button.absolute_frame()).flatten() {
            open(at.x, at.y + at.height + MENU_DROP);
        }
    };
    ui! {
        view {
            IconButton(
                test_id = test_id,
                label = "More",
                glyph = ELLIPSIS_VERTICAL,
                size = IconButtonSize::Touch,
                round = true,
                on_press = press,
            )
        }
            .bind(button)
    }
}
