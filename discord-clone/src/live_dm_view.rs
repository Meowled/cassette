//! `live_dm_view` — the LIVE direct-messages surface: a list of the
//! signed-in user's real DM conversations (fetched from the backend's
//! `list_dms`) plus a conversation view with a working composer (sends via
//! `send_dm_message`) and a "Find or start a conversation" search that
//! starts a DM with a friend or a member of the open server (`start_dm`).
//!
//! This is separate from the mock `dm_view` module (which renders the
//! `&'static` data in `crate::data`) and is a *new, independent* entry
//! point: it has its own `open` toggle signal, its own list/message state,
//! and its own full-screen overlay region. It does not touch or remove the
//! mock DM screen.
//!
//! Live-mode conventions (mirroring `app.rs`'s `live_servers` /
//! `live_channels`):
//! - `live_dms` is a `Signal<Vec<Dm>>` populated via `spawn_then_in` calling
//!   the `#[server]` fn, on first open.
//! - `live_dm_messages` / `live_dm_revision` hold the fetched history for
//!   the currently-selected DM (the `revision` bump is the rebuild trigger,
//!   the same idiom as `live_messages` / `live_revision`).
//! - Rows reuse `crate::app::message_row` for visual consistency with the
//!   live channel message list.
//!
//! Sending: the composer calls `send_dm_message`, and the message appears
//! through the realtime gateway's inbound `WsServerMsg::DmMessage` handling
//! (see `dm_incoming_effect` below) — the same "server echoes it back as a
//! frame, the effect buffers and bumps the revision" path as the live
//! channel composer in `app.rs`.

use crate::theme;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use runtime_core::primitives::portal::ElementSide;
use runtime_core::{
    AlignItems, Element, FlexDirection, FontWeight, JustifyContent, KeyEvent,
    KeyOutcome, Memo, Overflow, Position, Signal, StyleRules, Tokenized,
    TouchEvent, TouchPhase, TouchResponse, component, fragment, icon, memo,
    signal, switch, ui,
};

use crate::app::{drafts, format_full_when, format_when, message_row, row_key, same_group};
use crate::dms::Dm;
use crate::gif_picker::{GifPicker, gif_button};
use crate::icon_button::{IconButton, IconButtonSize};
use crate::message_scroller::{Follow, MessageScroller};
use crate::sticker_picker::{StickerPicker, StickerButton};
use crate::send_failed_indicator::SendFailedIndicator;
use crate::style_helpers::{col, pct, px, section_label, rounded};

// --- palette -----------------------------------------------------------------
// The same Discord dark palette as `app.rs` / `dm_view.rs`, kept local so the
// module is self-contained (mirrors how `dm_view.rs` keeps its own constants).

fn grow(v: f32) -> Tokenized<f32> {
    Tokenized::Literal(v)
}

fn border_width(px: f32) -> Tokenized<f32> {
    Tokenized::Literal(px)
}

/// One buffered live DM message: the wire fields needed to render a row —
/// `author_username`, `content`, `created_at` (UTC epoch ms),
/// `edited_at` (UTC epoch ms, `None` until the first edit), and the wire
/// `message_id` that row actions and dedup key on.
pub(crate) type LiveDmMsg = (String, String, i64, Option<i64>, i64);

/// Whether a `DmMessage` frame with this wire id is already buffered — a
/// frame can be delivered more than once (reconnect replay, a sender's
/// second socket).
fn dm_already_buffered(buf: &[LiveDmMsg], id: i64) -> bool {
    buf.iter().any(|m| m.4 == id)
}
/// How far above the composer strip the floating GIF picker anchors (same
/// offset as the channel composer in `app/composer.rs`).
const GIF_PICKER_BOTTOM_PX: f32 = 76.0;

/// Convert the wire's UTC epoch *milliseconds* to the unix *seconds*
/// `format_when` expects (the gateway path does the same `/1000` on ingest).
fn ms_to_secs(ms: i64) -> i64 {
    ms / 1000
}

/// The signed-in user's numeric id (`0` = not logged in). Used to decide
/// which participant of a DM is "the other" one to show in the list.
fn current_user_id() -> i64 {
    crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst)
}

// --- conversation list -------------------------------------------------------

/// Open the DM with `user_id`, starting it if needed, and select it; `opened`
/// runs once it is. `start_dm` is idempotent (an existing conversation comes
/// back as-is); the history is then fetched into `msgs` the same way a list-row
/// tap does.
pub(crate) fn open_dm_with(
    user_id: i64,
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    opened: impl FnOnce() + 'static,
) {
    // Called from popups that close, so the reply is anchored to the shell
    // (which owns the DM state).
    runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::start_dm(user_id), move |result| {
        let dm = match result {
            Ok(dm) => dm,
            Err(e) => return crate::toast::failed(e),
        };
        let dm_id = dm.channel_id;
        if !live_dms.get().iter().any(|d| d.channel_id == dm_id) {
            let mut list = live_dms.get();
            list.insert(0, dm);
            live_dms.set(list);
        }
        active.set(Some(dm_id));
        crate::app::mobile::show(crate::app::mobile::Pane::Chat);
        crate::auth::save_last_view_dm(dm_id);
        crate::group_dm::load_history(dm_id, msgs, rev);
        opened();
    });
}

/// The people the signed-in user can start a DM with: accepted friends
/// first, then members of the open server, without duplicates or themselves.
fn dm_candidates(
    friends: &[crate::friends_view::FriendRow],
    members: &[crate::moderation::MemberInfo],
) -> Vec<(i64, String)> {
    let me = current_user_id();
    let friend_rows = friends.iter().filter(|f| f.0 == 2).map(|f| (f.1, f.2.clone()));
    let member_rows = members.iter().map(|m| (m.user_id, m.username.clone()));
    let mut out: Vec<(i64, String)> = Vec::new();
    for (id, name) in friend_rows.chain(member_rows) {
        if id != me && !out.iter().any(|(seen, _)| *seen == id) {
            out.push((id, name));
        }
    }
    out
}

/// The candidates whose name contains `query` (case-insensitive), at most
/// `limit` of them.
fn dm_matches(candidates: &[(i64, String)], query: &str, limit: usize) -> Vec<(i64, String)> {
    let q = query.trim().to_lowercase();
    candidates
        .iter()
        .filter(|(_, name)| name.to_lowercase().contains(&q))
        .take(limit)
        .cloned()
        .collect()
}

