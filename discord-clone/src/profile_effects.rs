//! `profile_effects` — the "Profile Effects" settings section: a preview card,
//! the avatar decoration picker and the profile effect picker. Every choice is
//! free and saves straight away. Also [`EffectOverlay`], which the profile card
//! draws its effect with.

use crate::app_icon::svg_data_url;
use crate::avatar_chip::{avatar_chip, decoration_svg, decoration_url};
use crate::icon_button::Press;
use crate::style_helpers::{col, pct, px, rounded};
use crate::styles::{
    PictureChoice, PictureChoiceFill, PictureFrame, PictureGround, PictureGroundShape, PictureName, PictureNameTone,
};
use crate::theme;
use runtime_core::accessibility::{AccessibilityTraits, Role};
use runtime_core::{
    component, pressable, rx, signal, ui, AlignItems, Element, FlexDirection, FlexWrap, FontWeight, IntoElement,
    JustifyContent, ObjectFit, Overflow, PointerEvents, Position, Signal, StyleRules,
};
use std::future::Future;

/// What the decoration picker offers: test id, label, catalog id.
static DECORATION_CHOICES: [(&str, &str, Option<&str>); 6] = [
    ("profile-decoration-none", "None", None),
    ("profile-decoration-cat-ears", "Cat ears", Some("cat_ears")),
    ("profile-decoration-cassette-reels", "Cassette reels", Some("cassette_reels")),
    ("profile-decoration-halo", "Halo", Some("halo")),
    ("profile-decoration-flower-crown", "Flower crown", Some("flower_crown")),
    ("profile-decoration-sparkles", "Sparkles", Some("sparkles")),
];

/// What the effect picker offers: test id, label, catalog id.
static EFFECT_CHOICES: [(&str, &str, Option<&str>); 4] = [
    ("profile-effect-none", "None", None),
    ("profile-effect-vhs-static", "VHS static", Some("vhs_static")),
    ("profile-effect-falling-petals", "Falling petals", Some("falling_petals")),
    ("profile-effect-starfield", "Starfield", Some("starfield")),
];

/// The preview card's width.
const PREVIEW_W: f32 = 300.0;

/// The art for a catalog id (`discord_server::profiles::PROFILE_EFFECTS`), or
/// `None` for an id this build doesn't know.
fn effect_svg(id: &str) -> Option<&'static str> {
    match id {
        "vhs_static" => Some(include_str!("../icons/vhs_static.svg")),
        "falling_petals" => Some(include_str!("../icons/falling_petals.svg")),
        "starfield" => Some(include_str!("../icons/starfield.svg")),
        _ => None,
    }
}

/// `effect`'s art over the whole of a card: the last child of a positioned box
/// with hidden overflow. Each file slices itself to the box from the top, so
/// the image fills instead of keeping the file's own shape. It takes no pointer
/// events, so the card's controls still work under it.
#[component]
pub(crate) fn EffectOverlay(#[prop(static)] effect: Signal<Option<String>>, #[prop(static)] test_id: &'static str) -> Element {
    let art = move || effect.get().as_deref().and_then(effect_svg);
    ui! {
        view(style = StyleRules {
            position: Some(Position::Absolute),
            left: Some(px(0.0)),
            top: Some(px(0.0)),
            width: Some(pct(100.0)),
            height: Some(pct(100.0)),
            pointer_events: Some(PointerEvents::None),
            ..Default::default()
        }) {
            if art().is_some() {
                image(
                    src = move || art().map(svg_data_url).unwrap_or_default(),
                    alt = "",
                    style = StyleRules {
                        width: Some(pct(100.0)),
                        height: Some(pct(100.0)),
                        object_fit: Some(ObjectFit::Fill),
                        ..Default::default()
                    },
                    test_id = test_id,
                )
            }
        }
    }
}

