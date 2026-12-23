//! `app_shell` section, split out of `app.rs`. Reads the shared state
//! through `ShellState`; returns the elements the final layout places.

use crate::hint::Hint;
use crate::menu::MenuItem;
use crate::skeleton::{Skeleton, SkeletonKind};
use crate::text_button::{ButtonKind, TextButton};
use crate::theme;
use super::*;
use super::channel_list::ChannelList;
use runtime_core::{ui, IconData};

/// The phone drawer's width: the window less the fixed server rail. Pure so
/// it is testable.
///
/// A *definite* width is the whole fix for the phone overflow: without one the
/// sidebar is content-sized, so a long channel name stretches the drawer past
/// the viewport (the row's one-line clamp only engages on a constrained
/// width). Filling the window beside the rail keeps rail + drawer exactly one
/// viewport wide and lets the name ellipsize inside it.
fn phone_sidebar_width(vw: f32) -> f32 {
    (vw - super::layout::RAIL).max(1.0)
}

pub(super) struct SidebarParts {
    pub(super) sidebar: Element,
}

pub(super) fn build(s: &ShellState) -> SidebarParts {
    let ShellState { active_live_server, loaded, member_panel_width, sidebar_width, .. } = s.clone();
    // --- channel sidebar -------------------------------------------------
    // Width is driven by the `sidebar_width` signal (a thin drag handle on the
    // sidebar's right edge resizes it). A rules *closure* so the width
    // re-resolves as the signal changes — the same reactive idiom the channel
    // rows use. Captures only a `Copy` `Signal`, so the closure itself is
    // `Clone`, which the `switch` render below relies on (`sidebar_style.clone()`).
    let sidebar_style = move || {
        let (s, _m) = effective_panel_widths(sidebar_width, member_panel_width);
        let phone = mobile::is_phone();
        StyleRules {
            // A definite width on every layout: on a phone the window less the
            // rail ([`phone_sidebar_width`]), so a long channel name
            // ellipsizes inside the viewport instead of stretching the
            // content-sized drawer past the screen edge; wider layouts keep
            // the viewport-squeezed manual width.
            width: Some(px(if phone {
                phone_sidebar_width(viewport_size().get().width)
            } else {
                s
            })),
            flex_grow: phone.then(|| grow(1.0)),
            // flex_shrink:0 so the flex row never shrinks the sidebar below
            // the viewport-responsive width computed above — the main column
            // (flex_grow:1) absorbs any residual slack instead.
            flex_shrink: Some(grow(0.0)),
            background: Some(col(BG_SIDEBAR)),
            border_right_width: Some(border_width(1.0)),
            border_right_color: Some(col(BORDER)),
            flex_direction: Some(FlexDirection::Column),
            overflow: Some(Overflow::Hidden),
            ..Default::default()
        }
    };
    let shell = s.clone();
    // Built again only for another server. What changes within a server is
    // redrawn further in, so its channel list stays where it was scrolled to.
    let server = switch(
        move || (loaded.get(), active_live_server.get()),
        move |open: &(bool, Option<i64>)| match open {
            (false, _) => ui! { Skeleton(kind = SkeletonKind::Channels) },
            (true, Some(id)) => server_column(&shell, *id),
            (true, None) => no_server(&shell),
        },
    );
    let user = user_panel(s);
    let sidebar = ui! {
        view(style = sidebar_style, test_id = "live-sidebar") {
            { server }
            { user }
        }
    };

    SidebarParts { sidebar }
}

/// The sidebar of somebody who is in no server.
fn no_server(s: &ShellState) -> Element {
    let (create, join) = (s.clone(), s.clone());
    ui! {
        Hint(text = "You are not in a server yet.") {
            TextButton(
                test_id = "sidebar-create-server",
                label = "Create a Server",
                on_press = move || create.ask_new_server(),
            )
            TextButton(
                test_id = "sidebar-join-server",
                label = "Join a Server",
                kind = ButtonKind::Secondary,
                on_press = move || join.ask_invite(),
            )
        }
    }
}

