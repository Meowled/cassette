//! The rail's modal dialogs: join a server, create a server, and the live
//! channel create / rename / delete, invite and server
//! settings panels. Split out of `rail.rs`; reads the shared dialog state
//! through `ShellState`.
//!
//! Each dialog is in the page only while it is open (see `crate::dialog`), and is returned as itself, not inside an extra
//! `view`: a dialog is a full-screen absolute layer sized 100% of its parent, and on Android a percentage resolves against
//! the direct parent (a browser uses the positioned ancestor), so inside a zero-size wrapper it came out 0x0 there and
//! never showed.

use super::share_dialog::ShareDialog;
use super::*;
use crate::icon_button::Press;

pub(super) struct ModalsParts {
    pub(super) join_el: Element,
    pub(super) create_el: Element,
    pub(super) cc_el: Element,
    pub(super) rc_el: Element,
    pub(super) dc_el: Element,
    pub(super) invite_el: Element,
    pub(super) ss_el: Element,
    pub(super) viewer_el: Element,
    pub(super) dialog_el: Element,
}

pub(super) fn build(s: &ShellState) -> ModalsParts {
    let ShellState { active_live_channel, active_live_server, cc_busy, cc_err, cc_kind, cc_name, cc_open, create_busy, create_error, create_name, create_open, dc_busy, dc_cid, dc_err, dc_is_category, dc_name, dc_open, gateway, invite_created, invite_err, invite_expiry, invite_mode, join_busy, join_code, join_error, join_open, join_result, live_channels, live_kick_confirm, live_member_error, live_members, live_servers, live_unread, live_unread_rev, rc_busy, rc_cid, rc_err, rc_is_category, rc_name, rc_open, ss_add_user_id, ss_busy, ss_err, ss_icon, ss_name, ss_open, ss_owner, share_viewer_open, share_watch, joined_voice, live_voice_rev, live_voice_roster, ..} = s.clone();
    // A successful redeem auto-enters the joined server: select it, clear
    // stale channel/moderation state, and pull its channels + roster + unread
    // counts (the enter-live pattern the rail's tile handler and Create modal
    // use), so after Done the server is open rather than "No server selected".
    // The shell_state helper spawns its fetches through `spawn_then_in` itself,
    // anchored on `shell_alive()` so a torn-down scope can't land a write on a
    // freed slot.
    let join_enter: std::rc::Rc<dyn Fn(i64)> = std::rc::Rc::new({
        let shell = s.clone();
        move |sid: i64| { enter_live_server(shell.clone(), sid, shell.live_unread.clone(), None); }
    });
    let join_el = ui! {
        if join_open.get() {
            JoinServerModal(
                open = join_open,
                code = join_code,
                result = join_result,
                error = join_error,
                busy = join_busy,
                servers = live_servers,
                on_enter = Some(join_enter.clone()),
            )
        }
    };

    // --- "Create a Server" modal ------------------------------------------
    // Trigger is the rail's green PLUS circle ("Add a Server"). `on_create`
    // mints a REAL backend server via the
    // `crate::servers::create_server` RPC (the backend seeds the owner's
    // membership row plus a default `#general` text channel, so the fresh
    // server is immediately usable), then re-fetches `live_servers` so the new
    // server appears in the rail's live section (the same refresh the Join
    // modal uses) and auto-enters it (selects it + pulls its channels, the
    // enter-live pattern below). `Signal` is `Copy`, so the captured `set`
    // stays `Fn`.
    let create_on_create: Rc<dyn Fn(String)> = Rc::new({
        let live_servers = live_servers.clone();
        let active_live_server = active_live_server.clone();
        let active_live_channel = active_live_channel.clone();
        let live_channels = live_channels.clone();
        let live_members = live_members.clone();
        let live_member_error = live_member_error.clone();
        let live_kick_confirm = live_kick_confirm.clone();
        let live_unread = live_unread.clone();
        let live_unread_rev = live_unread_rev.clone();
        let create_open = create_open;
        let create_error = create_error;
        let create_busy = create_busy;
        move |name: String| {
            let name_owned = name.clone();
            // Clone the `Rc` in the `Fn` body (not inside the `async move`):
            // the `async move` block would otherwise try to move the captured
            // `Rc` out of the `Fn` closure (E0507) — the enter-live handler
            // uses the same `let unread_buf = unread_buf.clone()` idiom.
            let buf = live_unread.clone();
            let c_err = create_error;
            let c_busy = create_busy;
            c_err.set(String::new());
            c_busy.set(true);
            runtime_core::spawn_then_in(
                // Anchored on the app shell: the create modal's busy/error and
                // the rail/pane signals live there, and this handler rebuilds
                // the modal it sits in. Create and every follow-up fetch run in
                // the future; the callback does the signal writes in order.
                &crate::app::shell_alive(),
                async move {
                    let created = crate::backend::create_server(name_owned).await;
                    match &created {
                        Ok(summary) => {
                            let sid = summary.id;
                            (created,
                                Some(crate::backend::list_servers().await),
                                Some(crate::backend::list_channels(sid).await),
                                Some(crate::backend::list_members(sid).await),
                                Some(crate::backend::unread_counts(sid).await))
                        }
                        Err(_) => (created, None, None, None, None)
                    }
                },
                move |created_and| {
                    let (created, server_list, channel_list, member_list, count_list) = created_and;
                    match created {
                        Ok(summary) => {
                            // The backend persisted the server + default
                            // channel; re-fetch the live server list (the same
                            // RPC the rail's live section uses) so the new
                            // server appears without a reload.
                            if let Some(Ok(list)) = server_list {
                                live_servers.set(list);
                            }
                            // Auto-enter the new server, mirroring the enter-
                            // live handler: select it, reset any stale channel/
                            // moderation state, and pull its channels + roster
                            // + unread counts.
                            active_live_server.set(Some(summary.id));
                            active_live_channel.set(None);
                            live_kick_confirm.set(None);
                            live_member_error.set(String::new());
                            live_members.set(Vec::new());
                            if let Some(Ok(channels)) = channel_list {
                                // Auto-select the first text channel (same as
                                // the enter-live tile handler): the main panes
                                // key on `active_live_channel`, so a freshly
                                // created server would otherwise sit on a
                                // stale / mock main pane until a channel row
                                // is tapped.
                                let first = channels
                                    .iter()
                                    .find(|c| c.kind == "text")
                                    .map(|c| c.id);
                                live_channels.set(channels);
                                if let Some(id) = first {
                                    active_live_channel.set(Some(id));
                                    // Persist the landing spot for this account
                                    // so a refresh re-enters the just-created
                                    // server's first channel.
                                    crate::auth::save_last_view_channel(summary.id, id);
                                    // Auto-selecting doesn't fetch history on
                                    // its own, so send it explicitly or the
                                    // fresh server sits on an empty pane until
                                    // a channel row is manually re-tapped.
                                    gateway.request_history(id, None);
                                }
                            }
                            if let Some(Ok(members)) = Some(member_list).flatten() {
                                crate::mentions::members_loaded(summary.id, &members);
                                live_members.set(members);
                            }
                            if let Some(Ok(counts)) = count_list {
                                unread::told(&buf, live_unread_rev, None, counts);
                            }
                            // Success: the server exists and we're auto-entering
                            // it, so close the modal. (On the error path below
                            // the modal stays open so the inline message is
                            // visible and the name field can be corrected and
                            // resubmitted.)
                            create_open.set(false);
                        }
                        Err(msg) => {
                            // Surface the backend's own rejection inline in the
                            // modal (e.g. an empty name -> "server name must not
                            // be empty"). The modal stays open; the name field
                            // is still editable so the user can correct it and
                            // hit Create again. We do NOT close here — closing
                            // on failure would hide the very message we just
                            // set.
                            eprintln!("create_server failed: {msg}");
                            c_err.set(msg);
                        }
                    }
                    c_busy.set(false);
                },
            );
        }
    });
    // The create modal's secondary "Have an invite already? Join a Server"
    // link hands the Join flow to this caller: per-open resets (code, result,
    // error, busy) then open the join overlay.
    let create_on_join = Press::from(move || {
        join_code.set(String::new());
        join_result.set(None);
        join_error.set(String::new());
        join_busy.set(false);
        join_open.set(true);
    });
    let create_el = ui! {
        if create_open.get() {
            CreateServerModal(
                open = create_open,
                name = create_name,
                error = create_error,
                busy = create_busy,
                on_create = Some(create_on_create.clone()),
                on_join = create_on_join.clone(),
            )
        }
    };

    let cc_el = ui! {
        if cc_open.get() {
            CreateChannelModal(
                open = cc_open,
                server_id = active_live_server,
                name = cc_name,
                kind = cc_kind,
                busy = cc_busy,
                error = cc_err,
                channels = live_channels,
            )
        }
    };
    let rc_el = ui! {
        if rc_open.get() {
            RenameChannelModal(
                open = rc_open,
                server_id = active_live_server,
                channel_id = rc_cid,
                is_category = rc_is_category,
                name = rc_name,
                busy = rc_busy,
                error = rc_err,
                channels = live_channels,
            )
        }
    };
    let dc_el = ui! {
        if dc_open.get() {
            DeleteChannelModal(
                open = dc_open,
                server_id = active_live_server,
                channel_id = dc_cid,
                is_category = dc_is_category,
                channel_name = dc_name,
                busy = dc_busy,
                error = dc_err,
                channels = live_channels,
            )
        }
    };
    let invite_el = ui! {
        if invite_mode.get() {
            InviteModal(
                open = invite_mode,
                server_id = active_live_server,
                expiry = invite_expiry,
                created = invite_created,
                created_err = invite_err,
            )
        }
    };
    let viewer_el = ui! {
        ShareViewer(
            open = share_viewer_open,
            watch = share_watch,
            joined = joined_voice,
            rev = live_voice_rev,
            roster = live_voice_roster.clone(),
        )
    };
    // Resolution and frame rate, asked before a screen share starts.
    let ShellState { share_dialog_open, muted, deafened, camera, screen_share, voice_error, .. } = s.clone();
    let dialog_el = ui! {
        if share_dialog_open.get() {
            ShareDialog(
                open = share_dialog_open,
                joined = joined_voice,
                muted = muted,
                deafened = deafened,
                camera = camera,
                screen_share = screen_share,
                err = voice_error,
            )
        }
    };
    // Built when it opens and dropped when it closes (see `overlays::build`'s user settings): built once at a cold start
    // with a saved session, Android showed it blank.
    let ss_el = switch(
        move || ss_open.get(),
        move |open: &bool| {
            if !*open {
                return ui! { view(style = StyleRules { width: Some(px(0.0)), height: Some(px(0.0)), ..Default::default() }) {} };
            }
            ui! {
                ServerSettingsPanel(
                    open = ss_open,
                    server_id = active_live_server,
                    name = ss_name,
                    icon = ss_icon,
                    new_owner_id = ss_owner,
                    busy = ss_busy,
                    error = ss_err,
                    servers = live_servers,
                    members = live_members,
                    add_member_user_id = ss_add_user_id,
                )
            }
        },
    );
    ModalsParts { join_el, create_el, cc_el, rc_el, dc_el, invite_el, ss_el, viewer_el, dialog_el }
}