/// The restore decision for a failed DM send: the draft goes back into the
/// composer only when the send failed, the composer is still empty (the user
/// has not retyped in the meantime), and the same conversation is still open
/// — so a late error never overwrites a new draft or another conversation's
/// box.
fn restores_failed_draft(failed: bool, composer_empty: bool, same_open: bool) -> bool {
    failed && composer_empty && same_open
}

/// "Find or start a conversation" at the top of the DM list: typing filters
/// friends and members of the open server, and tapping a match opens (or
/// starts) the DM with them and clears the box.
///
/// One search result row: avatar chip, name, and a tap that opens that
/// person's DM.
fn live_dm_result_row(
    user_id: i64,
    name: String,
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    query: Signal<String>,
    friends_open: Signal<bool>,
) -> Element {
    ui! {
        view(style = StyleRules {
            height: Some(px(34.0)),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            gap: Some(px(8.0)),
            padding_left: Some(px(6.0)),
            padding_right: Some(px(6.0)),
            ..rounded(4.0)
        }, test_id = "live-dm-find-result") {
            { crate::avatar_chip::avatar_chip(name.as_str(), theme::ACCENT, 24.0) }
            text(style = StyleRules {
                font_size: Some(px(14.0)),
                color: Some(col(theme::TEXT_STRONG)),
                ..Default::default()
            }) { crate::auth::shown_name(&name) }
        }
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended {
                // Starting a DM from search means the user wanted
                // the conversation, so the Friends panel (if open)
                // closes and the DM takes the main area.
                open_dm_with(user_id, live_dms, active, msgs.clone(), rev, move || friends_open.set(false));
                query.set(String::new());
            }
            TouchResponse::CONSUMED
        })
    }
}

/// `query` is owned in `app_shell` scope (not here) so the draft survives a
/// list rebuild: when a DM starts, `live_dms` changes and the list `switch`
/// re-runs its arm, re-creating this row.
fn live_dm_find_row(
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    query: Signal<String>,
    friends: Signal<Vec<crate::friends_view::FriendRow>>,
    members: Signal<Vec<crate::moderation::MemberInfo>>,
    friends_open: Signal<bool>,
) -> Element {
    let on_change = move |s: String| {
        query.set(s);
    };
    let input_style = StyleRules {
        font_size: Some(px(13.0)),
        ..crate::style_helpers::text_field_style()
    };
    let render =
        move |q: &String| -> Element {
            if q.trim().is_empty() {
                return ui! { view(style = StyleRules { height: Some(px(0.0)), ..Default::default() }) {} };
            }
            let found = dm_matches(&dm_candidates(&friends.get(), &members.get()), q, 8);
            if found.is_empty() {
                return ui! {
                    text(style = StyleRules {
                        font_size: Some(px(12.0)),
                        color: Some(col(theme::TEXT_MUTED)),
                        padding_top: Some(px(6.0)),
                        padding_left: Some(px(4.0)),
                        ..Default::default()
                    }) { "No friends or members match".to_string() }
                };
            }
            let msgs_h = Rc::clone(&msgs);
            ui! {
                view(style = StyleRules {
                    flex_direction: Some(FlexDirection::Column),
                    padding_top: Some(px(4.0)),
                    ..Default::default()
                }) {
                    // Keyed on user_id so a per-row DM handler stays on its own
                    // person when the search results change.
                    for (user_id, name) in found, key = user_id {
                        { live_dm_result_row(user_id, name.clone(), live_dms, active, msgs_h.clone(), rev, query, friends_open) }
                    }
                }
            }
        };

    let results = ui! {
        match query.get() {
            key => {{ (render)(&key) }},
        }
    };
    ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Column),
            padding_top: Some(px(10.0)),
            padding_bottom: Some(px(8.0)),
            padding_left: Some(px(10.0)),
            padding_right: Some(px(10.0)),
            border_bottom_width: Some(border_width(1.0)),
            border_bottom_color: Some(col(theme::BG_TERTIARY)),
            ..Default::default()
        }) {
            text_input(value = query, on_change = on_change, placeholder = "Find or start a conversation", style = input_style, test_id = "live-dm-find")
            results
        }
    }
}

#[cfg(test)]
mod dm_find_tests {
    use super::{dm_candidates, dm_matches, restores_failed_draft};

    fn member(user_id: i64, username: &str) -> crate::moderation::MemberInfo {
        crate::moderation::MemberInfo {
            user_id,
            username: username.to_string(),
            display_name: None,
            role: "member".to_string(),
            avatar_url: None,
            avatar_decoration: None,
            presence: None,
            joined_at: None,
        }
    }

    #[test]
    fn friends_come_first_and_pending_requests_are_left_out() {
        let friends = vec![
            (2u8, 7, "zed".to_string()),
            (0u8, 8, "incoming".to_string()),
            (1u8, 9, "outgoing".to_string()),
        ];
        let members = vec![member(3, "amy"), member(7, "zed")];
        assert_eq!(dm_candidates(&friends, &members), vec![(7, "zed".to_string()), (3, "amy".to_string())]);
    }

    #[test]
    fn matching_is_a_case_insensitive_substring_with_a_limit() {
        let all = vec![(1, "Blake".to_string()), (2, "casey".to_string()), (3, "blakely".to_string())];
        assert_eq!(dm_matches(&all, " BLA ", 8), vec![(1, "Blake".to_string()), (3, "blakely".to_string())]);
        assert_eq!(dm_matches(&all, "a", 2).len(), 2);
        assert!(dm_matches(&all, "zz", 8).is_empty());
    }

    #[test]
    fn a_failed_send_restores_only_an_empty_box_of_the_open_conversation() {
        assert!(restores_failed_draft(true, true, true));
        assert!(!restores_failed_draft(false, true, true));
        assert!(!restores_failed_draft(true, false, true));
        assert!(!restores_failed_draft(true, true, false));
    }
}

#[cfg(test)]
mod tests {
    use super::{DmRow, LiveDmMsg, dm_already_buffered, dm_rows, row_key};

    fn msg(id: i64) -> LiveDmMsg {
        by("amy", id)
    }

    fn by(author: &str, id: i64) -> LiveDmMsg {
        (author.to_string(), "hi".to_string(), 1_000, None, id)
    }

