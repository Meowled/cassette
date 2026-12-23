//! The top of a profile card: a strip in the person's colour, and their
//! picture over its lower edge. The card and its preview in the settings both
//! begin with it.

use crate::avatar_chip::avatar_chip;
use crate::style_helpers::{col, px};
use crate::styles::{CardFace, CardFaceRing, CARD_FACE_PX, CARD_STRIP_PX};
use crate::theme;
use runtime_core::{component, ui, Element, StyleRules};

/// The person's highest role colour, or else one of a few tones picked from
/// the name, so that somebody always has the same one.
fn strip_color(name: &str) -> String {
    if let Some(hex) = crate::mentions::name_color(name).filter(|c| !c.is_empty()) {
        return hex;
    }
    const TONES: [&str; 6] = [theme::ACCENT, "#3ba55c", theme::WARNING, theme::DANGER, "#9b59b6", "#1abc9c"];
    let sum: u32 = name.bytes().map(u32::from).sum();
    TONES[(sum % TONES.len() as u32) as usize].to_string()
}

/// `name` is the person's handle. The children go on the picture, like the dot
/// that shows whether they are there.
#[component]
pub(crate) fn CardHead(#[prop(static)] name: String, children: Vec<Element>) -> Element {
    let face = avatar_chip(name.as_str(), theme::ACCENT, CARD_FACE_PX);
    let strip = move || {
        crate::mentions::revision();
        StyleRules {
            height: Some(px(CARD_STRIP_PX)),
            background: Some(col(&strip_color(&name))),
            ..Default::default()
        }
    };
    ui! {
        view {
            view(style = strip) {}
            view(style = CardFaceRing()) {
                view(style = CardFace()) {
                    { face }
                    { children }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::strip_color;

    #[test]
    fn a_name_always_gets_the_same_strip() {
        assert_eq!(strip_color("blake"), strip_color("blake"));
        // Different names spread over the palette rather than all sharing one.
        let tones: std::collections::HashSet<_> =
            ["a", "b", "c", "d", "e", "f"].iter().map(|n| strip_color(n)).collect();
        assert!(tones.len() > 1);
    }
}
