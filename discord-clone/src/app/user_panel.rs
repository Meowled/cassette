//! The bottom-left user panel and the voice channel section.
//! Split out of `app.rs`; `use super::*` keeps app.rs's imports and shared
//! colors/helpers in scope.

use crate::icon_button::{IconButton, IconButtonSize};
use crate::styles::{MenuRow, MenuRowSelected, UserTag, UserTagOpen, UserTagSlot};
use crate::theme;
use crate::tooltip::Tooltip;
use super::*;
use runtime_core::{pressable, rx, IntoElement};

/// The space around the panel and between its two rows.
const PANEL_PAD: f32 = 6.0;

/// The bottom-left user profile section, as Discord has it: a single row —
/// avatar (with status dot) and name/status on the left, and the mic-mute,
/// deafen, and settings-gear icon buttons on the right. Identity comes from
/// the signed-in account (`crate::auth::current_username`); the live presence
/// status comes from the
/// `user_status` signal, so the strip can show Idle / DND without touching
/// the data.
///
/// Clicking the avatar or the name opens the status menu (`status_menu`):
/// Online, Idle, Do Not Disturb, Invisible, and Edit Profile, which flips
/// `profile_mode` to show User Settings at its Profile section. Log Out and
/// the keyboard shortcuts are not repeated here: both are rows in the User
/// Settings sidebar the gear opens.
///
/// While the user is in a voice channel, a strip above the row says so (a
/// green "Voice Connected", Discord's actual text) and holds the button that
/// disconnects.
/// The whole strip is wrapped in a `switch` keyed on `(status, joined_voice?)`
/// so any of those changes re-renders the strip (the key is value-deduped,
/// like every other `switch` here).
pub(super) fn user_panel(
    user_status: Signal<Status>,
    joined_voice: Signal<Option<(u32, u32)>>,
    profile_mode: Signal<bool>,
    notif_mode: Signal<bool>,
    muted: Signal<bool>,
    deafened: Signal<bool>,
    camera: Signal<bool>,
    screen_share: Signal<bool>,
    voice_error: Signal<Option<(i64, String)>>,
    status_menu: Signal<bool>,
    share_dialog: Signal<bool>,
    live_channels: Signal<Vec<crate::servers::ChannelSummary>>,
    live_servers: Signal<Vec<crate::servers::ServerSummary>>,
    gateway: crate::backend::Gateway,
) -> Element {
    switch(
        move || (user_status.get(), joined_voice.get()),
        move |(status, joined): &(Status, Option<(u32, u32)>)| {
            // The signed-in account: sign-in stores its username, which
            // outlives this screen.
            let username = crate::auth::current_username();
            let panel_style = StyleRules {
                // The status menu floats above the panel.
                position: Some(Position::Relative),
                padding_top: Some(px(PANEL_PAD)),
                padding_bottom: Some(px(PANEL_PAD)),
                padding_left: Some(px(PANEL_PAD)),
                padding_right: Some(px(PANEL_PAD)),
                gap: Some(px(PANEL_PAD)),
                flex_direction: Some(FlexDirection::Column),
                background: Some(col(USER_BAR)),
                ..Default::default()
            };
            let row_style = StyleRules {
                // One row (avatar, name and status, then the buttons); when the sidebar is too narrow for all of it (a dragged-in
                // desktop sidebar, a tablet or a phone) the buttons wrap onto a second line instead of squeezing the name.
                flex_direction: Some(FlexDirection::Row),
                flex_wrap: Some(FlexWrap::Wrap),
                align_items: Some(AlignItems::Center),
                ..Default::default()
            };
            // The shared 10px presence dot, ring cut out in the panel's own
            // fill — the one convention used on every avatar surface.
            let dot = crate::avatar_chip::presence_dot(status.color(), USER_BAR);
            let text_stack = StyleRules {
                flex_direction: Some(FlexDirection::Column),
                flex_grow: Some(grow(1.0)),
                min_width: Some(px(0.0)),
                overflow: Some(Overflow::Hidden),
                ..Default::default()
            };
            // `max_lines` clamps the label to one line and lets it shrink below
            // its natural width; its tooltip has the whole name.
            let name_style = StyleRules {
                font_size: Some(px(14.0)),
                font_weight: Some(FontWeight::SemiBold),
                color: Some(col(TEXT)),
                max_lines: Some(1u32),
                ..Default::default()
            };
            // The name/status pair always shows the presence status; a call gets its own strip above this row.
            let second_line = {
                    let status_style = StyleRules {
                        font_size: Some(px(12.0)),
                        color: Some(col(TEXT_MUTED)),
                        ..Default::default()
                    };
                    let status = status.name().to_string();
                    ui! {
                        text(style = status_style) { status }
                    }
                };

            // Hang up for real (the same call the sidebar row and the stage make): clearing the marker alone
            // left the call running, mic and all, while the app said you had left. `None` clears the join; the
            // sidebar `switch` key includes `joined_voice`, so the voice rows rebuild too.
            let disconnect = move || match joined_voice.get() {
                Some((_, ch)) => {
                    let cid = ch as i64;
                    runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::leave_voice(cid), move |_| {
                        if matches!(joined_voice.get(), Some((_, c)) if c as i64 == cid) {
                            joined_voice.set(None);
                        }
                    });
                }
                None => joined_voice.set(None),
            };

            // The avatar and the name are one button; it opens the status menu.
            let tag_name = username.clone();
            let shown_name = move || {
                crate::mentions::people_revision();
                crate::auth::shown_name(&tag_name)
            };
            let full_name = {
                let shown_name = shown_name.clone();
                rx!(if status_menu.get() { String::new() } else { shown_name() })
            };
            let tag = pressable(
                vec![
                    ui! {
                        view(style = StyleRules {
                            width: Some(px(32.0)),
                            height: Some(px(32.0)),
                            position: Some(Position::Relative),
                            flex_shrink: Some(grow(0.0)),
                            ..rounded(16.0)
                        }) {
                            { crate::avatar_chip::avatar_chip(&username, theme::ACCENT, 32.0) }
                            { dot }
                        }
                    },
                    ui! {
                        view(style = text_stack) {
                            text(style = name_style) { move || shown_name() }
                            second_line
                        }
                    },
                ],
                move || status_menu.set(!status_menu.get()),
            )
            .with_style(UserTag().open(rx!(if status_menu.get() { UserTagOpen::On } else { UserTagOpen::Off })))
            .test_id("user-panel-avatar")
            .a11y_label("Set status")
            .into_element();
            // Mic / deafen / Video and Share Screen / settings (Discord's
            // user-panel voice actions). The signals are created in `app_shell`
            // and owned here; they post through the seam when connected. A phone's
            // sidebar is the whole window, so the buttons grow to a tap size there.
            let button_size = memo(move || if crate::app::mobile::is_phone() { IconButtonSize::Touch } else { IconButtonSize::Medium });
            // The mute/deafen flags live on the server: a browser's own
            // toggle is invisible to peers, so the tap posts the pair through
            // the seam (which also drives the client's call) and the
            // icons follow the answer. While not in a voice channel there is
            // nothing to post, so the tap just flips the icon locally.
            let muted_state = muted.clone();
            let joined_for_flags = joined_voice.clone();
            let err_for_flags = voice_error.clone();
            let cam_for_mic = camera.clone();
            let share_for_mic = screen_share.clone();
            let toggle_mic = move || {
                let m2 = !muted_state.get();
                match joined_for_flags.get() {
                    Some((_, ch)) => {
                        runtime_core::spawn_then_in(
                            &crate::app::shell_alive(),
                            crate::backend::set_voice_flags(
                                ch as i64,
                                m2,
                                deafened.get(),
                                cam_for_mic.get(),
                                share_for_mic.get(),
                            ),
                            move |result| {
                                match result {
                                    Ok(_) => {
                                        muted_state.set(m2);
                                        err_for_flags.set(None);
                                    }
                                    Err(msg) => err_for_flags.set(Some((ch as i64, msg))),
                                }
                            },
                        );
                    }
                    None => muted_state.set(m2),
                }
            };
            let mic_btn = ui! {
                IconButton(
                    test_id = "user-mic",
                    label = "Mute",
                    glyph = MIC,
                    active = muted,
                    active_label = Some("Unmute"),
                    active_glyph = Some(MIC_OFF),
                    active_tint = theme::DANGER,
                    size = button_size,
                    on_press = toggle_mic,
                )
            };
            let deafened_state = deafened.clone();
            let cam_for_deafen = camera.clone();
            let share_for_deafen = screen_share.clone();
            let toggle_deafen = move || {
                let d2 = !deafened_state.get();
                match joined_for_flags.get() {
                    Some((_, ch)) => {
                        runtime_core::spawn_then_in(
                            &crate::app::shell_alive(),
                            crate::backend::set_voice_flags(
                                ch as i64,
                                muted.get(),
                                d2,
                                cam_for_deafen.get(),
                                share_for_deafen.get(),
                            ),
                            move |result| {
                                match result {
                                    Ok(_) => {
                                        deafened_state.set(d2);
                                        err_for_flags.set(None);
                                    }
                                    Err(msg) => err_for_flags.set(Some((ch as i64, msg))),
                                }
                            },
                        );
                    }
                    None => deafened_state.set(d2),
                }
            };
            // Lucide has no headphones-off, so deafened only colours the icon.
            let deafen_btn = ui! {
                IconButton(
                    test_id = "user-deafen",
                    label = "Deafen",
                    glyph = HEADPHONES,
                    active = deafened,
                    active_label = Some("Undeafen"),
                    active_tint = theme::DANGER,
                    size = button_size,
                    on_press = toggle_deafen,
                )
            };
            // The Video and Share Screen buttons (Discord's camera and
            // screen-share toggles in the voice bar). Publishing video is
            // server-gated like audio — the seam's refusal paints in the
            // same error line. The icons light in ACCENT while on and show
            // their off glyph while off.
            let camera_state = camera.clone();
            // Camera and screen share are one button (Discord's video button): it opens a small menu with both, so the bar
            // carries one icon less. Each row keeps the test id the separate button had.
            let video_menu: Signal<bool> = signal(false);
            let video_ref: Ref<ViewHandle> = Ref::new();
            let menu_text = StyleRules { font_size: Some(px(14.0)), color: Some(col(TEXT)), ..Default::default() };
            let cam_label = camera_state.clone();
            let text_for_cam = menu_text.clone();
            let cam_btn = move || ui! {
                view(style = MenuRow(), test_id = "user-camera") {
                    if camera_state.get() {
                        icon(VIDEO).color(|| theme::live(theme::ACCENT)).size(18.0)
                    } else {
                        icon(VIDEO_OFF).color(|| theme::live(TEXT_MUTED)).size(18.0)
                    }
                    text(style = text_for_cam.clone()) { move || if cam_label.get() { "Turn Off Camera".to_string() } else { "Turn On Camera".to_string() } }
                }
                .on_touch(move |ev| {
                    if ev.phase == TouchPhase::Ended {
                        video_menu.set(false);
                        let c2 = !camera_state.get();
                        match joined_for_flags.get() {
                            Some((_, ch)) => {
                                runtime_core::spawn_then_in(
                                    &crate::app::shell_alive(),
                                    crate::backend::set_voice_flags(
                                        ch as i64,
                                        muted.get(),
                                        deafened.get(),
                                        c2,
                                        share_for_deafen.get(),
                                    ),
                                    move |result| {
                                        match result {
                                            Ok(_) => {
                                                camera_state.set(c2);
                                                err_for_flags.set(None);
                                            }
                                            Err(msg) => err_for_flags.set(Some((ch as i64, msg))),
                                        }
                                    },
                                );
                            }
                            None => camera_state.set(c2),
                        }
                    }
                    TouchResponse::CONSUMED
                })
            };
            let share_state = screen_share.clone();
            let cam_for_share = camera.clone();
            let share_label = share_state.clone();
            let share_btn = move || ui! {
                view(style = MenuRow(), test_id = "user-share") {
                    icon(SCREEN_SHARE).color(move || theme::live(if share_label.get() { theme::ACCENT } else { TEXT_MUTED })).size(18.0)
                    text(style = menu_text.clone()) { move || if share_label.get() { "Stop Sharing".to_string() } else { "Share Screen".to_string() } }
                }
                .on_touch(move |ev| {
                    if ev.phase == TouchPhase::Ended {
                        video_menu.set(false);
                        let s2 = !share_state.get();
                        // Starting a share in a call asks what resolution and frame rate first.
                        if s2 && joined_for_flags.get().is_some() {
                            share_dialog.set(true);
                            return TouchResponse::CONSUMED;
                        }
                        match joined_for_flags.get() {
                            Some((_, ch)) => {
                                runtime_core::spawn_then_in(
                                    &crate::app::shell_alive(),
                                    crate::backend::set_voice_flags(
                                        ch as i64,
                                        muted.get(),
                                        deafened.get(),
                                        cam_for_share.get(),
                                        s2,
                                    ),
                                    move |result| {
                                        match result {
                                            Ok(_) => {
                                                share_state.set(s2);
                                                err_for_flags.set(None);
                                                if s2 {
                                                    watch_screen_share(ch as i64, share_state, muted, deafened, cam_for_share);
                                                }
                                            }
                                            Err(msg) => err_for_flags.set(Some((ch as i64, msg))),
                                        }
                                    },
                                );
                            }
                            None => share_state.set(s2),
                        }
                    }
                    TouchResponse::CONSUMED
                })
            };
            // Settings gear: opens the full-screen User Settings overlay
            // (the same build-once/toggle idiom as before). Log Out and the
            // Keybinds section live in that screen's sidebar, so the panel
            // itself carries only the three voice affordances.
            let settings_btn = ui! {
                IconButton(
                    test_id = "user-settings",
                    label = "User Settings",
                    glyph = SETTINGS,
                    size = button_size,
                    on_press = move || {
                        // A phone shows one settings screen at a time: the
                        // gear re-opens it on its section list, so the Log
                        // Out row is reachable even after a test (or a user)
                        // left a section open.
                        crate::app::mobile::show_settings_nav(true);
                        notif_mode.set(true);
                    },
                )
            };
            let menu = status_menu_view(status_menu, user_status, profile_mode, gateway.clone());
            // The voice strip (Discord's "Voice Connected" panel): while in a call, a strip above the profile row with a green
            // "Voice Connected", the channel and server under it, and the disconnect button.
            let voice_strip = joined.map(|(server, channel)| {
                let channel_name = live_channels.get().into_iter().find(|c| c.id == channel as i64).map(|c| c.name).unwrap_or_else(|| "Voice".to_string());
                let server_name = live_servers.get().into_iter().find(|s| s.id == server as i64).map(|s| s.name).unwrap_or_default();
                let place = if server_name.is_empty() { channel_name } else { format!("{channel_name} / {server_name}") };
                ui! {
                    view(style = StyleRules {
                        flex_direction: Some(FlexDirection::Row),
                        align_items: Some(AlignItems::Center),
                        gap: Some(px(8.0)),
                        padding_left: Some(px(PANEL_PAD)),
                        padding_bottom: Some(px(PANEL_PAD)),
                        border_bottom_width: Some(border_width(1.0)),
                        border_bottom_color: Some(col(BORDER)),
                        ..Default::default()
                    }, test_id = "voice-strip") {
                        icon(icons_lucide::SIGNAL).color(|| theme::live(theme::SUCCESS)).size(18.0)
                        view(style = StyleRules { flex_direction: Some(FlexDirection::Column), flex_grow: Some(grow(1.0)), min_width: Some(px(0.0)), overflow: Some(Overflow::Hidden), ..Default::default() }) {
                            text(style = StyleRules { font_size: Some(px(13.0)), font_weight: Some(FontWeight::SemiBold), color: Some(col(theme::SUCCESS)), ..Default::default() }) {
                                "Voice Connected".to_string()
                            }
                            text(style = StyleRules { font_size: Some(px(12.0)), color: Some(col(TEXT_MUTED)), max_lines: Some(1u32), ..Default::default() }) { place }
                        }
                        IconButton(
                            test_id = "voice-disconnect",
                            label = "Disconnect",
                            glyph = icons_lucide::PHONE_OFF,
                            size = button_size,
                            on_press = disconnect,
                        )
                    }
                }
            });
            // The video button (camera and screen share) and its menu, which opens above it.
            let video_btn = ui! {
                view() {
                    IconButton(
                        test_id = "user-video",
                        label = "Video and Screen Share",
                        glyph = SCREEN_SHARE,
                        active = rx!(camera.get() || screen_share.get()),
                        active_tint = theme::ACCENT,
                        open = video_menu,
                        size = button_size,
                        on_press = move || video_menu.set(!video_menu.get()),
                    )
                }
                .bind(video_ref)
            };
            let video_popover = ui! {
                if video_menu.get() {
                    anchored_overlay(
                        target = AnchorTarget::from(video_ref),
                        side = ElementSide::Above,
                        align = ElementAlign::Center,
                        offset = 8.0,
                        backdrop = BackdropMode::Dismiss,
                        on_dismiss = move || video_menu.set(false),
                    ) {
                        view(style = StyleRules {
                            flex_direction: Some(FlexDirection::Column),
                            padding_top: Some(px(6.0)),
                            padding_bottom: Some(px(6.0)),
                            padding_left: Some(px(6.0)),
                            padding_right: Some(px(6.0)),
                            ..crate::style_helpers::popover_panel()
                        }, test_id = "video-menu") {
                            { share_btn() }
                            { cam_btn() }
                        }
                    }
                }
            };
            ui! {
                view(style = panel_style) {
                    menu
                    if let Some(strip) = voice_strip {
                        strip
                    }
                    view(style = row_style) {
                        view(style = UserTagSlot()) {
                            Tooltip(label = full_name) { tag }
                        }
                        // The buttons stay together: they sit at the right of the row, or wrap as a group onto a second line.
                        view(style = StyleRules {
                            flex_direction: Some(FlexDirection::Row),
                            align_items: Some(AlignItems::Center),
                            justify_content: Some(JustifyContent::FlexEnd),
                            flex_shrink: Some(grow(0.0)),
                            ..Default::default()
                        }) {
                            mic_btn
                            deafen_btn
                            video_btn
                            settings_btn
                            video_popover
                        }
                    }
                }
            }
        },
    )
}

