//! Member lists: mock and live member panels, member rows, the profile panel, roles and moderation action menus, and the member filter.
//! Split out of `app.rs`; `use super::*` keeps app.rs's imports and shared
//! colors/helpers in scope.

use crate::menu::MenuItem;
use crate::presence_dot::PresenceDot;
use super::*;
use runtime_core::primitives::portal::ViewportRect;

/// The live member row's avatar chip size (px): the same 32px circle the
/// mock `member_row` and the user panel draw.
const MEMBER_CHIP_SIZE: f32 = 32.0;

/// Offline rows render at this opacity (Discord dims offline members).
const MEMBER_OFFLINE_OPACITY: f32 = 0.5;

/// The active live server's member roster: the distinct author labels that have
/// posted in any of its channels (from the already-buffered gateway messages).
/// No backend call — pure reuse of the data the client already holds. If no
/// channel is open yet (no frames buffered) and nothing has posted, fall back
/// to the signed-in user's own label so `@` still has a match.
pub(super) fn live_member_roster(
    live_channels: &[crate::servers::ChannelSummary],
    live_messages: &HashMap<i64, Vec<LiveMsg>>,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for c in live_channels {
        if let Some(msgs) = live_messages.get(&c.id) {
            for (_mid, _aid, author, _body, _ts, _edited, _reply_to) in msgs {
                if !names.contains(author) {
                    names.push(author.clone());
                }
            }
        }
    }
    if names.is_empty() {
        let my = crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst);
        if my != 0 {
            names.push(format!("user {}", my));
        }
    }
    names.sort();
    names
}

/// Whether a measured row rect is a usable menu anchor: a node that is
/// detached, hidden or not yet laid out measures zero in BOTH dimensions
/// (the framework's own degeneracy criterion — the portal handler keeps the
/// last rect only "when the trigger disappears or measures zero in both
/// dimensions"). Placing the menu from such a measurement puts it at the
/// window's top-left origin (the backend computes top = 0 + 0 + offset,
/// left = 0), so the measurement is reported as unmeasurable instead and
/// the backend keeps its centered fallback, then tracks the row again once
/// it lays out. A caret-like zero-width, positive-height measurement stays
/// usable.
pub(super) fn row_menu_rect_is_usable(rect: &ViewportRect) -> bool {
    rect.width != 0.0 || rect.height != 0.0
}

/// The anchor rect for a row action menu: `None` when the row cannot be
/// measured (an unfilled ref — the row has not mounted) or its measurement
/// is degenerate (zero in both dimensions, [`row_menu_rect_is_usable`]).
/// [`action_menu`] mounts its overlay through [`chan_menu_anchor`], so the
/// channel-row Rename/Delete menu never lands on the window origin; pinned
/// by `chan_menu_anchor_rule_pinned` in `sidebar.rs`.
pub(super) fn usable_menu_rect(rect: Option<ViewportRect>) -> Option<ViewportRect> {
    rect.filter(|r| row_menu_rect_is_usable(r))
}

/// The anchor for the row action menus (channel rows, category headers,
/// member rows — everything [`action_menu`] renders): the ROW's own
/// viewport rect, measured by the framework from the `Ref<ViewHandle>`
/// bound to the row. The opening event's coordinates are never read — the
/// row's/gear's touch handler only sets the open signal — so a touch,
/// keyboard or synthetic event without usable coordinates anchors exactly
/// the same as a real one. When the row cannot be measured the anchor
/// reports `None` ([`usable_menu_rect`]) and the web backend centers the
/// overlay until the first real measurement, then tracks the row.
fn chan_menu_anchor(row: Ref<ViewHandle>) -> AnchorTarget {
    let inner = AnchorTarget::from(row);
    AnchorTarget::from_fn(move || usable_menu_rect(inner.rect()))
}