    fn rows(buf: &[LiveDmMsg], blocked: &[&str], shown: &[i64]) -> Vec<DmRow> {
        let blocked: Vec<String> = blocked.iter().map(|b| b.to_string()).collect();
        dm_rows(buf, &blocked, shown, None, 0, 0)
    }

    /// Each row as its message ids, with a `+` where it joins the row above.
    fn sketch(rows: &[DmRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                DmRow::Hidden(ids) => format!("hidden {ids:?}"),
                DmRow::Message { id, grouped, .. } => format!("{}{id}", if *grouped { "+" } else { "" }),
            })
            .collect()
    }

    #[test]
    fn a_message_that_arrives_leaves_the_rows_above_as_they_were() {
        let mut buf = vec![by("amy", 1), by("amy", 2), by("bo", 3)];
        let before: Vec<u64> = rows(&buf, &[], &[]).iter().map(row_key).collect();
        buf.push(by("bo", 4));
        let after: Vec<u64> = rows(&buf, &[], &[]).iter().map(row_key).collect();
        assert_eq!(after.len(), 4);
        assert_eq!(after[..3], before);
    }

    #[test]
    fn a_blocked_run_is_one_row_until_it_is_shown() {
        let buf = [by("amy", 1), by("zed", 2), by("zed", 3), by("amy", 4)];
        assert_eq!(sketch(&rows(&buf, &["zed"], &[])), ["1", "hidden [2, 3]", "4"]);
        assert_eq!(sketch(&rows(&buf, &["zed"], &[2, 3])), ["1", "2", "+3", "4"]);
    }

    #[test]
    fn an_edited_message_keeps_its_own_header() {
        let mut buf = vec![msg(1), msg(2), msg(3)];
        buf[1].3 = Some(2_000);
        assert_eq!(sketch(&rows(&buf, &[], &[])), ["1", "2", "+3"]);
    }

    #[test]
    fn a_buffered_id_is_a_duplicate() {
        let buf = vec![msg(10), msg(20)];
        assert!(dm_already_buffered(&buf, 20));
        assert!(dm_already_buffered(&buf, 10));
    }

    #[test]
    fn an_unseen_id_is_not_a_duplicate() {
        let buf = vec![msg(10)];
        assert!(!dm_already_buffered(&buf, 11));
        assert!(!dm_already_buffered(&[], 10));
    }
}

/// One row in the live DM list: an avatar chip (the other participant's
/// initial), their username, and a "live" hint line. Tapping it selects the
/// DM (fetches its history into `live_dm_messages` + bumps `live_dm_revision`).
fn live_dm_row(
    dm: Dm,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    presence: Rc<RefCell<HashMap<i64, String>>>,
) -> Element {
    // The "other" participant: the one whose id isn't the signed-in user.
    // If the id isn't known yet (rare; the list is only fetched post-login),
    // fall back to the first participant.
    let me = current_user_id();
    let other = dm
        .participants
        .iter()
        .find(|p| p.user_id != me)
        .cloned()
        .or_else(|| dm.participants.first().cloned());
    let dm_id = dm.channel_id;
    let is_group = dm.is_group;
    let title = crate::group_dm::dm_title(&dm);
    let subtitle = is_group.then(|| format!("{} Members", dm.participants.len()));
    // A 1:1 row is keyed by the other person's username (avatar lookups); a
    // group row has no avatar, just the group icon.
    let name = if is_group {
        String::new()
    } else {
        other.as_ref().map(|p| p.username.clone()).unwrap_or_else(|| format!("user #{}", dm_id))
    };
    // The participant's presence status drives the row's dot. A 1:1 row's
    // other participant falls back: the signed-in user (their own presence
    // is in the map once the socket is up) reads online before any frame.
    let other_id = other.as_ref().map(|p| p.user_id).unwrap_or(0);
    let status_str = presence.borrow().get(&other_id).cloned()
        .unwrap_or((if other_id == me { "online" } else { "offline" }).to_string());
    let status_role = crate::avatar_chip::presence_status_role(status_str.as_str());

    let hovered = signal(false);
    let row_style = move || {
        let on = active.get() == Some(dm_id);
        StyleRules {
            height: Some(px(56.0)),
            margin_left: Some(px(8.0)),
            margin_right: Some(px(8.0)),
            padding_left: Some(px(10.0)),
            padding_right: Some(px(10.0)),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            gap: Some(px(10.0)),
            background: Some(crate::style_helpers::selected_fill(on, hovered.get())),
            ..rounded(8.0)
        }
    };
    let name_style = StyleRules {
        font_size: Some(px(15.0)),
        font_weight: Some(FontWeight::SemiBold),
        color: Some(col(theme::TEXT_STRONG)),
        flex_grow: Some(grow(1.0)),
        // Let a long username give up width instead of wrapping past the
        // fixed-height row (the mock dm_row's one-line preview fix).
        min_width: Some(px(0.0)),
        flex_shrink: Some(grow(1.0)),
        ..Default::default()
    };

    // The other person's avatar, or the group icon in the same circle.
    let inner_chip: Element = if is_group {
        ui! {
            view(style = StyleRules {
                width: Some(px(34.0)),
                height: Some(px(34.0)),
                flex_shrink: Some(grow(0.0)),
                align_items: Some(AlignItems::Center),
                justify_content: Some(JustifyContent::Center),
                background: Some(col(theme::ACCENT)),
                ..rounded(17.0)
            }) {
                runtime_core::icon(icons_lucide::USERS).color(|| theme::live(theme::TEXT_STRONG)).size(18.0)
            }
        }
    } else {
        crate::avatar_chip::avatar_chip(name.as_str(), theme::ACCENT, 34.0)
    };
    let avatar_chip = ui! {
        view(style = StyleRules {
            width: Some(px(34.0)),
            height: Some(px(34.0)),
            position: Some(Position::Relative),
            flex_shrink: Some(grow(0.0)),
            ..Default::default()
        }) {
            { inner_chip }
            if !is_group {
                { crate::avatar_chip::presence_dot(status_role, theme::BG_SECONDARY) }
            }
        }
    };
    let subtitle_el = subtitle.map(|line| {
        ui! { text(style = StyleRules { font_size: Some(px(12.0)), color: Some(col(theme::TEXT_MUTED)), ..Default::default() }) { line } }
    });

    // Selecting a DM: set `active` (rebuilds the list to highlight it) and
    // fetch its history. Clone the `Rc` before handing it to the `async move`
    // block (it outlives the `on_touch` `Fn` closure — a plain capture would
    // be a move out of the closure, E0507).
    ui! {
        view(style = row_style, test_id = "live-dm-row") {
            { avatar_chip }
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Column),
                flex_grow: Some(grow(1.0)),
                min_width: Some(px(0.0)),
                ..Default::default()
            }) {
                text(style = name_style) { title }
                if let Some(el) = subtitle_el {
                    el
                }
            }
        }
        .on_hover(move |on| hovered.set(on))
        .on_touch(move |ev| {
            if is_user_menu_press(ev) && !is_group && other_id != 0 {
                crate::mentions::open_user_menu(other_id, ev.window_position.x, ev.window_position.y);
                return TouchResponse::CONSUMED;
            }
            if ev.phase == TouchPhase::Ended {
                active.set(Some(dm_id));
                crate::app::mobile::show(crate::app::mobile::Pane::Chat);
                // Persist as this account's last open DM so a refresh re-opens
                // THIS conversation (keyed by user id in localStorage).
                crate::auth::save_last_view_dm(dm_id);
                crate::group_dm::load_history(dm_id, msgs.clone(), rev);
            }
            TouchResponse::CONSUMED
        })
    }
}