/// Show `st` as the user's status; Do Not Disturb also silences
/// notifications.
pub(super) fn set_status(user_status: Signal<Status>, st: Status) {
    crate::notify::set_do_not_disturb(st == Status::Dnd);
    user_status.set(st);
}

/// The status menu the avatar opens (Discord's status popout): the four
/// statuses, each with its dot, then Edit Profile. It floats above the user
/// panel at the popup level, so the click-outside layer closes it.
fn status_menu_view(
    open: Signal<bool>,
    user_status: Signal<Status>,
    profile_mode: Signal<bool>,
    gateway: crate::backend::Gateway,
) -> Element {
    ui! {
        if open.get() {{
            let current = user_status.peek();
            let row = |st: Status| {
                let gateway = gateway.clone();
                let test_id: &'static str = match st {
                    Status::Online => "status-row-online",
                    Status::Idle => "status-row-idle",
                    Status::Dnd => "status-row-dnd",
                    Status::Invisible => "status-row-invisible",
                };
                status_menu_row(st.name(), Some(st.color()), st.hint(), st == current, test_id, move || {
                    open.set(false);
                    set_status(user_status, st);
                    gateway.set_status(st.wire().to_string());
                })
            };
            ui! {
                view(style = StyleRules {
                    position: Some(Position::Absolute),
                    left: Some(px(8.0)),
                    right: Some(px(8.0)),
                    bottom: Some(px(56.0)),
                    z_index: Some(super::popups::POPUP_Z),
                    gap: Some(px(2.0)),
                    padding_top: Some(px(6.0)),
                    padding_bottom: Some(px(6.0)),
                    padding_left: Some(px(6.0)),
                    padding_right: Some(px(6.0)),
                    ..crate::style_helpers::popover_panel()
                }, test_id = "status-menu") {
                    { row(Status::Online) }
                    { row(Status::Idle) }
                    { row(Status::Dnd) }
                    { row(Status::Invisible) }
                    view(style = StyleRules {
                        height: Some(px(1.0)),
                        margin_top: Some(px(4.0)),
                        margin_bottom: Some(px(4.0)),
                        background: Some(col(theme::DIVIDER)),
                        ..Default::default()
                    }) {}
                    {
                        status_menu_row("Edit Profile", None, None, false, "status-row-edit-profile", move || {
                            open.set(false);
                            profile_mode.set(true);
                        })
                    }
                }
            }
        }}
    }
}