/// One choice in a picker: a thumbnail of its art over its label, lit while it
/// is the one worn. A `round` thumbnail shows a decoration on an avatar's
/// circle, moving while the pointer is on the tile; the others show an effect
/// on a little card.
#[component]
fn ChoiceTile(
    #[prop(static)] test_id: &'static str,
    #[prop(static)] label: &'static str,
    #[prop(static)] art: Option<&'static str>,
    #[prop(static)] round: bool,
    chosen: bool,
    #[prop(static)] on_press: Press,
) -> Element {
    let hovered = signal(false);
    let fill = {
        let chosen = chosen.clone();
        rx!(match (chosen.get(), hovered.get()) {
            (true, _) => PictureChoiceFill::Chosen,
            (false, true) => PictureChoiceFill::Lit,
            (false, false) => PictureChoiceFill::Rest,
        })
    };
    let tone = {
        let chosen = chosen.clone();
        rx!(if chosen.get() { PictureNameTone::Chosen } else { PictureNameTone::Rest })
    };
    let shape = if round { PictureGroundShape::Avatar } else { PictureGroundShape::Card };
    let picture = move |svg: &str| if round { decoration_url(svg, hovered.get(), 0) } else { svg_data_url(svg) };
    let content = vec![
        ui! {
            view(style = PictureFrame()) {
                view(style = PictureGround().shape(shape)) {}
                if let Some(svg) = art {
                    image(
                        src = move || picture(svg),
                        alt = "",
                        style = StyleRules {
                            position: Some(Position::Absolute),
                            left: Some(px(0.0)),
                            top: Some(px(0.0)),
                            width: Some(pct(100.0)),
                            height: Some(pct(100.0)),
                            object_fit: Some(ObjectFit::Fill),
                            ..Default::default()
                        },
                    )
                }
            }
        },
        ui! { text(style = PictureName().tone(tone)) { label } },
    ];
    pressable(content, move || on_press.run())
        .on_hover(move |over| hovered.set(over))
        .with_style(PictureChoice().fill(fill))
        .test_id(test_id)
        .a11y_role(Role::RadioButton)
        .a11y_state(move || if chosen.get() { AccessibilityTraits::CHECKED } else { AccessibilityTraits::empty() })
        .into_element()
}

/// What this account wears, as the page shows it.
#[derive(Clone, Copy)]
struct Worn {
    decoration: Signal<Option<String>>,
    effect: Signal<Option<String>>,
}

impl Worn {
    /// Take over what the server has.
    fn load(self) {
        let me = crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst);
        runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::get_user_profile(me, None), move |result| {
            let Ok(p) = result else { return };
            crate::auth::remember_avatar_decoration(&p.username, p.avatar_decoration.clone());
            if self.effect.is_alive() {
                self.decoration.set(p.avatar_decoration);
                self.effect.set(p.profile_effect);
            }
        });
    }

    fn wear_decoration(self, choice: Option<&'static str>) {
        self.decoration.set(choice.map(str::to_string));
        crate::auth::remember_avatar_decoration(&crate::auth::current_username(), choice.map(str::to_string));
        self.save(crate::backend::set_avatar_decoration(choice.map(str::to_string)));
    }

    fn wear_effect(self, choice: Option<&'static str>) {
        self.effect.set(choice.map(str::to_string));
        self.save(crate::backend::set_profile_effect(choice.map(str::to_string)));
    }

    /// A choice shows before the server has it. When it is refused, what the
    /// server has comes back.
    fn save(self, saving: impl Future<Output = Result<Option<String>, String>> + 'static) {
        runtime_core::spawn_then_in(&crate::app::shell_alive(), saving, move |result| {
            if let Err(why) = result {
                crate::toast::failed(why);
                self.load();
            }
        });
    }
}