/// Whether `ev` is the press that opens a context menu: a secondary press
/// only ever delivers `Began`.
fn is_user_menu_press(ev: &TouchEvent) -> bool {
    ev.phase == TouchPhase::Began && runtime_shared::touch::pointer_button().opens_context_menu()
}

/// The live DM list column: a "DIRECT MESSAGES" section label, a
/// "start a new DM" row, and a scrollable list of `live_dms` rows. The
/// `switch` key is `live_dms` (the fetched list), so when the fetch lands the
/// rows appear; `active`/`revision` are also read so the highlight + message
/// pane stay in sync. `new_id` is the "start a new DM" draft, owned in
/// `app_shell` scope so it survives a list rebuild.
fn live_dm_list(
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    _msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    query: Signal<String>,
    friends: Signal<Vec<crate::friends_view::FriendRow>>,
    members: Signal<Vec<crate::moderation::MemberInfo>>,
    friends_entry: Rc<dyn Fn() -> Element>,
    picker: Signal<Option<crate::group_dm::Picker>>,
    presence: Rc<RefCell<HashMap<i64, String>>>,
    presence_rev: Signal<u32>,
    friends_open: Signal<bool>,
    profile_entry: Rc<dyn Fn() -> Element>,
) -> Element {
    // Fills the window on a phone, where it is the whole list pane.
    let column_style = move || StyleRules {
        width: (!crate::app::mobile::is_phone()).then(|| px(240.0)),
        flex_grow: crate::app::mobile::is_phone().then(|| grow(1.0)),
        background: Some(col(theme::BG_SECONDARY)),
        border_right_width: Some(border_width(1.0)),
        border_right_color: Some(col(theme::BG_TERTIARY)),
        flex_direction: Some(FlexDirection::Column),
        overflow: Some(Overflow::Hidden),
        ..Default::default()
    };
    let section_style = StyleRules {
        padding_top: Some(px(14.0)),
        padding_bottom: Some(px(6.0)),
        padding_left: Some(px(16.0)),
        padding_right: Some(px(16.0)),
        ..section_label()
    };

    let render =
        move |key: &(Vec<Dm>, u32)| -> Element {
            let (dms, _rev) = key;
            // The render closure is `Fn` (called on every key change) — clone
            // the captured styles so the closure borrows them rather than
            // moving them out (the whiteboard idiom, cf. `app.rs`'s sidebar).
            let column_style = column_style.clone();
            let section_style = section_style.clone();
            let find_row = live_dm_find_row(
                live_dms.clone(),
                active.clone(),
                _msgs.clone(),
                rev.clone(),
                query,
                friends,
                members,
                friends_open.clone(),
            );
            let rows: Vec<Element> = dms
                .iter()
                .cloned()
                .map(|dm| live_dm_row(dm, active.clone(), _msgs.clone(), rev.clone(), presence.clone()))
                .collect();
            let entry = (friends_entry)();
            let no_dms = dms.is_empty();
            ui! {
                view(style = column_style) {
                    { find_row }
                    { entry }
                    view(style = StyleRules {
                        flex_direction: Some(FlexDirection::Row),
                        align_items: Some(AlignItems::Center),
                        padding_right: Some(px(16.0)),
                        ..Default::default()
                    }) {
                        text(style = StyleRules { flex_grow: Some(grow(1.0)), ..section_style }) { "Direct Messages".to_string() }
                        IconButton(
                            test_id = "new-group-dm",
                            label = "Create Group DM",
                            glyph = icons_lucide::PLUS,
                            size = IconButtonSize::Small,
                            on_press = move || picker.set(Some(crate::group_dm::Picker::NewGroup)),
                        )
                    }
                    view(style = StyleRules {
                        flex_grow: Some(grow(1.0)),
                        overflow: Some(Overflow::Hidden),
                        ..Default::default()
                    }) {
                        // Empty DM list: a message glyph + one line, so the
                        // column points at the search field above rather than
                        // going blank.
                        if no_dms {
                            view(style = StyleRules {
                                width: Some(px(56.0)),
                                height: Some(px(56.0)),
                                align_items: Some(AlignItems::Center),
                                justify_content: Some(JustifyContent::Center),
                                margin_top: Some(px(16.0)),
                                ..Default::default()
                            }) {
                                runtime_core::icon(icons_lucide::MESSAGE_CIRCLE)
                                    .color(move || theme::live(theme::TEXT_MUTED))
                                    .size(28.0)
                            }
                            text(style = StyleRules {
                                margin_top: Some(px(12.0)),
                                font_size: Some(px(14.0)),
                                color: Some(col(theme::TEXT_MUTED)),
                                ..Default::default()
                            }) { "No direct messages yet — search or start one above.".to_string() }
                        }
                        scroll_view(style = StyleRules {
                            flex_grow: Some(grow(1.0)),
                            ..Default::default()
                        }) { rows }
                    }
                    // The profile bar at the bottom of the list column, as the
                    // server sidebar has it (Discord convention).
                    { (profile_entry)() }
                }
            }
        };

    let list = ui! {
        match (live_dms.get(), presence_rev.get()) {
            key => {{ (render)(&key) }},
        }
    };
    list
}