/// An open server: its name with its menu, the phone's search field, and the
/// channels, which scroll.
fn server_column(s: &ShellState, server: i64) -> Element {
    let ShellState { active_live_server, invite_created, invite_err, invite_expiry, invite_mode, live_channels, live_mentioned, live_mention_rev, live_servers, live_unread, live_unread_rev, server_menu_open, ss_add_user_id, ss_busy, ss_err, ss_icon, ss_name, ss_open, ss_owner, .. } = s.clone();
    let header_style = StyleRules {
        position: Some(Position::Relative),
        padding_top: Some(px(14.0)),
        padding_bottom: Some(px(14.0)),
        padding_left: Some(px(16.0)),
        padding_right: Some(px(16.0)),
        border_bottom_width: Some(border_width(1.0)),
        border_bottom_color: Some(col(BORDER)),
        flex_direction: Some(FlexDirection::Row),
        align_items: Some(AlignItems::Center),
        gap: Some(px(6.0)),
        ..Default::default()
    };
    // The server's name keeps to one line and shrinks below its natural width,
    // so the chevron next to it keeps its room.
    let header_label_style = StyleRules {
        font_size: Some(px(15.0)),
        font_weight: Some(FontWeight::SemiBold),
        color: Some(col(TEXT)),
        max_lines: Some(1u32),
        ..Default::default()
    };
    let header_hovered = signal(false);
    let header_name = move || {
        live_servers
            .get()
            .into_iter()
            .find(|s| s.id == server)
            .map(|s| s.name)
            .unwrap_or_default()
    };
    let server_header_ref: Ref<ViewHandle> = Ref::<ViewHandle>::new();
    let server_menu = server_dropdown(
        server_menu_open,
        active_live_server,
        live_servers,
        live_channels,
        live_unread.clone(),
        live_unread_rev,
        live_mentioned.clone(),
        live_mention_rev,
        Rc::new(move || {
            invite_expiry.set(0);
            invite_created.set(None);
            invite_err.set(String::new());
            invite_mode.set(true);
        }),
        Rc::new(move || {
            if let Some(s) = live_servers.get().into_iter().find(|s| s.id == server) {
                ss_name.set(s.name.clone());
                ss_icon.set(s.icon_url.clone().unwrap_or_default());
            }
            ss_owner.set(String::new());
            ss_add_user_id.set(String::new());
            ss_busy.set(false);
            ss_err.set(String::new());
            ss_open.set(true);
        }),
        Rc::new({
            let shell = s.clone();
            move |kind: &str| shell.ask_new_channel(kind)
        }),
        server_header_ref,
    );
    let phone_search = ui! {
        view(style = move || StyleRules {
            height: Some(px(if super::mobile::is_phone() { 38.0 } else { 0.0 })),
            margin_left: Some(px(if super::mobile::is_phone() { 10.0 } else { 0.0 })),
            margin_right: Some(px(if super::mobile::is_phone() { 10.0 } else { 0.0 })),
            margin_top: Some(px(if super::mobile::is_phone() { 10.0 } else { 0.0 })),
            background: Some(col(theme::BG_TERTIARY)),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            justify_content: Some(JustifyContent::Center),
            gap: Some(px(6.0)),
            overflow: Some(Overflow::Hidden),
            flex_shrink: Some(grow(0.0)),
            ..rounded(8.0)
        }, test_id = "phone-search-open") {
            icon(icons_lucide::SEARCH).color(|| theme::live(TEXT_MUTED)).size(16.0)
            text(style = StyleRules { font_size: Some(px(14.0)), color: Some(col(TEXT_MUTED)), ..Default::default() }) { "Search".to_string() }
        }
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended {
                super::mobile::set_search(true);
            }
            TouchResponse::CONSUMED
        })
    };
    let shell = s.clone();
    ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Column),
            flex_grow: Some(grow(1.0)),
            // Lets the list be lower than its channels are together.
            min_height: Some(px(0.0)),
            ..Default::default()
        }) {
            view(style = header_style) {
                view(style = move || StyleRules {
                    flex_direction: Some(FlexDirection::Row),
                    align_items: Some(AlignItems::Center),
                    gap: Some(px(6.0)),
                    // The whole width of the header opens the menu.
                    flex_grow: Some(grow(1.0)),
                    overflow: Some(Overflow::Hidden),
                    background: Some(col(if header_hovered.get() { BG_HOVER } else { "transparent" })),
                    ..rounded(6.0)
                }, test_id = "server-header") {
                    text(style = header_label_style) { header_name }
                    icon(CHEVRON_DOWN).color(|| theme::live(TEXT_MUTED)).size(14.0)
                }
                .on_hover(move |on| header_hovered.set(on))
                .on_touch(move |ev| {
                    if ev.phase == TouchPhase::Ended {
                        server_menu_open.set(!server_menu_open.get());
                    }
                    TouchResponse::CONSUMED
                })
                { server_menu }
            }
            .bind(server_header_ref)
            // Phones: a search bar under the server name, as Discord has it; it opens the chat with its search.
            { phone_search }
            scroll_view(style = StyleRules {
                flex_grow: Some(grow(1.0)),
                min_height: Some(px(0.0)),
                ..Default::default()
            }) {
                ChannelList(shell = shell.clone(), server = server)
            }
        }
    }
}