#[component]
pub fn ProfileEffects() -> Element {
    let username = crate::auth::current_username();
    let worn = Worn {
        decoration: signal(crate::auth::avatar_decoration_for(&username)),
        effect: signal(None),
    };
    worn.load();
    let Worn { decoration, effect } = worn;
    let is = |choice: Option<&'static str>, slot: Signal<Option<String>>| rx!(slot.get().as_deref() == choice);
    let tile_row = StyleRules {
        flex_direction: Some(FlexDirection::Row),
        flex_wrap: Some(FlexWrap::Wrap),
        gap: Some(px(8.0)),
        ..Default::default()
    };
    ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Column),
            gap: Some(px(16.0)),
            ..Default::default()
        }) {
            view(style = StyleRules {
                position: Some(Position::Relative),
                width: Some(px(PREVIEW_W)),
                background: Some(col(theme::BG_USER_PANEL)),
                overflow: Some(Overflow::Hidden),
                ..rounded(8.0)
            }) {
                view(style = StyleRules { height: Some(px(60.0)), background: Some(col(theme::ACCENT)), ..Default::default() }) {}
                view(style = StyleRules {
                    margin_top: Some(px(-40.0)),
                    margin_left: Some(px(16.0)),
                    width: Some(px(88.0)),
                    height: Some(px(88.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::Center),
                    background: Some(col(theme::BG_USER_PANEL)),
                    ..rounded(44.0)
                }) {
                    { avatar_chip(username.as_str(), theme::ACCENT, 80.0) }
                }
                view(style = StyleRules {
                    flex_direction: Some(FlexDirection::Column),
                    padding_top: Some(px(8.0)),
                    padding_bottom: Some(px(16.0)),
                    padding_left: Some(px(16.0)),
                    padding_right: Some(px(16.0)),
                    ..Default::default()
                }) {
                    text(style = StyleRules {
                        font_size: Some(px(20.0)),
                        font_weight: Some(FontWeight::Bold),
                        color: Some(col(theme::TEXT_STRONG)),
                        ..Default::default()
                    }) { crate::auth::shown_name(username.as_str()) }
                    text(style = StyleRules {
                        font_size: Some(px(14.0)),
                        color: Some(col(theme::TEXT_MUTED)),
                        ..Default::default()
                    }) { username.clone() }
                }
                EffectOverlay(effect = effect, test_id = "profile-effect-preview")
            }
            { crate::settings_suite::settings_card("Avatar decoration".to_string(), vec![
                ui! {
                    view(style = tile_row.clone()) {
                        for choice in DECORATION_CHOICES.iter(), key = choice.0 {
                            ChoiceTile(
                                test_id = choice.0,
                                label = choice.1,
                                art = choice.2.and_then(decoration_svg),
                                round = true,
                                chosen = is(choice.2, decoration),
                                on_press = move || worn.wear_decoration(choice.2),
                            )
                        }
                    }
                }
            ]) }
            { crate::settings_suite::settings_card("Profile effect".to_string(), vec![
                ui! {
                    view(style = tile_row.clone()) {
                        for choice in EFFECT_CHOICES.iter(), key = choice.0 {
                            ChoiceTile(
                                test_id = choice.0,
                                label = choice.1,
                                art = choice.2.and_then(effect_svg),
                                round = false,
                                chosen = is(choice.2, effect),
                                on_press = move || worn.wear_effect(choice.2),
                            )
                        }
                    }
                }
            ]) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{effect_svg, DECORATION_CHOICES, EFFECT_CHOICES};
    use discord_server::profiles::{AVATAR_DECORATIONS, PROFILE_EFFECTS};

    #[test]
    fn the_pickers_offer_the_whole_catalog_and_nothing_else() {
        let offered = |choices: &[(&str, &str, Option<&'static str>)]| -> Vec<&'static str> {
            choices.iter().filter_map(|c| c.2).collect()
        };
        assert_eq!(offered(&DECORATION_CHOICES), AVATAR_DECORATIONS);
        assert_eq!(offered(&EFFECT_CHOICES), PROFILE_EFFECTS);
    }

    #[test]
    fn every_catalog_effect_has_art() {
        for id in PROFILE_EFFECTS {
            assert!(effect_svg(id).is_some(), "{id} has no art");
        }
        assert!(effect_svg("cat_ears").is_none());
    }
}