// --- conversation ------------------------------------------------------------

/// One row of the open conversation.
#[derive(Debug, Clone, PartialEq)]
enum DmRow {
    /// A run of blocked people's messages, by id.
    Hidden(Vec<i64>),
    Message {
        id: i64,
        author: String,
        /// Whose card and menu the author's name and picture open.
        card: Option<i64>,
        body: String,
        when: String,
        full: String,
        edited: bool,
        grouped: bool,
        /// Moves when names change, so that rows draw the new ones.
        names_rev: u64,
    },
}

impl DmRow {
    fn render(&self, revealed: Signal<Vec<i64>>, rev: Signal<u32>) -> Element {
        match self {
            DmRow::Hidden(ids) => crate::blocks::hidden_run_row(ids.clone(), revealed, rev),
            DmRow::Message { author, card, body, when, full, edited, grouped, .. } => message_row(
                author,
                theme::ACCENT,
                body,
                when.clone(),
                full.clone(),
                *edited,
                *grouped,
                card.map(crate::mentions::author_press),
            ),
        }
    }
}

/// The rows for the messages in `buf` (oldest first). Consecutive messages by
/// one author share a header, and a run of messages from `blocked` people folds
/// into one row until its ids are among `shown`. `card` is the person (user id,
/// username) whose name opens their card.
fn dm_rows(
    buf: &[LiveDmMsg],
    blocked: &[String],
    shown: &[i64],
    card: Option<&(i64, String)>,
    now: i64,
    names_rev: u64,
) -> Vec<DmRow> {
    let mut rows = Vec::with_capacity(buf.len());
    let mut hidden: Vec<i64> = Vec::new();
    // Who wrote the message above and when, while a message can join it.
    let mut above: Option<(&str, i64)> = None;
    for (author, body, sent, edited_at, id) in buf {
        if blocked.contains(author) && !shown.contains(id) {
            hidden.push(*id);
            continue;
        }
        if !hidden.is_empty() {
            rows.push(DmRow::Hidden(std::mem::take(&mut hidden)));
            above = None;
        }
        let sent = ms_to_secs(*sent);
        let edited = edited_at.is_some();
        rows.push(DmRow::Message {
            id: *id,
            author: author.clone(),
            card: card.filter(|(_, name)| name == author).map(|(user_id, _)| *user_id),
            body: body.clone(),
            when: format_when(sent, now),
            full: format_full_when(sent),
            edited,
            // An edited message keeps its own header, where the marker stands.
            grouped: !edited && above.is_some_and(|(who, at)| same_group(who, at, author, sent)),
            names_rev,
        });
        above = Some((author, sent));
    }
    if !hidden.is_empty() {
        rows.push(DmRow::Hidden(hidden));
    }
    rows
}

/// The open conversation: its title, its messages and the message box, with a
/// group's member list beside them. Each part redraws by itself, so a message
/// that arrives adds one row and leaves the others and the message box alone.
///
/// Sending calls `send_dm_message`; the message arrives back through the
/// gateway's `DmMessage` frame, which `dm_incoming_effect` appends to `msgs`.
fn live_dm_conversation(
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    picker: Signal<Option<crate::group_dm::Picker>>,
    members_open: Signal<bool>,
    blocked: Signal<Vec<crate::blocks::BlockedUser>>,
    send_failed: Signal<bool>,
) -> Element {
    let open_dm = memo(move || {
        let open = active.get()?;
        live_dms.get().into_iter().find(|dm| dm.channel_id == open)
    });
    let follow = Follow::new();
    {
        let follow = follow.clone();
        runtime_core::effect!({
            let _ = active.get();
            follow.open_at_newest();
        });
    }
    // Blocked messages the reader chose to show, by id.
    let revealed: Signal<Vec<i64>> = signal(Vec::new());
    let rows = memo(move || {
        let _ = (rev.get(), active.get(), crate::mentions::revision());
        let blocked: Vec<String> = blocked.get().into_iter().map(|b| b.username).collect();
        dm_rows(
            &msgs.borrow(),
            &blocked,
            &revealed.get(),
            open_dm.get().as_ref().and_then(other_person).as_ref(),
            crate::data::now_secs(),
            crate::mentions::names_version(),
        )
    });
    let side_panel = switch(
        move || open_dm.get().filter(|dm| dm.is_group && members_open.get() && !crate::app::mobile::is_phone()),
        |dm: &Option<Dm>| dm.as_ref().map_or_else(|| fragment(Vec::new()), crate::group_dm::members_panel),
    );
    ui! {
        view(style = StyleRules {
            flex_grow: Some(grow(1.0)),
            flex_direction: Some(FlexDirection::Row),
            overflow: Some(Overflow::Hidden),
            ..Default::default()
        }) {
            view(style = StyleRules {
                flex_grow: Some(grow(1.0)),
                min_width: Some(px(0.0)),
                background: Some(col(theme::BG_PRIMARY)),
                flex_direction: Some(FlexDirection::Column),
                overflow: Some(Overflow::Hidden),
                ..Default::default()
            }) {
                if active.get().is_some() {
                    DmHeader(dm = open_dm, picker = picker, members_open = members_open)
                    DmMessages(rows = rows, follow = follow.clone(), revealed = revealed, rev = rev)
                    DmComposer(active = active, follow = follow.clone(), send_failed = send_failed)
                } else {
                    DmHint(text = "Select a conversation", glyph = Some(icons_lucide::MESSAGE_CIRCLE))
                }
            }
            side_panel
        }
    }
}

/// The open conversation's messages, or a hint while there are none.
#[component]
fn DmMessages(
    #[prop(required)] rows: Memo<Vec<DmRow>>,
    #[prop(required)] follow: Follow,
    #[prop(required)] revealed: Signal<Vec<i64>>,
    #[prop(required)] rev: Signal<u32>,
) -> Element {
    ui! {
        if rows.get().is_empty() {
            DmHint(text = "No messages yet")
        } else {
            MessageScroller(test_id = "dm-scroll", follow = follow.clone()) {
                for row in rows, key = row_key(&row) {
                    { row.render(revealed, rev) }
                }
            }
        }
    }
}