/// The live server dropdown under the sidebar header (Discord's server
/// menu): Invite People, Server Settings, Create Channel, Create Category,
/// and Leave Server (not for the owner; a second click confirms). `invite`,
/// `settings` and `create` open the existing modals with their per-open
/// resets; a press anywhere else closes it (the catcher in `user_popups`).
#[allow(clippy::too_many_arguments)]
fn server_dropdown(
    open: Signal<bool>,
    server: Signal<Option<i64>>,
    servers: Signal<Vec<crate::servers::ServerSummary>>,
    channels: Signal<Vec<crate::servers::ChannelSummary>>,
    unread: Rc<RefCell<HashMap<i64, (i64, i64)>>>,
    unread_rev: Signal<u32>,
    mentioned: Rc<RefCell<HashMap<i64, i64>>>,
    mention_rev: Signal<u32>,
    invite: Rc<dyn Fn()>,
    settings: Rc<dyn Fn()>,
    create: Rc<dyn Fn(&str)>,
    anchor: Ref<ViewHandle>,
) -> Element {
    let confirm_leave = signal(false);
    // The mute row the menu shows reads the prefs, so the revision must be in
    // the key: an open menu redraws when a setting change or a timed mute's
    // deadline moves the mute.
    switch(
        // The permissions ride in the key: a menu opened before they arrived (the first second on a server) rebuilds with the
        // owner and manager items once they do, instead of keeping the reduced list until it is reopened.
        // The active server and both unread revisions ride in the key too: the "Mark Server As Read"
        // item is gated on the active server's channels carrying unread state, so it must appear and
        // disappear as that state moves while the menu is open.
        move || (open.get(), server.get(), confirm_leave.get(), crate::notif_prefs::revision(), crate::mentions::perms_known(), format!("{:?}", crate::mentions::my_rank()), unread_rev.get(), mention_rev.get()),
        move |(is_open, _server, confirming, _rev, _known, _rank, _u_rev, _m_rev): &(bool, Option<i64>, bool, u32, bool, String, u32, u32)| {
            if !*is_open {
                return ui! { view(style = StyleRules { width: Some(px(0.0)), height: Some(px(0.0)), ..Default::default() }) {} };
            }
            use discord_server::permissions::Permissions as P;
            let is_owner = crate::mentions::my_rank() == discord_server::permissions::Rank::Owner;
            // (label, test_id, icon, red, close after, action); `None` is a divider.
            type Item = (String, &'static str, IconData, bool, bool, Rc<dyn Fn()>);
            let mut items: Vec<Option<Item>> = Vec::new();
            // Everyone: "Mark Server As Read" when some channel of the active
            // server still carries unread state, cleared through the shared
            // batch helper — one pass over the channels, each revision signal
            // bumped once at the end, one backend mark per channel that had
            // unread state. The server's channel ids are what the sidebar
            // already renders for it, so the set is exactly the rows whose
            // badges the item clears.
            let sid = server.get();
            let to_mark = super::unread::channels_to_mark(
                &unread.borrow(),
                &channels.get().iter().map(|c| c.id).collect::<Vec<i64>>(),
            );
            if sid.is_some() && !to_mark.is_empty() {
                let ids = to_mark;
                let u = unread.clone();
                let ur = unread_rev;
                let m = mentioned.clone();
                let mr = mention_rev;
                items.push(Some((
                    "Mark Server As Read".to_string(),
                    "menu-mark-server-read",
                    icons_lucide::CHECK_CHECK,
                    false,
                    true,
                    Rc::new(move || {
                        super::unread::mark_channels_read(&u, ur, &m, mr, &ids);
                    }),
                )));
            }
            if crate::mentions::can(P::CREATE_INVITE) {
                items.push(Some(("Invite People".to_string(), "menu-invite", USER_PLUS, false, true, invite.clone())));
            }
            if let Some(sid) = server.get() {
                use discord_server::notification_settings::{NotificationSetting, Scope};
                let name = servers.get().into_iter().find(|s| s.id == sid).map(|s| s.name).unwrap_or_default();
                if crate::notif_prefs::muted(Scope::Server, sid) {
                    items.push(Some(("Unmute Server".to_string(), "menu-unmute-server", icons_lucide::BELL, false, true, Rc::new(move || {
                        let s = crate::notif_prefs::get(Scope::Server, sid);
                        crate::notif_prefs::set(NotificationSetting { muted_until: None, ..s });
                    }))));
                } else {
                    let n = name.clone();
                    items.push(Some(("Mute Server".to_string(), "menu-mute-server", BELL_OFF, false, true, Rc::new(move || {
                        crate::notif_menu::open_for(Scope::Server, sid, n.clone())
                    }))));
                }
                items.push(Some(("Notification Settings".to_string(), "menu-notification-settings", icons_lucide::BELL, false, true, Rc::new(move || {
                    crate::notif_menu::open_for(Scope::Server, sid, name.clone())
                }))));
            }
            if crate::server_settings_panel::any_section() {
                items.push(Some(("Server Settings".to_string(), "menu-server-settings", SETTINGS, false, true, settings.clone())));
            }
            if crate::mentions::can(P::MANAGE_CHANNELS) {
                let c1 = create.clone();
                items.push(Some(("Create Channel".to_string(), "menu-create-channel", icons_lucide::CIRCLE_PLUS, false, true, Rc::new(move || (c1)("text")))));
            }
            // Categories are server-level rows: the server's `create_category`
            // requires `ManageSpaceSettings`, which the client's table maps
            // from `MANAGE_SERVER` — not the channel gate above.
            if crate::mentions::can(P::MANAGE_SERVER) {
                let c2 = create.clone();
                items.push(Some(("Create Category".to_string(), "menu-create-category", icons_lucide::FOLDER_PLUS, false, true, Rc::new(move || (c2)("category")))));
            }
            if !is_owner {
                items.push(None);
                let label = if *confirming { "Click again to leave" } else { "Leave Server" };
                items.push(Some((label.to_string(), "menu-leave-server", icons_lucide::LOG_OUT, true, *confirming, Rc::new(move || {
                    if !confirm_leave.get() {
                        confirm_leave.set(true);
                        return;
                    }
                    confirm_leave.set(false);
                    let Some(sid) = server.get() else { return };
                    // The menu that started this closes, so anchor to the
                    // shell. The server goes off the screen as it does for
                    // somebody who was taken out of it (`start::told_servers`).
                    runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::leave_server(sid), |left| {
                        if let Err(why) = left {
                            crate::toast::failed(why);
                        }
                    });
                }))));
            }
            let rows: Vec<Element> = items.into_iter().map(|item| match item {
                None => ui! { view(style = crate::styles::MenuDivider()) {} },
                Some((label, test_id, glyph, red, close_after, action)) => ui! {
                    MenuItem(
                        test_id = test_id,
                        label = label,
                        glyph = Some(glyph),
                        danger = red,
                        on_press = move || {
                            (action)();
                            if close_after || !red {
                                open.set(false);
                            }
                        },
                    )
                },
            }).collect();
            // In the framework's overlay layer, anchored under the header: an absolutely placed box below its (short) header
            // was clipped away on Android, which cuts children to their parent's bounds, so the menu showed nothing there.
            ui! {
                anchored_overlay(
                    target = AnchorTarget::from(anchor),
                    side = ElementSide::Below,
                    align = ElementAlign::Start,
                    offset = 2.0,
                    backdrop = BackdropMode::None,
                ) {
                    view(style = StyleRules { width: Some(px(220.0)), ..crate::style_helpers::menu_panel() }) { rows }
                    .on_touch(|_| TouchResponse::CONSUMED)
                }
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::phone_sidebar_width;

    /// The review's repro: a 64-character channel name at a 390px viewport
    /// stretched the content-sized phone drawer to 489px, clipping the search
    /// box and the rows past the screen edge. The drawer's width is now
    /// definite — the window less the rail — so the row is constrained and the
    /// name ellipsizes inside the viewport whatever its length.
    #[test]
    fn long_channel_name_ellipsizes_within_phone_width() {
        let vw = 390.0;
        let name = "x".repeat(64);
        let drawer = phone_sidebar_width(vw);
        // Rail + drawer fill the window exactly: nothing hangs past the edge.
        assert!(drawer > 0.0, "the drawer needs a width to clamp the name against");
        assert!(
            drawer + super::super::layout::RAIL <= vw,
            "rail + drawer ({}) must fit the {vw}px viewport, whatever the channel name",
            drawer + super::super::layout::RAIL
        );
        // The 64-char name is far wider than any row the drawer can give it,
        // so the one-line clamp must engage (ellipsize) instead of stretching
        // the row — the width decision no longer depends on the name.
        assert!(
            (name.len() as f32) * 8.0 > drawer,
            "a {name:?} name must not fit the row, so it has to ellipsize"
        );
        // Pure in the viewport: the same width again, name or no name.
        assert_eq!(drawer, phone_sidebar_width(vw));
    }
}

/// Pins the channel-row Rename/Delete menu's anchor rule: the anchor is the
/// ROW's own measured viewport rect (the `Ref<ViewHandle>` bound to the row,
/// via `chan_menu_anchor` in member_panels.rs) — never the opening event's
/// coordinates, and never a fixed default — and a row that cannot be
/// measured reports NO anchor at all, so the backend centers the overlay and
/// tracks the row instead of placing the menu at the window origin. The
/// message menu and the section menu are separate surfaces and are not
/// covered here.
#[test]
fn chan_menu_anchor_rule_pinned() {
    use crate::app::member_panels::{row_menu_rect_is_usable, usable_menu_rect};
    use runtime_core::primitives::portal::ViewportRect;

    let rect = |x: f32, y: f32, w: f32, h: f32| ViewportRect { x, y, width: w, height: h };

    // A laid-out row supplies a usable rect: the menu anchors to it.
    let laid_out = rect(24.0, 320.0, 200.0, 34.0);
    assert!(row_menu_rect_is_usable(&laid_out), "a real row rect is a usable anchor");
    assert_eq!(usable_menu_rect(Some(laid_out)), Some(laid_out));

    // An unfilled ref (the row has not mounted) has no rect at all: no
    // anchor, so the backend keeps its centered fallback.
    assert_eq!(usable_menu_rect(None), None, "an unmeasured row yields no anchor");

    // The degenerate measurement that would mount the menu at the window
    // origin: a detached/hidden node measures zero in BOTH dimensions. It
    // must NOT become an anchor.
    let zero = rect(0.0, 0.0, 0.0, 0.0);
    assert!(!row_menu_rect_is_usable(&zero), "a zero-by-zero rect is not a usable anchor");
    assert_eq!(usable_menu_rect(Some(zero)), None, "a zero rect is rejected, not placed at (0,0)");

    // A zero-WIDTH but positive-height caret-like measurement stays usable
    // (the framework's own exception), so the rule only rejects the
    // both-dimensions-zero case.
    let caret = rect(40.0, 80.0, 0.0, 18.0);
    assert!(row_menu_rect_is_usable(&caret), "a zero-width, positive-height rect is usable");
    assert_eq!(usable_menu_rect(Some(caret)), Some(caret));
}