/// One row of the status menu: an optional status dot, the label, and an
/// optional hint line beneath it. `selected` marks the current status;
/// `test_id` names the row for the robot suite.
fn status_menu_row(
    label: &'static str,
    dot: Option<&'static str>,
    hint: Option<&'static str>,
    selected: bool,
    test_id: &'static str,
    on_pick: impl Fn() + 'static,
) -> Element {
    let dot_el = dot.map(|c| {
        ui! {
            view(style = StyleRules {
                width: Some(px(10.0)),
                height: Some(px(10.0)),
                flex_shrink: Some(grow(0.0)),
                background: Some(col(c)),
                ..rounded(5.0)
            }) {}
        }
    });
    let hint_el = hint.map(|h| {
        ui! {
            text(style = StyleRules {
                font_size: Some(px(12.0)),
                color: Some(col(TEXT_MUTED)),
                ..Default::default()
            }) { h.to_string() }
        }
    });
    ui! {
        view(style = MenuRow().selected(if selected { MenuRowSelected::On } else { MenuRowSelected::Off }), test_id = test_id) {
            if let Some(d) = dot_el {
                d
            }
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Column),
                ..Default::default()
            }) {
                text(style = StyleRules {
                    font_size: Some(px(14.0)),
                    font_weight: Some(FontWeight::Medium),
                    color: Some(col(TEXT)),
                    ..Default::default()
                }) { label.to_string() }
                if let Some(h) = hint_el {
                    h
                }
            }
        }
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended {
                on_pick();
            }
            TouchResponse::CONSUMED
        })
    }
}

/// Notice a share the browser ended itself (its "Stop sharing" bar): while
/// the button shows sharing, ask the seam every 2 s, and when the share is
/// gone put the flag down so peers drop the tile and the icon goes dark.
pub(super) fn watch_screen_share(
    ch: i64,
    share: Signal<bool>,
    muted: Signal<bool>,
    deafened: Signal<bool>,
    camera: Signal<bool>,
) {
    runtime_core::after_ms_detached(2_000, move || {
        if !share.get() {
            return;
        }
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            crate::backend::screen_share_active(ch),
            move |still_on| {
                if !share.get() {
                    return;
                }
                if still_on {
                    watch_screen_share(ch, share, muted, deafened, camera);
                    return;
                }
                runtime_core::spawn_then_in(
                    &crate::app::shell_alive(),
                    crate::backend::set_voice_flags(ch, muted.get(), deafened.get(), camera.get(), false),
                    move |_| share.set(false),
                );
            },
        );
    });
}