/// The other person in a direct conversation, as (user id, username).
fn other_person(dm: &Dm) -> Option<(i64, String)> {
    let me = current_user_id();
    dm.participants.iter().find(|p| !dm.is_group && p.user_id != me).map(|p| (p.user_id, p.username.clone()))
}

/// A muted line in the middle of the pane, under an optional icon.
#[component]
fn DmHint(#[prop(static)] text: &'static str, #[prop(static)] glyph: Option<runtime_core::IconData>) -> Element {
    ui! {
        view(style = StyleRules {
            flex_grow: Some(grow(1.0)),
            align_items: Some(AlignItems::Center),
            justify_content: Some(JustifyContent::Center),
            ..Default::default()
        }) {
            if let Some(glyph) = glyph {
                view(style = StyleRules {
                    width: Some(px(56.0)),
                    height: Some(px(56.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::Center),
                    ..Default::default()
                }) {
                    icon(glyph).color(move || theme::live(theme::TEXT_MUTED)).size(28.0)
                }
            }
            text(style = StyleRules {
                font_size: Some(px(14.0)),
                color: Some(col(theme::TEXT_MUTED)),
                ..Default::default()
            }) { text }
        }
    }
}

/// The bar over a conversation: its title, and for a group the member count and
/// the "add people" and "members" buttons.
#[component]
fn DmHeader(
    #[prop(required)] dm: Memo<Option<Dm>>,
    #[prop(required)] picker: Signal<Option<crate::group_dm::Picker>>,
    #[prop(required)] members_open: Signal<bool>,
) -> Element {
    let is_group = memo(move || dm.get().is_some_and(|dm| dm.is_group));
    let title = switch(
        move || dm.get(),
        |dm: &Option<Dm>| match dm {
            Some(dm) => {
                let dm = dm.clone();
                ui! { DmTitle(dm = dm) }
            }
            None => fragment(Vec::new()),
        },
    );
    ui! {
        view(style = StyleRules {
            padding_top: Some(px(10.0)),
            padding_bottom: Some(px(10.0)),
            padding_left: Some(px(16.0)),
            padding_right: Some(px(16.0)),
            border_bottom_width: Some(border_width(1.0)),
            border_bottom_color: Some(col(theme::BG_TERTIARY)),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            gap: Some(px(12.0)),
            ..Default::default()
        }) {
            { crate::app::mobile::back_button("dm-mobile-back", || crate::app::mobile::show(crate::app::mobile::Pane::List)) }
            title
            // The e2ee lock shows only when the backend truly encrypts;
            // IdeaChat stores plaintext, so it stays off.
            if crate::backend::capabilities().e2ee {
                view(test_id = "dm-e2ee-lock") {
                    icon(icons_lucide::LOCK).color(|| theme::live(theme::TEXT_MUTED)).size(14.0)
                }
            }
            view(style = StyleRules { flex_grow: Some(grow(1.0)), ..Default::default() }) {}
            if is_group.get() {
                view(style = StyleRules {
                    flex_direction: Some(FlexDirection::Row),
                    align_items: Some(AlignItems::Center),
                    gap: Some(px(4.0)),
                    ..Default::default()
                }) {
                    text(style = StyleRules { font_size: Some(px(13.0)), color: Some(col(theme::TEXT_MUTED)), ..Default::default() }) {
                        move || format!("{} members", dm.get().map_or(0, |dm| dm.participants.len()))
                    }
                    IconButton(
                        test_id = "group-add-people",
                        label = "Add People",
                        glyph = icons_lucide::USER_PLUS,
                        size = IconButtonSize::Large,
                        side = ElementSide::Below,
                        on_press = move || picker.set(dm.get().map(|dm| crate::group_dm::Picker::AddTo(dm.channel_id))),
                    )
                    IconButton(
                        test_id = "group-members-toggle",
                        label = "Show Member List",
                        active = members_open,
                        active_label = Some("Hide Member List"),
                        glyph = icons_lucide::USERS,
                        size = IconButtonSize::Large,
                        side = ElementSide::Below,
                        on_press = move || members_open.set(!members_open.get()),
                    )
                }
            }
        }
    }
}

/// The title of `dm`. A press on a group's name edits it; a right-click on a
/// person's opens their menu.
#[component]
fn DmTitle(#[prop(required)] dm: Dm) -> Element {
    let renaming = signal(false);
    let name = signal(dm.name.clone().unwrap_or_default());
    let alive = runtime_core::ScopeAlive::current();
    let person = other_person(&dm).map(|(user_id, _)| user_id);
    let cid = dm.channel_id;
    ui! {
        if renaming.get() {{
            let alive = alive.clone();
            let save = move |ev: &KeyEvent| match ev.key.as_str() {
                "Enter" => {
                    runtime_core::spawn_then_in(&alive, crate::backend::rename_group_dm(cid, name.get()), move |result| {
                        match result {
                            Ok(_) => renaming.set(false),
                            Err(e) => crate::toast::failed(e),
                        }
                    });
                    KeyOutcome::PreventDefault
                }
                "Escape" => {
                    renaming.set(false);
                    KeyOutcome::PreventDefault
                }
                _ => KeyOutcome::Default,
            };
            ui! {
                text_input(
                    value = name,
                    on_change = move |v: String| name.set(v),
                    placeholder = "Group name (Enter to save, Esc to cancel)",
                    style = StyleRules {
                        width: Some(px(320.0)),
                        padding_left: Some(px(8.0)),
                        font_size: Some(px(15.0)),
                        color: Some(col(theme::TEXT_STRONG)),
                        ..crate::style_helpers::text_field_style()
                    },
                )
                .on_key_down(save)
            }
        }} else {{
            let (shown, current) = (dm.clone(), dm.name.clone().unwrap_or_default());
            let is_group = dm.is_group;
            ui! {
                view(style = StyleRules { min_width: Some(px(0.0)), ..Default::default() }) {
                    text(style = StyleRules {
                        font_size: Some(px(15.0)),
                        font_weight: Some(FontWeight::SemiBold),
                        color: Some(col(theme::TEXT_STRONG)),
                        min_width: Some(px(0.0)),
                        ..Default::default()
                    }) {
                        move || {
                            crate::mentions::people_revision();
                            crate::group_dm::dm_title(&shown)
                        }
                    }
                }
                .on_touch(move |ev| {
                    if is_group && ev.phase == TouchPhase::Ended {
                        name.set(current.clone());
                        renaming.set(true);
                    }
                    if let Some(user_id) = person.filter(|_| is_user_menu_press(ev)) {
                        crate::mentions::open_user_menu(user_id, ev.window_position.x, ev.window_position.y);
                    }
                    TouchResponse::CONSUMED
                })
            }
        }}
    }
}

/// The message box under a conversation: the text, Enter to send it, and the
/// GIF and sticker pickers. It is built once and stays while messages arrive,
/// so the caret stays in it.
#[component]
fn DmComposer(
    #[prop(required)] active: Signal<Option<i64>>,
    #[prop(required)] follow: Follow,
    #[prop(required)] send_failed: Signal<bool>,
) -> Element {
    let text: Signal<String> = signal(String::new());
    let gif_open: Signal<bool> = signal(false);
    let sticker_open: Signal<bool> = signal(false);
    drafts::keep(
        active,
        move || drafts::Draft { text: text.get(), ..Default::default() },
        move |draft| text.set(draft.text),
    );
    // Another conversation closes the pickers.
    runtime_core::effect!({
        let _ = active.get();
        gif_open.set(false);
        sticker_open.set(false);
    });
    let alive = runtime_core::ScopeAlive::current();

    let on_enter = {
        let alive = alive.clone();
        move |ev: &KeyEvent| {
            if ev.key != "Enter" || ev.shift || ev.ctrl || ev.alt || ev.meta {
                return KeyOutcome::Default;
            }
            let Some(cid) = active.get() else { return KeyOutcome::PreventDefault };
            let body = text.get();
            if body.trim().is_empty() {
                return KeyOutcome::PreventDefault;
            }
            text.set(String::new());
            follow.to_newest();
            // A failed send shows the "Failed to send - Retry" banner, and puts
            // the draft back while the box is still empty and the same
            // conversation is still open, so a refusal never loses the message.
            runtime_core::spawn_then_in(&alive, crate::backend::send_dm_message(cid, body.clone(), None), move |result| {
                if result.is_err() {
                    send_failed.set(true);
                    if restores_failed_draft(true, text.get().is_empty(), active.get() == Some(cid)) {
                        text.set(body);
                    }
                }
            });
            KeyOutcome::PreventDefault
        }
    };

    // A picked GIF or sticker is a message of its own; the typed draft stays.
    let send_picked = move |body: String, sticker_id: Option<i64>| {
        gif_open.set(false);
        sticker_open.set(false);
        let Some(cid) = active.get() else { return };
        runtime_core::spawn_then_in(&alive, crate::backend::send_dm_message(cid, body, sticker_id), move |result| {
            if result.is_err() {
                send_failed.set(true);
            }
        });
    };
    let on_gif: Rc<dyn Fn(discord_server::gifs::Gif)> = {
        let send = send_picked.clone();
        Rc::new(move |gif| send(discord_server::gifs::gif_message(&gif), None))
    };
    let on_sticker: Rc<dyn Fn(crate::backend::Sticker)> =
        Rc::new(move |sticker| send_picked(String::new(), Some(sticker.id)));

    // The pickers float over the box's right end, as in a channel.
    let picker_style = StyleRules {
        position: Some(Position::Absolute),
        right: Some(px(16.0)),
        bottom: Some(px(GIF_PICKER_BOTTOM_PX)),
        ..Default::default()
    };
    let sticker_style = picker_style.clone();
    ui! {
        // One rounded bar: the borderless input fills most of it, and the
        // pickers' buttons stand inside on the right.
        view(style = StyleRules {
            min_height: Some(px(44.0)),
            padding_left: Some(px(4.0)),
            padding_right: Some(px(4.0)),
            background: Some(col(theme::BG_INPUT)),
            gap: Some(px(8.0)),
            position: Some(Position::Relative),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            flex_shrink: Some(grow(0.0)),
            ..rounded(8.0)
        }) {
            SendFailedIndicator(failed = send_failed)
            text_input(value = text, on_change = move |typed: String| text.set(typed), placeholder = "Message", style = StyleRules {
                flex_grow: Some(grow(1.0)),
                ..crate::style_helpers::text_field_style()
            }, test_id = "live-dm-composer").on_key_down(on_enter)
            gif_button(gif_open, vec![sticker_open])
            if gif_open.get() {
                view(style = picker_style.clone()) {
                    GifPicker(on_pick = Some(on_gif.clone()))
                }
            }
            if sticker_open.get() {
                view(style = sticker_style.clone()) {
                    StickerPicker(on_pick = Some(on_sticker.clone()))
                }
            }
            StickerButton(on = sticker_open, close_others = vec![gif_open])
        }
    }
}

// --- gateway inbound ---------------------------------------------------------

/// Watch the realtime gateway for inbound `WsServerMsg::DmMessage` frames and
/// append them to the live DM message buffer. This is the client half of the
/// send path: the composer calls `send_dm_message` and the server pushes the
/// frame back to every participant (the sender included), so a freshly sent
/// message — and any message the other participant sends — lands here,
/// deduped on `message_id`, and the list rebuilds via `rev`.
///
/// `frame_seq` must be `gateway.incoming()` (the per-frame value signal); this
/// is the same "watch every frame" side-effect idiom as `app.rs`'s
/// `gateway_incoming_effect`, but scoped to DM frames only and mounted inside
/// the live DM overlay so it only does work when the overlay is open.
pub fn dm_incoming_effect(
    frame_seq: Signal<Option<discord_server::server_settings::WsServerMsg>>,
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
) -> Element {
    let dm_buf = msgs.clone();
    let dm_rev = rev.clone();
    let dm_active = active.clone();
    let render =
        move |frame: &Option<discord_server::server_settings::WsServerMsg>| -> Element {
            if let Some(discord_server::server_settings::WsServerMsg::DmChanged { .. }) = frame {
                crate::group_dm::refresh(live_dms, dm_active, dm_buf.clone(), dm_rev);
            }
            if let Some(discord_server::server_settings::WsServerMsg::DmMessage {
                message_id,
                dm_id,
                author_username,
                content,
                created_at,
                sticker,
                ..
            }) = frame
            {
                let dm_id = *dm_id;
                // A sticker message has no text: its row shows the sticker.
                let content = &crate::sticker_msgs::dm_body(*message_id, sticker.as_ref(), content);
                // A message in a DM this client has never seen (the other
                // person just started it) means the list is stale: refetch it
                // so the new row shows up live.
                if !live_dms.get().iter().any(|d| d.channel_id == dm_id) {
                    crate::group_dm::refresh(live_dms, dm_active, dm_buf.clone(), dm_rev);
                    return ui! {
                        view(style = StyleRules {
                            height: Some(px(0.0)),
                            ..Default::default()
                        }) {}
                    };
                }
                // Only buffer frames for the currently-open conversation —
                // the buffer holds exactly one DM's history at a time, and
                // re-selecting a DM re-fetches its history anyway, so
                // off-screen DMs never accumulate stale rows.
                if dm_active.get() == Some(dm_id) {
                    let changed = {
                        let mut buf = dm_buf.borrow_mut();
                        // Dedup: a `DmMessage` frame can be delivered more than
                        // once (reconnect replay, a sender's second socket), so
                        // drop a frame whose wire id is already buffered.
                        if dm_already_buffered(&buf, *message_id) {
                            return ui! {
                                view(style = StyleRules {
                                    height: Some(px(0.0)),
                                    ..Default::default()
                                }) {}
                            };
                        }
                        buf.push((
                            author_username.clone(),
                            content.clone(),
                            *created_at,
                            None,
                            *message_id,
                        ));
                        true
                    };
                    if changed {
                        dm_rev.set(dm_rev.get() + 1);
                    }
                }
            }
            ui! {
                view(style = StyleRules {
                    height: Some(px(0.0)),
                    ..Default::default()
                }) {}
            }
        };

    ui! {
        match frame_seq.get() {
            key => {{ (render)(&key) }},
        }
    }
}

// --- full-screen overlay -----------------------------------------------------

/// The whole live DM area: the list column + the active conversation + the
/// gateway `DmMessage` inbound effect. This is the surface the rail entry
/// mounts (inside its own full-screen overlay region built in `app.rs`, the
/// same paint-last idiom as the mock `dm_region`).
///
/// `live_dms` is the fetched conversation list, `active` the selected DM id,
/// `msgs`/`rev` the fetched-history buffer + rebuild counter, `new_id` the
/// "Find or start a conversation" draft, `friends`/`members` the people it
/// searches, and `frame_seq` the gateway's per-frame value
/// signal (the effect watches it for `DmMessage` frames). All are owned in
/// `app_shell` scope so state survives a close/re-open.
pub fn live_dm_screen(
    live_dms: Signal<Vec<Dm>>,
    active: Signal<Option<i64>>,
    msgs: Rc<RefCell<Vec<LiveDmMsg>>>,
    rev: Signal<u32>,
    new_id: Signal<String>,
    friends: Signal<Vec<crate::friends_view::FriendRow>>,
    members: Signal<Vec<crate::moderation::MemberInfo>>,
    frame_seq: Signal<Option<discord_server::server_settings::WsServerMsg>>,
    friends_entry: Rc<dyn Fn() -> Element>,
    friends_open: Signal<bool>,
    friends_panel: Rc<dyn Fn() -> Element>,
    presence: Rc<RefCell<HashMap<i64, String>>>,
    presence_rev: Signal<u32>,
    blocked: Signal<Vec<crate::blocks::BlockedUser>>,
    send_failed: Signal<bool>,
    profile_entry: Rc<dyn Fn() -> Element>,
) -> Element {
    let effect = dm_incoming_effect(frame_seq, live_dms, active.clone(), msgs.clone(), rev.clone());
    let picker: Signal<Option<crate::group_dm::Picker>> = signal(None);
    let members_open = signal(true);
    let picker_el = crate::group_dm::picker_dialog(picker, live_dms, active, msgs.clone(), rev);
    // Main area: the selected DM conversation, or — while the Friends panel
    // is open (toggled by the "Friends" entry at the top of the list column)
    // — the panel itself. `Element` is not `Clone`, so the panel and the
    // entry both enter as factories; all their state is signals owned in
    // app_shell scope, so rebuilding per render is cheap and state-stable.
    let conv_msgs = msgs.clone();
    let conv_dms = live_dms.clone();
    let conv_active = active.clone();
    let conv_rev = rev.clone();
    let main = ui! {
        if friends_open.get() {
            { (friends_panel)() }
        } else {
            {
                live_dm_conversation(
                    conv_dms.clone(),
                    conv_active.clone(),
                    conv_msgs.clone(),
                    conv_rev.clone(),
                    picker,
                    members_open,
                    blocked,
                    send_failed,
                )
            }
        }
    };
    ui! {
        view(style = StyleRules {
            width: Some(pct(100.0)),
            height: Some(pct(100.0)),
            flex_direction: Some(FlexDirection::Row),
            overflow: Some(Overflow::Hidden),
            position: Some(runtime_core::Position::Relative),
            ..Default::default()
        }) {
            // On a phone only one of the list and the conversation shows.
            view(style = move || StyleRules {
                flex_direction: Some(FlexDirection::Row),
                flex_shrink: Some(grow(0.0)),
                flex_grow: Some(grow(if crate::app::mobile::is_phone() && !crate::app::mobile::hidden(crate::app::mobile::Pane::List) { 1.0 } else { 0.0 })),
                width: crate::app::mobile::hidden(crate::app::mobile::Pane::List).then(|| px(0.0)),
                overflow: Some(Overflow::Hidden),
                ..Default::default()
            }) {
                live_dm_list(live_dms.clone(), active.clone(), msgs.clone(), rev.clone(), new_id, friends, members, friends_entry, picker, presence.clone(), presence_rev.clone(), friends_open.clone(), profile_entry.clone())
            }
            view(style = move || StyleRules {
                flex_direction: Some(FlexDirection::Row),
                flex_grow: Some(grow(if crate::app::mobile::hidden(crate::app::mobile::Pane::Chat) { 0.0 } else { 1.0 })),
                width: crate::app::mobile::hidden(crate::app::mobile::Pane::Chat).then(|| px(0.0)),
                overflow: Some(Overflow::Hidden),
                ..Default::default()
            }) {
                main
            }
            effect
            picker_el
        }
    }
}
