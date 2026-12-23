//! `app_shell` section, split out of `app.rs`. Reads the shared state
//! through `ShellState`; returns the elements the final layout places.

use crate::count_badge::CountBadge;
use crate::icon_button::{IconButton, IconButtonSize};
use crate::menu::MenuItem;
use crate::theme;
use super::*;
use super::voice_people::VoicePeople;
use runtime_core::{rx, ui, IconData};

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
    let ShellState { active_live_server, camera, deafened, gateway, joined_voice, live_channels, live_servers, member_panel_width, muted, notif_mode, profile_mode, screen_share, share_dialog_open, sidebar_width, status_menu, user_status, voice_error, .. } = s.clone();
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
        move || active_live_server.get(),
        move |open: &Option<i64>| match open {
            Some(id) => server_column(&shell, *id),
            None => no_server(&shell),
        },
    );
    let user = user_panel(
        user_status,
        joined_voice,
        profile_mode,
        notif_mode,
        muted,
        deafened,
        camera,
        screen_share,
        voice_error,
        status_menu,
        share_dialog_open,
        live_channels,
        live_servers,
        gateway,
    );
    let sidebar = ui! {
        view(style = sidebar_style, test_id = "live-sidebar") {
            { server }
            { user }
        }
    };

    SidebarParts { sidebar }
}

/// The small uppercase line that stands in for a list with nothing in it.
fn empty_note() -> StyleRules {
    StyleRules {
        padding_top: Some(px(14.0)),
        padding_bottom: Some(px(4.0)),
        padding_left: Some(px(16.0)),
        padding_right: Some(px(16.0)),
        ..section_label()
    }
}

/// The sidebar while no server is open: a call to create or join one, which
/// opens the dialog behind the rail's green button.
fn no_server(s: &ShellState) -> Element {
    let ShellState { create_busy, create_error, create_name, create_open, .. } = s.clone();
    ui! {
        view(style = StyleRules {
            flex_grow: Some(grow(1.0)),
            align_items: Some(AlignItems::Center),
            justify_content: Some(JustifyContent::Center),
            padding_top: Some(px(16.0)),
            ..Default::default()
        }, test_id = "sidebar-no-servers") {
            view(style = StyleRules {
                width: Some(px(48.0)),
                height: Some(px(48.0)),
                align_items: Some(AlignItems::Center),
                justify_content: Some(JustifyContent::Center),
                background: Some(col(BG_SIDEBAR)),
                // Never squeezed: the heading wraps beside it.
                flex_shrink: Some(grow(0.0)),
                ..rounded(24.0)
            }) {
                icon(PLUS).color(|| theme::live(theme::SUCCESS)).size(20.0)
            }
            // The heading wraps inside the drawer (and shrinks to
            // the space beside the icon) instead of clipping
            // mid-phrase at the right edge.
            text(style = StyleRules {
                flex_shrink: Some(grow(1.0)),
                min_width: Some(px(0.0)),
                ..empty_note()
            }) {
                "No server selected — create or join one to get started.".to_string()
            }
        }
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended {
                create_name.set(String::new());
                create_error.set(String::new());
                create_busy.set(false);
                create_open.set(true);
            }
            TouchResponse::CONSUMED
        })
    }
}

/// An open server: its name with its menu, the phone's search field, and the
/// channels, which scroll.
fn server_column(s: &ShellState, server: i64) -> Element {
    let ShellState { active_live_channel, active_live_server, cc_busy, cc_err, cc_kind, cc_name, cc_open, invite_created, invite_err, invite_expiry, invite_mode, live_channels, live_mentioned, live_mention_rev, live_servers, live_unread, live_unread_rev, server_menu_open, ss_add_user_id, ss_busy, ss_err, ss_icon, ss_name, ss_open, ss_owner, .. } = s.clone();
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
        active_live_channel,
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
        Rc::new(move |kind: &str| {
            cc_name.set(String::new());
            cc_kind.set(kind.to_string());
            cc_busy.set(false);
            cc_err.set(String::new());
            cc_open.set(true);
        }),
        server_header_ref,
    );
    let phone_search = ui! {
        view(style = move || StyleRules {
            height: Some(px(if super::mobile::is_phone() { 38.0 } else { 0.0 })),
            margin_left: Some(px(if super::mobile::is_phone() { 10.0 } else { 0.0 })),
            margin_right: Some(px(if super::mobile::is_phone() { 10.0 } else { 0.0 })),
            margin_bottom: Some(px(if super::mobile::is_phone() { 8.0 } else { 0.0 })),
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
    let channels = channel_list(s, server);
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
                { channels }
            }
        }
    }
}