/// A small popup menu under the row it belongs to (a channel's, a category's).
/// The open one is named by a SHARED `Signal<Option<i64>>`: the row's handler
/// sets it to `Some(key)`, so one menu shows at a time. There is no backdrop,
/// so the rest of the screen stays in use; the click-outside layer closes it.
/// `rows` are (label, takes something away, handler); a press on one runs its
/// handler and closes the menu.
pub(super) fn action_menu(
    open: Signal<Option<i64>>,
    key: i64,
    anchor: Ref<ViewHandle>,
    rows: Vec<(String, bool, Rc<dyn Fn()>)>,
) -> Element {
    ui! {
        if open.get() == Some(key) {
            anchored_overlay(
                target = chan_menu_anchor(anchor),
                side = ElementSide::Below,
                align = ElementAlign::Start,
                offset = 6.0,
                backdrop = BackdropMode::None,
            ) {
                view(style = StyleRules { width: Some(px(200.0)), ..crate::style_helpers::menu_panel() }) {
                    for (label, danger, run) in rows.clone().into_iter() {
                        MenuItem(
                            label = label,
                            danger = danger,
                            on_press = move || {
                                run();
                                open.set(None);
                            },
                        )
                    }
                }
                .on_touch(|_| TouchResponse::CONSUMED)
            }
        }
    }
}

