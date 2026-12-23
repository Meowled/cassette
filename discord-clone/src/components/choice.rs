//! Picking from a few options: a chip ([`ChoiceChip`]), or a card that also
//! says what the option is for ([`ChoiceCard`]). A picked one stays lit.

use runtime_core::accessibility::{AccessibilityTraits, Role};
use runtime_core::{component, icon, pressable, rx, signal, ui, Element, IconData, IntoElement};

use crate::icon_button::Press;
use crate::styles::{
    ChipBox, ChipBoxFill, ChipLabel, ChipLabelTone, ChoiceAbout, ChoiceBox, ChoiceBoxFill, ChoiceName, ChoiceNameTone,
    ChoiceText,
};
use crate::theme;

const GLYPH_PX: f32 = 22.0;

fn checked(chosen: bool) -> AccessibilityTraits {
    if chosen { AccessibilityTraits::CHECKED } else { AccessibilityTraits::empty() }
}

/// An option called `label`. Its `role` is `Checkbox` where several can be
/// picked at once.
#[component]
pub fn ChoiceChip(
    #[prop(static)] test_id: &'static str,
    label: String,
    #[prop(static, default = Role::RadioButton)] role: Role,
    chosen: bool,
    #[prop(static)] on_press: Press,
) -> Element {
    let hovered = signal(false);
    let fill = {
        let chosen = chosen.clone();
        rx!(match (chosen.get(), hovered.get()) {
            (true, _) => ChipBoxFill::Chosen,
            (false, true) => ChipBoxFill::Lit,
            (false, false) => ChipBoxFill::Rest,
        })
    };
    let tone = {
        let chosen = chosen.clone();
        rx!(if chosen.get() { ChipLabelTone::Chosen } else { ChipLabelTone::Rest })
    };
    pressable(vec![ui! { text(style = ChipLabel().tone(tone)) { label } }], move || on_press.run())
        .on_hover(move |over| hovered.set(over))
        .with_style(ChipBox().fill(fill))
        .test_id(test_id)
        .a11y_role(role)
        .a11y_state(move || checked(chosen.get()))
        .into_element()
}

/// An option called `label`, with `about` under it.
#[component]
pub fn ChoiceCard(
    #[prop(static)] test_id: &'static str,
    #[prop(static, default = icons_lucide::CIRCLE)] glyph: IconData,
    #[prop(static)] label: &'static str,
    #[prop(static)] about: &'static str,
    chosen: bool,
    #[prop(static)] on_press: Press,
) -> Element {
    let hovered = signal(false);
    let fill = {
        let chosen = chosen.clone();
        rx!(match (chosen.get(), hovered.get()) {
            (true, _) => ChoiceBoxFill::Chosen,
            (false, true) => ChoiceBoxFill::Lit,
            (false, false) => ChoiceBoxFill::Rest,
        })
    };
    let tone = {
        let chosen = chosen.clone();
        rx!(if chosen.get() { ChoiceNameTone::Chosen } else { ChoiceNameTone::Rest })
    };
    let tint = {
        let chosen = chosen.clone();
        move || theme::live(if chosen.get() { theme::TEXT_STRONG } else { theme::TEXT_MUTED })
    };
    let content = vec![
        icon(glyph).color(tint).size(GLYPH_PX).into_element(),
        ui! {
            view(style = ChoiceText()) {
                text(style = ChoiceName().tone(tone)) { label }
                text(style = ChoiceAbout()) { about }
            }
        },
    ];
    pressable(content, move || on_press.run())
        .on_hover(move |over| hovered.set(over))
        .with_style(ChoiceBox().fill(fill))
        .test_id(test_id)
        .a11y_role(Role::RadioButton)
        .a11y_state(move || checked(chosen.get()))
        .into_element()
}