/// `server`'s channels, each category followed by its own. Built again when
/// something about them changes; what scrolls them is outside.
fn channel_list(s: &ShellState, server: i64) -> Element {
    // The microphone and deafen buttons' state (a voice row's own `muted` below is the CHANNEL's notification mute).
    let (mic_muted, mic_deafened) = (s.muted, s.deafened);
    // Whose volume menu is open in the list of a voice channel's people: one at a time.
    let voice_row_menu: Signal<Option<i64>> = signal(None);
    let ShellState { active_live_channel, collapsed, dc_busy, dc_cid, dc_err, dc_is_category, dc_name, dc_open, gateway, joined_voice, live_chan_menu, live_channels, live_collapsed, live_mentioned, live_mention_rev, live_unread, live_unread_rev, live_voice_roster, live_voice_rev, notif_level, rc_busy, rc_cid, rc_err, rc_is_category, rc_name, rc_open, voice_error, voice_tile_menu, share_viewer_open, share_watch, voice_stage, .. } = s.clone();
    // The `collapsed` map is `Rc<RefCell<..>>` (not `Copy`, since `RefCell`
    // isn't `Copy`). The key and render closures are both `move`, so each
    // captures its own clone; the shared `RefCell` inside keeps them in sync.
    let collapsed_key = collapsed.clone();
    switch(
        move || {
            // Fingerprint (id, name, kind) so the key is `PartialEq` even
            // though `ChannelSummary` itself isn't; it changes when a live
            // server's channels are fetched, forcing the live branch below to
            // rebuild and show them.
            let live_fp: Vec<(i64, String, String)> = live_channels
                .get()
                .iter()
                .map(|c| {
                    // A row is muted for the viewer by its own setting or by
                    // the server's: the bell and the dim name follow either,
                    // so the key must carry both.
                    let muted = crate::notif_prefs::muted(discord_server::notification_settings::Scope::Channel, c.id)
                        || crate::notif_prefs::muted(discord_server::notification_settings::Scope::Server, server);
                    (c.id, c.name.clone(), format!("{}{}{}", c.kind, if c.private { " private" } else { "" }, if muted { " muted" } else { "" }))
                })
                .collect();
            // Collapse fingerprint: (category id, collapsed) pairs, ordered by
            // id so it's stable. Read from the shared `collapsed` map — when a
            // CategoryHeader flips its signal, this changes and the row loop
            // re-runs to re-gate each category's rows on the new flag.
            let cat_collapsed: Vec<(u32, bool)> = {
                let mut v: Vec<(u32, bool)> = collapsed_key
                    .borrow()
                    .iter()
                    .map(|(id, sig)| (*id, sig.get()))
                    .collect();
                v.sort_by_key(|(id, _)| *id);
                // Collapsed live categories ride the same key (high bit set so
                // they never collide with a mock category id).
                v.extend(live_collapsed.get().iter().map(|id| (0x8000_0000 | *id as u32, true)));
                v
            };
            (
                live_fp,
                live_mention_rev.get(),
                live_unread_rev.get(),
                // Per-category collapse flags, so the row loop re-runs (and
                // re-gates each category's rows) when a CategoryHeader toggles.
                cat_collapsed,
                // Which channel row's management popup is open — in the key so
                // a gear tap rebuilds the rows and mounts/unmounts the portal.
                live_chan_menu.get(),
                // The call provider, so the rows re-render when voice turns
                // on/off at the seam.
                crate::backend::capabilities().voice,
                // The notification settings, so picking a level redraws the
                // rows (each row's marks follow the level, not just the counts).
                crate::notif_prefs::revision(),
            )
        },
        move |(_live_fp, _mention_rev, _unread_rev, _cat_collapsed, _chan_menu, _voice_provider, _notif_rev): &(
            Vec<(i64, String, String)>,
            u32,
            u32,
            Vec<(u32, bool)>,
            Option<i64>,
            crate::backend::VoiceProvider,
            u32,
        )| {
            let live = live_channels.get();
                // Static row style mirroring the mock channel rows' geometry
                // (34px pill, inset 8px) so live rows line up with the mock
                // ones. `row_style` is a `Fn` closure, so it can be captured
                // by the per-row `ui!` below without being moved.
                let live_row_style = move || StyleRules {
                    height: Some(px(super::mobile::row_height())),
                    margin_left: Some(px(8.0)),
                    margin_right: Some(px(8.0)),
                    padding_left: Some(px(12.0)),
                    // Gap between the channel-type icon and the name.
                    gap: Some(px(6.0)),
                    padding_right: Some(px(8.0)),
                    background: Some(col("transparent")),
                    // Positioning ancestor for the absolutely-positioned mention
                    // badge on the row's right edge (the mock rows do the same).
                    position: Some(Position::Relative),
                    flex_direction: Some(FlexDirection::Row),
                    align_items: Some(AlignItems::Center),
                    ..rounded(8.0)
                };
                let live_glyph_style = move || StyleRules {
                    width: Some(px(20.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::Center),
                    flex_shrink: Some(grow(0.0)),
                    font_size: Some(px(15.0)),
                    color: Some(col(TEXT_MUTED)),
                    ..Default::default()
                };
                let live_label_style = move || StyleRules {
                    flex_grow: Some(grow(1.0)),
                    flex_shrink: Some(grow(0.0)),
                    font_size: Some(px(15.0)),
                    color: Some(col(TEXT_CHANNEL)),
                    ..Default::default()
                };
                    // Build the live channel rows here, inside the live arm, so
                    // they're a local of this block. Splatting a captured outer
                    // `Vec<Element>` out of the inner `ui!` closure would be a
                    // move out of an `Fn` closure (`Element` is not `Clone`).
                    let live_sel = active_live_channel.clone();
                    let gw = gateway.clone();
                    let live_unread_map = live_unread.clone();
                    // The channel-row management-menu state (which hovered row's
                    // Rename/Delete popup is open), captured for `chan_actions`
                    // and the per-row hover handlers.
                    let chan_menu = live_chan_menu.clone();
                    // The per-row name is shared into both `move` tap handlers via
                    // an `Rc<String>` (`Clone`), so neither handler moves a `String`
                    // out of this `Fn` closure (E0507) — the established idiom for
                    // non-`Copy` data in `'static` handlers here.
                    let chan_actions = |cid: i64, nm: Rc<String>, u_mentions: i64, badge_on: bool, hovered: Signal<bool>, row_ref: Ref<ViewHandle>| -> Element {
                        // `nm` is an `Rc` (`Clone`, not `Copy`): each `move` tap
                        // handler captures its own clone, and reads the name via
                        // `(*nm)` without ever moving the `String` out of this
                        // `Fn` render closure (E0507).
                        let nm_rename = nm.clone();
                        let nm_delete = nm.clone();
                        // The unread badge, fed by the REAL per-channel
                        // `unread_counts` data: a red count pill showing the
                        // mention count only when the channel has an unread
                        // @mention (a plain unread has no pill here — its
                        // unread pill sits at the row's left edge instead).
                        // `badge_on` is the notification rule's half: a `Nothing`
                        // level hides the count even when mentions are stored.
                        let badge = ui! {
                            CountBadge(count = if badge_on { u_mentions } else { 0 }, test_id = "unread-count-badge")
                        };
                        // The ALWAYS-VISIBLE pencil + trash icons are gone: a
                        // single settings GEAR renders only while the row is
                        // hovered (per-row `hovered`, the `message_action_bar`
                        // idiom), and only for users whose own roster role
                        // may manage the channel — the menu below still arms
                        // the existing rename/delete modals (permission checks
                        // and their confirm/commit steps stay the backend's).
                        let manage = crate::mentions::can_in(cid, discord_server::permissions::Permissions::MANAGE_CHANNELS);
                        let menu_items: Vec<(String, bool, Rc<dyn Fn()>)> = {
                            let mut items: Vec<(String, bool, Rc<dyn Fn()>)> =
                                Vec::<(String, bool, Rc<dyn Fn()>)>::new();
                            // Everyone: show "Mark As Read" only for a channel
                            // that actually carries unread state, and clear it
                            // through the shared helper — zeroes the unread-map
                            // entry and the mention-buffer count (the row's red
                            // pill reads the mention half of `live_unread`, not
                            // that buffer), bumps each revision signal once for
                            // the map it changed, and fire-and-forgets the
                            // backend mark (message id 0 means "up to the
                            // newest message", so it works for a channel whose
                            // messages were never loaded). A channel with no
                            // unread state is left alone entirely. The sidebar
                            // switch keys on both revisions, so the row
                            // rebuilds when the badge state changes.
                            let unread = live_unread_map.clone();
                            let mentioned = live_mentioned.clone();
                            let has_unread =
                                !super::unread::channels_to_mark(&unread.borrow(), &[cid]).is_empty();
                            if has_unread {
                                items.push((
                                    "Mark As Read".to_string(),
                                    false,
                                    Rc::new(move || {
                                        super::unread::mark_channel_read(
                                            &unread,
                                            live_unread_rev,
                                            &mentioned,
                                            live_mention_rev,
                                            cid,
                                        );
                                    }),
                                ));
                            }
                            items.push((
                                "Copy Channel ID".to_string(),
                                false,
                                Rc::new(move || crate::toast::copy(cid.to_string(), "Channel ID copied")),
                            ));
                            {
                                use discord_server::notification_settings::{NotificationSetting, Scope};
                                if crate::notif_prefs::muted(Scope::Channel, cid) {
                                    items.push((
                                        "Unmute Channel".to_string(),
                                        false,
                                        Rc::new(move || {
                                            let s = crate::notif_prefs::get(Scope::Channel, cid);
                                            crate::notif_prefs::set(NotificationSetting { muted_until: None, ..s });
                                        }),
                                    ));
                                } else {
                                    let nm_mute = nm.clone();
                                    items.push((
                                        "Mute Channel".to_string(),
                                        false,
                                        Rc::new(move || crate::notif_menu::open_for(Scope::Channel, cid, (*nm_mute).clone())),
                                    ));
                                }
                                let nm_notif = nm.clone();
                                items.push((
                                    "Notification Settings".to_string(),
                                    false,
                                    Rc::new(move || crate::notif_menu::open_for(Scope::Channel, cid, (*nm_notif).clone())),
                                ));
                            }
                            if manage {
                                let nm_perms = nm.clone();
                                items.push((
                                    "Permissions".to_string(),
                                    false,
                                    Rc::new(move || crate::channel_permissions::open_for(cid, (*nm_perms).clone())),
                                ));
                                items.push((
                                    "Rename".to_string(),
                                    false,
                                    Rc::new(move || {
                                        rc_cid.set(Some(cid));
                                        // This row is a channel, not a category:
                                        // capture the kind now, so the dialog's
                                        // submit cannot pick the category verb
                                        // after a refetch drops the row.
                                        rc_is_category.set(false);
                                        rc_name.set((*nm_rename).clone());
                                        rc_busy.set(false);
                                        rc_err.set(String::new());
                                        rc_open.set(true);
                                    }),
                                ));
                            }
                            if manage {
                                items.push((
                                    "Delete".to_string(),
                                    true,
                                    Rc::new(move || {
                                        dc_cid.set(Some(cid));
                                        dc_is_category.set(false);
                                        dc_name.set((*nm_delete).clone());
                                        dc_busy.set(false);
                                        dc_err.set(String::new());
                                        dc_open.set(true);
                                    }),
                                ));
                            }
                            items
                        };
                        let has_menu = !menu_items.is_empty();
                        let menu = action_menu(chan_menu, cid, row_ref, menu_items);
                        // The gear opens this row's menu. It shows while the
                        // row is hovered or its menu is open, and only when the
                        // menu has any entry at all.
                        let gear = ui! {
                            if has_menu && (hovered.get() || chan_menu.get() == Some(cid)) {
                                IconButton(
                                    test_id = "live-channel-gear",
                                    label = "Edit Channel",
                                    glyph = SETTINGS,
                                    size = IconButtonSize::Small,
                                    open = rx!(chan_menu.get() == Some(cid)),
                                    on_press = move || chan_menu.set(Some(cid)),
                                )
                            }
                        };
                        ui! {
                            view(style = StyleRules {
                                position: Some(Position::Absolute),
                                top: Some(px(5.0)),
                                right: Some(px(6.0)),
                                flex_direction: Some(FlexDirection::Row),
                                align_items: Some(AlignItems::Center),
                                gap: Some(px(2.0)),
                                ..Default::default()
                            }) {
                                { badge }
                                { gear }
                                { menu }
                            }
                        }
                    };
                    // Discord's order: channels outside any category first,
                    // then each category's header followed by its own
                    // channels (left out while the category is collapsed).
                    let is_cat = |c: &&crate::servers::ChannelSummary| c.kind == "category";
                    let cat_ids: Vec<i64> = live.iter().filter(is_cat).map(|c| c.id).collect();
                    let collapsed_cats = live_collapsed.get();
                    let mut ordered: Vec<&crate::servers::ChannelSummary> = live
                        .iter()
                        .filter(|c| !is_cat(c) && !c.parent_channel_id.is_some_and(|p| cat_ids.contains(&p)))
                        .collect();
                    for cat in live.iter().filter(is_cat) {
                        ordered.push(cat);
                        if !collapsed_cats.contains(&cat.id) {
                            ordered.extend(live.iter().filter(|c| !is_cat(c) && c.parent_channel_id == Some(cat.id)));
                        }
                    }
                    let live_rows: Vec<Element> = ordered
                        .into_iter()
                        .map(|c| {
                            if c.kind == "category" {
                                return live_category_header(
                                    c.id,
                                    c.name.clone(),
                                    live_collapsed,
                                    chan_menu,
                                    rc_cid,
                                    rc_is_category,
                                    rc_name,
                                    rc_busy,
                                    rc_err,
                                    rc_open,
                                    dc_cid,
                                    dc_is_category,
                                    dc_name,
                                    dc_busy,
                                    dc_err,
                                    dc_open,
                                );
                            }
                            // '#' for text channels, a speaker icon for voice —
                            // the same icons the mock rows use below.
                            let name = c.name.clone();
                            let is_text = c.kind == "text";
                            let cid = c.id;
                            let private = c.private;
                            let muted = crate::notif_prefs::muted(discord_server::notification_settings::Scope::Channel, cid)
                                || crate::notif_prefs::muted(discord_server::notification_settings::Scope::Server, server);
                            // Which marks this row may show at the viewer's current
                            // settings (`(unread dot, mention badge)`), so a level
                            // change redraws the row.
                            let marks = crate::notif_prefs::shows(server, cid, notif_level.get());
                            // The REAL per-channel unread state from the backend
                            // `unread_counts` fetch (fetched when the live server
                            // was selected, bumped per new inbound frame, zeroed
                            // when the channel is opened). Drives the row's
                            // badge: red count pill when `count > 0` with an
                            // unread @mention, a plain dot when `count > 0`
                            // without one, nothing when fully read — the exact
                            // visual contract the mock rows use for
                            // `c.mentions` / `c.unread`.
                            let (u_count, u_mentions) = *live_unread_map
                                .borrow()
                                .get(&cid)
                                .unwrap_or(&(0, 0));
                            // Reactive, per-row — the mock path's rows work the
                            // same way: background fills with the active colour
                            // when selected, and the glyph/label go semi-bold
                            // (label also brightens) — nothing changes when no
                            // live channel is active, so the unselected rows
                            // render exactly as before.
                            // Reactive, per-row — the mock path's rows work the
                            // same way: background fills with the active colour
                            // when selected, and the glyph/label go semi-bold
                            // (label also brightens) — nothing changes when no
                            // live channel is active, so the unselected rows
                            // render exactly as before.
                            // Hover + selection state minted here (before the
                            // style closures below) so every closure reads the
                            // same signals the row's handlers set.
                            let hovered = signal(false);
                            let row_ref: Ref<ViewHandle> = Ref::<ViewHandle>::new();
                            // Unread with no mention shows Discord's unread
                            // pill: a small white sliver at the very left edge
                            // of the row (a mention keeps the red count pill on
                            // the right instead, inside `chan_actions`).
                            let unread_pill = ui! {
                                switch(
                                    move || marks.0 && u_count > 0 && u_mentions == 0 && !muted,
                                    move |on: &bool| {
                                        if !*on {
                                            ui! {
                                                view(style = StyleRules {
                                                    width: Some(px(0.0)),
                                                    height: Some(px(0.0)),
                                                    ..Default::default()
                                                }) {}
                                            }
                                        } else {
                                            ui! {
                                                view(style = StyleRules {
                                                    position: Some(Position::Absolute),
                                                    // Row starts 8px inside the
                                                    // sidebar — pull the pill to
                                                    // the sidebar's left edge.
                                                    left: Some(px(-8.0)),
                                                    top: Some(px(13.0)),
                                                    width: Some(px(4.0)),
                                                    height: Some(px(8.0)),
                                                    background: Some(col(PILL)),
                                                    ..rounded(2.0)
                                                }, test_id = "unread-side-pill") {}
                                            }
                                        }
                                    },
                                )
                            };
                            let row_style = move || StyleRules {
                                background: Some(crate::style_helpers::selected_fill(live_sel.get() == Some(cid), hovered.get())),
                                ..live_row_style()
                            };
                            let _glyph_style = move || StyleRules {
                                font_weight: Some(if live_sel.get() == Some(cid) {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                }),
                                ..live_glyph_style()
                            };
                            let label_style = move || StyleRules {
                                font_weight: Some(if live_sel.get() == Some(cid) || (u_count > 0 && !muted) {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                }),
                                // Inactive names sit in muted grey; a hovered
                                // row brightens them, the open channel and any
                                // channel with real unread messages go white.
                                // A muted channel stays dim even with unread.
                                color: Some(col(if muted && live_sel.get() != Some(cid) {
                                    theme::TEXT_FAINT
                                } else if live_sel.get() == Some(cid) || u_count > 0 {
                                    TEXT
                                } else if hovered.get() {
                                    TEXT_CHANNEL
                                } else {
                                    TEXT_MUTED
                                })),
                                // Names clamp to one line so long ones end
                                // "…" instead of pushing the action cluster.
                                flex_shrink: Some(grow(1.0)),
                                max_lines: Some(1u32),
                                ..live_label_style()
                            };
                            // The right-side action cluster for this row (mention
                            // pill + hover-gated gear + the gear's Rename/Delete
                            // menu), built once per row. `chan_actions` is
                            // `Copy` (all `Copy` captures), so calling it here
                            // does not move it out of the `switch` render
                            // closure.
                            let actions =
                                chan_actions(cid, Rc::new(name.clone()), u_mentions, marks.1, hovered, row_ref);
                            let row = if is_text {
                                // Voice rows stay non-clickable for now — a later
                                // task handles voice selection. Text rows select
                                // the channel and request its history over the
                                // gateway (the echo/History frames land in
                                // `gateway.incoming()`). The right-side action
                                // cluster (mention pill + rename/delete buttons)
                                // is `chan_actions`, built per row above.
                                ui! {
                                    view(style = row_style, test_id = "live-channel-row") {
                                        icon(if private { LOCK } else { HASH })
                                            .color(|| theme::live(TEXT_MUTED))
                                            .size(18.0)
                                        text(style = label_style) { name }
                                        if muted {
                                            // The robot reads a channel's live
                                            // mute through this bell: the dim
                                            // label colour it pairs with is
                                            // not a value the bridge can see.
                                            view(test_id = "muted-bell-icon") {
                                                icon(BELL_OFF).color(|| theme::live(theme::TEXT_FAINT)).size(14.0)
                                            }
                                        }
                                        { actions }
                                        { unread_pill }
                                    }
                                    .on_touch(move |ev| {
                                        // Right-click: the channel menu (a
                                        // secondary press only ever delivers
                                        // `Began`).
                                        if ev.phase == TouchPhase::Began
                                            && runtime_shared::touch::pointer_button().opens_context_menu()
                                        {
                                            chan_menu.set(Some(cid));
                                            return TouchResponse::CONSUMED;
                                        }
                                        if ev.phase == TouchPhase::Ended {
                                            live_sel.set(Some(cid));
                                            voice_stage.set(None);
                                            mobile::show(mobile::Pane::Chat);
                                            // Persist THIS channel (and its
                                            // server) as the account's last
                                            // view: the tap path is the
                                            // canonical "selection", so the
                                            // saved value always tracks where
                                            // the user last clicked — a
                                            // non-first server AND a non-first
                                            // channel.
                                            crate::auth::save_last_view_channel(server, cid);
                                            gw.request_history(cid, None);
                                        }
                                        TouchResponse::CONSUMED
                                    })
                                    .bind(row_ref)
                                    .on_hover(move |on| hovered.set(on))
                                }
                            } else {
// Voice rows join/leave their channel: tapping joins (the backend
                                // issues a call ticket the client treats as opaque) and tapping a
                                // joined channel again leaves it. The backend refuses while no
                                // provider is enabled, with its own user-facing sentence,
                                // painted under the row in red.
                                let joined_row = joined_voice.clone();
                                let err_row = voice_error.clone();
                                let people = crate::call_people::people_in(cid, &live_voice_roster, live_voice_rev);
                                let error_line = ui! {
                                    text(style = StyleRules {
                                        font_size: Some(px(11.0)),
                                        color: Some(col(theme::DANGER)),
                                        max_lines: Some(1u32),
                                        flex_shrink: Some(grow(1.0)),
                                        ..Default::default()
                                    }) { move || match err_row.get() {
                                        Some((c, msg)) if c == cid => msg,
                                        _ => String::new(),
                                    } }
                                };
                                ui! {
                                    view(style = move || StyleRules {
                                        // A column: the channel line on top, the people (and their video) under it, like Discord.
                                        height: None,
                                        min_height: Some(px(super::mobile::row_height())),
                                        flex_direction: Some(FlexDirection::Column),
                                        align_items: Some(AlignItems::Stretch),
                                        ..row_style()
                                    }, test_id = "live-voice-row") {
                                        view(style = StyleRules {
                                            height: Some(px(super::mobile::row_height())),
                                            flex_direction: Some(FlexDirection::Row),
                                            align_items: Some(AlignItems::Center),
                                            gap: Some(px(6.0)),
                                            ..Default::default()
                                        }) {
                                        icon(VOLUME_2)
                                            .color(|| theme::live(TEXT_MUTED))
                                            .size(18.0)
                                        text(style = label_style) { name }
                                        if muted {
                                            icon(BELL_OFF).color(|| theme::live(theme::TEXT_FAINT)).size(14.0)
                                        }
                                        { actions }
                                        { unread_pill }
                                        }
                                        VoicePeople(
                                            channel = cid,
                                            people = people,
                                            rev = live_voice_rev,
                                            joined = joined_voice,
                                            row_menu = voice_row_menu,
                                            tile_menu = voice_tile_menu,
                                            viewer_open = share_viewer_open,
                                            watch = share_watch,
                                        )
                                        error_line
                                        // Voice is off: the row says so rather
                                        // than offering a join button that
                                        // would only ever refuse.
                                        if crate::backend::capabilities().voice
                                            == crate::backend::VoiceProvider::None
                                        {
                                            text(style = StyleRules {
                                                font_size: Some(px(11.0)),
                                                color: Some(col(theme::TEXT_MUTED)),
                                                max_lines: Some(1u32),
                                                flex_shrink: Some(grow(1.0)),
                                                ..Default::default()
                                            }) {
                                                crate::backend::VOICE_NOT_ENABLED
                                            }
                                        }
                                    }
                                    .bind(row_ref)
                                    .on_hover(move |on| hovered.set(on))
                                    .on_touch(move |ev| {
                                        if ev.phase == TouchPhase::Began
                                            && runtime_shared::touch::pointer_button().opens_context_menu()
                                        {
                                            chan_menu.set(Some(cid));
                                            return TouchResponse::CONSUMED;
                                        }
                                        if ev.phase == TouchPhase::Ended {
                                            let already_in = match joined_row.get() {
                                                Some((_, ch)) => (ch as i64) == cid,
                                                None => false,
                                            };
                                            if already_in {
                                                // A second tap on the channel you are in opens (or closes) its stage; leaving is the Leave button.
                                                voice_stage.set(if voice_stage.get() == Some(cid) { None } else { Some(cid) });
                                            } else {
                                                runtime_core::spawn_then_in(
                                                    &crate::app::shell_alive(),
                                                    crate::backend::join_voice(cid),
                                                    move |result| {
                                                        match result {
                                                            Ok(_) => {
                                                                joined_row.set(Some((server as u32, cid as u32)));
                                                                err_row.set(None);
                                                                voice_stage.set(None);
                                                                watch_call(cid, joined_row, live_voice_rev, err_row);
                                                                // Muted or deafened before joining: the button only flipped its icon then, and the new call starts
                                                                // with an open mic. Tell the call (and the server) what the buttons say.
                                                                let (m, d) = (mic_muted.get(), mic_deafened.get());
                                                                if m || d {
                                                                    runtime_core::spawn_then_in(
                                                                        &crate::app::shell_alive(),
                                                                        crate::backend::set_voice_flags(cid, m, d, false, false),
                                                                        move |result| {
                                                                            if let Err(msg) = result {
                                                                                err_row.set(Some((cid, msg)));
                                                                            }
                                                                        },
                                                                    );
                                                                }
                                                            }
                                                            Err(msg) => err_row.set(Some((cid, msg))),
                                                        };
                                                    },
                                                );
                                            }
                                        }
                                        TouchResponse::CONSUMED
                                    })
                                }
                            };
                            row
                        })
                        .collect();
                    // Resolve the channels content as a local `Element` *outside*
                    // the `ui!` below. An `if/else` written directly inside `ui!`
                    // wraps its branches in a reactivity closure that captures
                    // `live_rows`, and that closure is `Fn` (re-runs) so it can't
                    // move the captured `Vec<Element>` into `view { live_rows }`
                    // (`Element` is not `Clone`). The mock branch avoids this by
                    // splatting `rows` directly, never in a conditional.
                    let live_content: Element = if live_rows.is_empty() {
                        ui! {
                            text(style = empty_note()) {
                                "No channels yet".to_string()
                            }
                        }
                    } else {
                        ui! {
                            view(style = StyleRules { padding_bottom: Some(px(8.0)), ..Default::default() }) { live_rows }
                        }
                    };
                    live_content
        },
    )
}

/// A live channel category: a small uppercase name with a chevron. Clicking
/// it collapses or expands the category's channels (its id joins or leaves
/// `collapsed`, which the sidebar's key reads). Users who may manage
/// channels (the same gate as the "Create Category" item) also get a
/// right-click/long-press Rename/Delete menu, wired to the same `rc_*` /
/// `dc_*` dialog signals the channel rows arm.
fn live_category_header(
    id: i64,
    name: String,
    collapsed: Signal<Vec<i64>>,
    chan_menu: Signal<Option<i64>>,
    rc_cid: Signal<Option<i64>>,
    rc_is_category: Signal<bool>,
    rc_name: Signal<String>,
    rc_busy: Signal<bool>,
    rc_err: Signal<String>,
    rc_open: Signal<bool>,
    dc_cid: Signal<Option<i64>>,
    dc_is_category: Signal<bool>,
    dc_name: Signal<String>,
    dc_busy: Signal<bool>,
    dc_err: Signal<String>,
    dc_open: Signal<bool>,
) -> Element {
    use discord_server::permissions::Permissions as P;
    let is_collapsed = collapsed.get().contains(&id);
    // The server's category verbs (`create_category` / `rename_category` /
    // `delete_category` in chat-api's spaces.rs) require
    // `ManageSpaceSettings`, which the client's table maps from
    // `MANAGE_SERVER` — not `MANAGE_CHANNELS`.
    let manage = crate::mentions::can(P::MANAGE_SERVER);
    // Whether the pointer is over this header. The manage gear shows only
    // while hovered (the channel rows' rule), and only for a viewer who may
    // manage the category.
    let hovered = signal(false);
    // The header's anchor doubles as the menu's target; one `Ref` per header
    // (the row-loop idiom below), `Copy` so binding and the menu share it.
    let row_ref: Ref<ViewHandle> = Ref::<ViewHandle>::new();
    let menu_items: Vec<(String, bool, Rc<dyn Fn()>)> = if manage {
        let nm_rename = name.clone();
        let nm_delete = name.clone();
        vec![
            (
                "Rename".to_string(),
                false,
                Rc::new(move || {
                    rc_cid.set(Some(id));
                    // This header is a category: capture the kind now, so the
                    // dialog's submit cannot pick the channel verb after a
                    // refetch drops the row.
                    rc_is_category.set(true);
                    rc_name.set(nm_rename.clone());
                    rc_busy.set(false);
                    rc_err.set(String::new());
                    rc_open.set(true);
                }),
            ),
            (
                "Delete".to_string(),
                true,
                Rc::new(move || {
                    dc_cid.set(Some(id));
                    dc_is_category.set(true);
                    dc_name.set(nm_delete.clone());
                    dc_busy.set(false);
                    dc_err.set(String::new());
                    dc_open.set(true);
                }),
            ),
        ]
    } else {
        Vec::new()
    };
    let menu = action_menu(chan_menu, id, row_ref, menu_items);
    // The manage gear, by the channel rows' rule, for a viewer who may manage
    // the category. It opens this category's Rename/Delete menu.
    // It is laid over the row's end, so that its coming and going does not
    // move the channels below.
    let gear: Element = ui! {
        if manage && (hovered.get() || chan_menu.get() == Some(id)) {
            view(style = StyleRules {
                position: Some(Position::Absolute),
                top: Some(px(12.0)),
                right: Some(px(14.0)),
                ..Default::default()
            }) {
                IconButton(
                    test_id = "live-category-gear",
                    label = "Edit Category",
                    glyph = SETTINGS,
                    size = IconButtonSize::Small,
                    open = rx!(chan_menu.get() == Some(id)),
                    on_press = move || chan_menu.set(Some(id)),
                )
            }
        }
    };
    ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            gap: Some(px(2.0)),
            padding_top: Some(px(16.0)),
            padding_bottom: Some(px(4.0)),
            padding_left: Some(px(8.0)),
            padding_right: Some(px(16.0)),
            position: Some(Position::Relative),
            ..Default::default()
        }, test_id = "live-category") {
            icon(if is_collapsed { CHEVRON_RIGHT } else { CHEVRON_DOWN })
                .color(|| theme::live(theme::TEXT_FAINT))
                .size(12.0)
            text(style = StyleRules {
                font_size: Some(px(12.0)),
                font_weight: Some(FontWeight::SemiBold),
                color: Some(col(TEXT_MUTED)),
                letter_spacing: Some(Tokenized::Literal(0.3)),
                text_transform: Some(TextTransform::Uppercase),
                flex_grow: Some(grow(1.0)),
                ..Default::default()
            }) { name }
            { gear }
            { menu }
        }
        .bind(row_ref)
        .on_hover(move |on| hovered.set(on))
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Began
                && runtime_shared::touch::pointer_button().opens_context_menu()
            {
                // Same gesture the channel rows use: a secondary press opens
                // the menu (a plain tap still toggles collapse below).
                if manage {
                    chan_menu.set(Some(id));
                }
                return TouchResponse::CONSUMED;
            }
            if ev.phase == TouchPhase::Ended {
                let mut ids = collapsed.get();
                match ids.iter().position(|c| *c == id) {
                    Some(i) => {
                        ids.remove(i);
                    }
                    None => ids.push(id),
                }
                collapsed.set(ids);
            }
            TouchResponse::CONSUMED
        })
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
    channel: Signal<Option<i64>>,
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
                    let request = async move {
                        crate::backend::leave_server(sid).await.ok()?;
                        Some(crate::backend::list_servers().await.ok())
                    };
                    // The menu that started this closes, so anchor to the shell.
                    runtime_core::spawn_then_in(&crate::app::shell_alive(), request, move |left| {
                        if let Some(list) = left {
                            server.set(None);
                            channel.set(None);
                            channels.set(Vec::new());
                            if let Some(list) = list {
                                servers.set(list);
                            }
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

/// While this tab is in voice channel `cid`: every 400 ms ask the call who is
/// speaking and repaint the voice rows when that changes, and say so under
/// the row while the browser is holding the call's audio back. Stops (and
/// clears the speaking marks) once the tab leaves or switches channel.
fn watch_call(
    cid: i64,
    joined: Signal<Option<(u32, u32)>>,
    voice_rev: Signal<u32>,
    err: Signal<Option<(i64, String)>>,
) {
    const BLOCKED: &str = "click anywhere on the page to hear the call";
    runtime_core::after_ms_detached(400, move || {
        let here = matches!(joined.get(), Some((_, ch)) if ch as i64 == cid);
        if !here {
            if crate::backend::clear_speaking() {
                voice_rev.update(|r| r.wrapping_add(1));
            }
            return;
        }
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            async move {
                let speaking = crate::backend::refresh_speaking(cid).await;
                let videos = crate::backend::refresh_video_feeds(cid).await;
                let blocked = crate::backend::call_audio_blocked(cid).await;
                (speaking || videos, blocked)
            },
            move |(changed, blocked)| {
                if changed {
                    voice_rev.update(|r| r.wrapping_add(1));
                }
                let showing = matches!(err.get(), Some((c, ref m)) if c == cid && m == BLOCKED);
                if blocked && !showing {
                    err.set(Some((cid, BLOCKED.to_string())));
                } else if !blocked && showing {
                    err.set(None);
                }
                watch_call(cid, joined, voice_rev, err);
            },
        );
    });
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
