//! Group DMs: the members panel (owner badge, leave), the conversation title,
//! and the refresh after a `DmChanged` frame. `live_dm_view` hosts them;
//! `app::friend_picker` makes a group and adds people to one.

use icons_lucide::{CROWN, LOG_OUT};
use runtime_core::{
    icon, signal, ui, AlignItems, Element, FlexDirection, FontWeight, Signal, StyleRules, TouchPhase, TouchResponse,
};

use crate::dms::Dm;
use crate::app::dm_history::DmHistory;
use crate::avatar_chip::grow;
use crate::style_helpers::{col, px};
use crate::theme;

/// The signed-in user's id.
fn me() -> i64 {
    crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst)
}

/// A DM's title: a group's name, else the other members' names; a 1:1 DM's
/// other person.
pub(crate) fn dm_title(dm: &Dm) -> String {
    if let Some(name) = dm.name.as_ref().filter(|n| !n.is_empty()) {
        return name.clone();
    }
    let me = me();
    let others: Vec<String> = dm
        .participants
        .iter()
        .filter(|p| p.user_id != me)
        .map(|p| crate::auth::shown_name(&p.username))
        .collect();
    if others.is_empty() {
        if dm.is_group { "Just you".to_string() } else { format!("user #{}", dm.channel_id) }
    } else {
        others.join(", ")
    }
}

/// Refetch the DM list after a `DmChanged` frame; if the open DM is gone
/// (the user left or was removed), close it.
pub(crate) fn refresh(live_dms: Signal<Vec<Dm>>, active: Signal<Option<i64>>, msgs: DmHistory) {
    runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::list_dms(), move |result| {
        if let Ok(list) = result {
            if let Some(open) = active.get() {
                if !list.iter().any(|d| d.channel_id == open) {
                    active.set(None);
                    msgs.forget(open);
                }
            }
            live_dms.set(list);
        }
    });
}

/// One row in the members panel: avatar chip, name, and the owner's crown.
/// Keyed on the member's user id. The wire has no verb that removes another
/// member, so the only way out of a group is Leave Group below.
fn member_row(
    p: &discord_server::dms::DmParticipant,
    owner: Option<i64>,
) -> Element {
    let uid = p.user_id;
    let username = p.username.clone();
    let shown = crate::auth::shown_name(&username);
    let crown = (owner == Some(uid)).then(|| ui! { icon(CROWN).color(|| theme::live(theme::WARNING)).size(14.0) });
    ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            gap: Some(px(8.0)),
            height: Some(px(40.0)),
            padding_left: Some(px(8.0)),
            padding_right: Some(px(8.0)),
            ..Default::default()
        }) {
            { crate::avatar_chip::avatar_chip(username.as_str(), theme::ACCENT, 28.0) }
            text(style = StyleRules {
                flex_grow: Some(grow(1.0)),
                min_width: Some(px(0.0)),
                font_size: Some(px(14.0)),
                color: Some(col(theme::TEXT_NORMAL)),
                ..Default::default()
            }) { shown }
            if let Some(el) = crown {
                el
            }
        }
    }
}

/// The members panel of group `dm`: everyone in it (the owner marked), and
/// Leave Group.
pub(crate) fn members_panel(dm: &Dm) -> Element {
    let me = me();
    let dm_id = dm.channel_id;
    let owner = dm.owner_id;
    let error = signal(String::new());
    ui! {
        view(style = StyleRules {
            width: Some(px(240.0)),
            flex_shrink: Some(grow(0.0)),
            flex_direction: Some(FlexDirection::Column),
            background: Some(col(theme::BG_SECONDARY)),
            padding_top: Some(px(12.0)),
            padding_left: Some(px(8.0)),
            padding_right: Some(px(8.0)),
            gap: Some(px(2.0)),
            ..Default::default()
        }) {
            text(style = StyleRules {
                padding_left: Some(px(8.0)),
                padding_bottom: Some(px(6.0)),
                font_size: Some(px(12.0)),
                font_weight: Some(FontWeight::SemiBold),
                color: Some(col(theme::TEXT_MUTED)),
                ..Default::default()
            }) { format!("MEMBERS — {}", dm.participants.len()) }
            for p in dm.participants.iter(), key = p.user_id {
                { member_row(p, owner) }
            }
            if !error.get().is_empty() {
                text(style = StyleRules { font_size: Some(px(12.0)), color: Some(col(theme::DANGER)), padding_left: Some(px(8.0)), ..Default::default() }) {
                    move || error.get()
                }
            }
            view(style = StyleRules { flex_grow: Some(grow(1.0)), ..Default::default() }) {}
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Row),
                align_items: Some(AlignItems::Center),
                gap: Some(px(8.0)),
                height: Some(px(40.0)),
                padding_left: Some(px(8.0)),
                margin_bottom: Some(px(8.0)),
                ..Default::default()
            }) {
                icon(LOG_OUT).color(|| theme::live(theme::DANGER)).size(16.0)
                text(style = StyleRules { font_size: Some(px(14.0)), color: Some(col(theme::DANGER)), ..Default::default() }) { "Leave Group".to_string() }
            }
            .on_touch(move |ev| {
                if ev.phase == TouchPhase::Ended {
                    runtime_core::spawn_then(crate::backend::remove_group_dm_member(dm_id, me), move |result| {
                        if let Err(e) = result {
                            error.set(e);
                        }
                    });
                }
                TouchResponse::CONSUMED
            })
        }
    }
}
