//! `RoleChip`: a role that somebody holds, as its colour and its name.

use runtime_core::{component, ui, Element, StyleRules};

use crate::avatar_chip::grow;
use crate::style_helpers::{col, px, rounded};
use crate::styles::{RoleChipBox, RoleChipName};
use crate::theme;

const DOT_PX: f32 = 10.0;

/// The chip of the role `name`. `color` is a hex colour, or empty for a role
/// without one.
#[component]
pub fn RoleChip(#[prop(static)] name: String, #[prop(static)] color: String) -> Element {
    let dot = StyleRules {
        width: Some(px(DOT_PX)),
        height: Some(px(DOT_PX)),
        flex_shrink: Some(grow(0.0)),
        background: Some(if color.is_empty() { col(theme::TEXT_MUTED) } else { theme::fixed(&color) }),
        ..rounded(DOT_PX / 2.0)
    };
    ui! {
        view(style = RoleChipBox(), test_id = "role-chip") {
            view(style = dot) {}
            text(style = RoleChipName()) { name }
        }
    }
}