/// The live-server member panel: the real membership of the active backend
/// server (fetched from the `#[server]` `list_members` endpoint, owner-first)
/// rendered as a right-side column — the live counterpart of the mock
/// `member_panel`. Each member row shows the
/// presence dot, the member's avatar chip (when the backend carries one) and
/// their username + role chip — the same content contract as the mock
/// `member_row` / the current user's row.
pub(super) fn live_member_panel(
    members: Signal<Vec<crate::moderation::MemberInfo>>,
    presence: Rc<RefCell<HashMap<i64, String>>>,
    popup: super::user_popups::UserPopupCtx,
) -> Element {
    // Snapshot of the current roster. The panel is rebuilt (by the caller's
    // `switch` keyed on this signal) whenever the roster changes, so a local
    // snapshot is always current here.
    let roster = members.get();
    // Snapshot the live presence map the same way. A member absent from it
    // reads as grey offline below.
    let presence: HashMap<i64, String> = presence.borrow().clone();
    // The signed-in user's own numeric id — their own row is marked "(you)" and
    // the rest is left to the backend's permission checks (no client-side
    // pre-computation). `CURRENT_USER_ID` is `0` when signed out, which can't
    // match a real member id, so `(you)` simply never appears.
    let self_id: i64 = crate::auth::CURRENT_USER_ID
        .load(std::sync::atomic::Ordering::SeqCst);

    // Shared styles (built once per rebuild; `StyleRules` is not `Copy`, so the
    // per-row styles are written INLINE inside the loop, the `member_role_list`
    // idiom — nothing non-`Copy` is captured across the loop boundary).
    let name_style = StyleRules {
        font_size: Some(px(14.0)),
        font_weight: Some(FontWeight::SemiBold),
        color: Some(col(TEXT)),
        flex_grow: Some(grow(1.0)),
        flex_shrink: Some(grow(0.0)),
        overflow: Some(Overflow::Hidden),
        ..Default::default()
    };

    // Build the rows as a local `Vec<Element>` (the mock `member_panel` shape).
    // Discord groups the roster into ONLINE / OFFLINE sections. Online = any
    // presence status other than offline (idle and DND count as online); a
    // member missing from the presence snapshot is offline. Rows go into two
    // buckets; each keeps the roster's existing order (push order).
    let mut online_rows: Vec<Element> = Vec::<Element>::new();
    let mut offline_rows: Vec<Element> = Vec::<Element>::new();
    // Roles set to display separately get their own section above ONLINE: (role id, its position, its name, the rows).
    let mut grouped_rows: Vec<(i64, i64, String, Vec<Element>)> = Vec::new();
    // Alphabetical by the name shown, inside every section (the sort is stable, so equal names keep the roster's order).
    let mut sorted: Vec<crate::moderation::MemberInfo> = roster.iter().cloned().collect();
    sorted.sort_by_key(|m| crate::auth::shown_name(&m.username).to_lowercase());
    for member in sorted.iter() {
        let member_id = member.user_id;
        let is_self = member_id == self_id;
        // Fresh per-iteration clones of every style used below -- the whole
        // `ui! { ... }` row block compiles to one closure per iteration, and
        // a style declared once above this loop gets moved into that
        // closure on iteration 1, leaving nothing for iteration 2+ (the
        // same "StyleRules moved twice" class of bug documented elsewhere
        // in nodes.yaml's b60 history; the fix there was the same: clone
        // before the loop body captures it, not just at each use site).
        let name_style = name_style.clone();
        // name_style is used in two mutually-exclusive branches below, but
        // the ui! macro's own parser doesn't support a nested `let` inside a
        // branch (tried it -- breaks its DSL parsing), so each branch gets
        // its own pre-made clone here instead, outside the macro entirely.
        let mut name_style_self_branch = name_style.clone();
        let mut name_style_other_branch = name_style;
        if let Some(hex) = crate::mentions::name_color(&member.username) {
            if !hex.is_empty() {
                name_style_self_branch.color = Some(crate::theme::fixed(&hex));
                name_style_other_branch.color = Some(crate::theme::fixed(&hex));
            }
        }
        // Live presence dot for this row. `presence` is the snapshot taken at
        // the top of the fn (rebuilt on every `live_presence_rev` bump); the
        // status string is whatever this member last reported over the gateway.
        // Absent (no frame yet — e.g. right after the roster first loads) and
        // any value the backend doesn't send are both rendered as the offline
        // grey. The colors mirror the mock `Status::color()` convention so the
        // live panel reads like the mock one: green online, amber away (the
        // server's idle state), grey offline.
        // Grouping: a member is OFFLINE only when their status string is
        // "offline" or absent from the snapshot; every other status (online,
        // away/idle, dnd) counts as online, like Discord.
        let is_offline = match presence.get(&member_id).map(|s| s.as_str()) {
            Some("online") => false,
            Some("away") => false,
            Some("idle") => false,
            Some("dnd") => false,
            Some("do_not_disturb") => false,
            _ => true,
        };
        // Live presence dot for this row: the shared status→colour map.
        let status = presence.get(&member_id).map(|s| s.as_str()).unwrap_or("offline");
        let presence_color = crate::presence_dot::presence_status_role(status);
        // Names the shown status for the robot suite (`member-presence-dnd`, ...).
        let presence_test_id: &'static str = match status {
            "online" => "member-presence-online",
            "away" | "idle" => "member-presence-away",
            "dnd" | "do_not_disturb" => "member-presence-dnd",
            _ => "member-presence-offline",
        };
        // The row's avatar: the shared `avatar_chip` helper — uploaded image
        // when the client registry has one, else the letter chip — in a
        // `Position::Relative` wrapper carrying the presence dot absolutely at
        // the bottom-right corner with a panel-bg ring (same structure as the
        // mock `member_row` and the user panel's status dot).
        let chip = crate::avatar_chip::avatar_chip(
            member.username.as_str(),
            BUTTON,
            MEMBER_CHIP_SIZE,
        );
        let avatar_wrap_style = StyleRules {
            position: Some(Position::Relative),
            width: Some(px(MEMBER_CHIP_SIZE)),
            height: Some(px(MEMBER_CHIP_SIZE)),
            flex_shrink: Some(grow(0.0)),
            ..Default::default()
        };
        // The shared 10px presence dot with its ring cut out in the panel
        // background — one convention for every surface (member list, DM
        // list, user panel, profile card).
        let dot = ui! { PresenceDot(role = presence_color, ring = BG_SIDEBAR) };

        let row = ui! {
            view(style = StyleRules {
                padding_top: Some(px(6.0)),
                padding_bottom: Some(px(6.0)),
                padding_left: Some(px(12.0)),
                padding_right: Some(px(12.0)),
                flex_direction: Some(FlexDirection::Row),
                align_items: Some(AlignItems::Center),
                gap: Some(px(8.0)),
                // Discord dims offline rows (~50%) but keeps them clickable.
                opacity: Some(Tokenized::Literal(if is_offline { MEMBER_OFFLINE_OPACITY } else { 1.0 })),
                ..Default::default()
            }) {
                // The member's avatar chip: uploaded image when the client
                // registry has one, otherwise the letter chip, with the
                // presence dot overlaid at its bottom-right corner (ring in
                // the panel bg color), like the mock member row / user panel.
                view(style = avatar_wrap_style.clone(), test_id = presence_test_id) {
                    { chip }
                    { dot }
                }
                // Name (+ a "(you)" tag on the signed-in user's own row).
                // flex_shrink 0 + min content: the wrapper must NEVER collapse
                // to zero width (the bug this fixes: shrinking the name's
                // wrapper to fit alongside the row's inline action pills
                // rendered non-self rows with a role badge and NO username).
                view(style = StyleRules {
                    flex_shrink: Some(grow(0.0)),
                    overflow: Some(Overflow::Hidden),
                    ..Default::default()
                }, test_id = "member-row-name") {
                    if is_self {
                        text(style = name_style_self_branch) {
                            format!("{} (you)", crate::auth::shown_name(&member.username))
                        }
                    } else {
                        text(style = name_style_other_branch) { crate::auth::shown_name(&member.username) }
                    }
                }

        }
        // A click opens the member's profile card and a right-click the user
        // menu, both at the press.
        .on_touch(popup.on_press(member_id))
        };
        // An online member with a role that displays separately sits in that role's section (their highest such role);
        // offline members all sit under OFFLINE, as in Discord.
        let section = if is_offline { None } else { crate::mentions::roles_of(member_id).into_iter().find(|r| r.hoist) };
        match section {
            Some(role) => match grouped_rows.iter_mut().find(|g| g.0 == role.id) {
                Some(g) => g.3.push(row),
                None => grouped_rows.push((role.id, role.position, role.name.clone(), vec![row])),
            },
            None if is_offline => offline_rows.push(row),
            None => online_rows.push(row),
        }
    }
    // Highest role first.
    grouped_rows.sort_by(|a, b| b.1.cmp(&a.1));

    // Section headers: same treatment as the mock panel's group labels
    // (uppercase, small, muted, semibold via section_label()) — one per
    // non-empty group, each carrying its count.
    let section_header_style = StyleRules {
        padding_top: Some(px(10.0)),
        padding_bottom: Some(px(2.0)),
        padding_left: Some(px(12.0)),
        ..section_label()
    };
    let online_header = ui! {
        text(style = section_header_style.clone()) {
            format!("ONLINE — {}", online_rows.len())
        }
    };
    let offline_header = ui! {
        text(style = section_header_style.clone()) {
            format!("OFFLINE — {}", offline_rows.len())
        }
    };
    let section_children: Vec<Element> = {
        let mut secs: Vec<Element> = Vec::<Element>::new();
        for (_, _, role_name, rows) in grouped_rows.into_iter() {
            secs.push(ui! {
                text(style = section_header_style.clone()) {
                    format!("{} — {}", role_name.to_uppercase(), rows.len())
                }
            });
            secs.extend(rows.into_iter());
        }
        if !online_rows.is_empty() {
            secs.push(online_header);
            secs.extend(online_rows.into_iter());
        }
        if !offline_rows.is_empty() {
            secs.push(offline_header);
            secs.extend(offline_rows.into_iter());
        }
        secs
    };

    ui! {
        view(style = StyleRules {
            width: Some(px(260.0)),
            flex_shrink: Some(grow(0.0)),
            background: Some(col(BG_SIDEBAR)),
            border_left_width: Some(border_width(1.0)),
            border_left_color: Some(col(BORDER)),
            flex_direction: Some(FlexDirection::Column),
            overflow: Some(Overflow::Hidden),
            ..Default::default()
        }) {
            scroll_view(style = StyleRules {
                flex_grow: Some(grow(1.0)),
                ..Default::default()
            }) { section_children }
        }
    }
}

/// Case-insensitive prefix filter on the roster for the autocomplete dropdown.
pub(super) fn filter_members(q: &str, members: Vec<String>) -> Vec<String> {
    let q = q.to_lowercase();
    members
        .into_iter()
        .filter(|m| m.to_lowercase().starts_with(&q) || crate::auth::shown_name(m).to_lowercase().starts_with(&q))
        .collect()
}
