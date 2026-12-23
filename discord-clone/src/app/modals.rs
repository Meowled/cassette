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
use super::shell_state::open_channel;
use super::*;
use crate::icon_button::Press;

pub(super) struct ModalsParts {
    pub(super) join_el: Element,
    pub(super) create_el: Element,
    pub(super) cc_el: Element,
    pub(super) rc_el: Element,
    pub(super) invite_el: Element,
    pub(super) ss_el: Element,
    pub(super) viewer_el: Element,
    pub(super) dialog_el: Element,
}

pub(super) fn build(s: &ShellState) -> ModalsParts {
    let ShellState { active_live_server, cc_busy, cc_err, cc_kind, cc_name, cc_open, create_busy, create_error, create_name, create_open, invite_to, join_busy, join_code, join_error, join_open, join_result, live_channels, live_members, live_servers, rc_busy, rc_err, rc_name, rc_open, rc_what, ss_open, share_viewer_open, share_watch, joined_voice, live_voice_rev, live_voice_roster, ..} = s.clone();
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

    // The new server opens at its first channel.
    let create_on_create: Rc<dyn Fn(String)> = Rc::new({
        let shell = s.clone();
        move |name: String| {
            let shell = shell.clone();
            // Anchored on the app shell, where the dialog's signals live.
            runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::create_server(name), move |made| {
                match made {
                    Ok(server) => {
                        create_open.set(false);
                        enter_live_server(shell.clone(), server.id, shell.live_unread.clone(), None);
                    }
                    Err(why) => create_error.set(why),
                }
                create_busy.set(false);
            });
        }
    });
    // The create modal's secondary "Have an invite already? Join a Server"
    // link hands the Join flow to this caller.
    let create_on_join = Press::from({
        let shell = s.clone();
        move || shell.ask_invite()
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

    let open_made: Rc<dyn Fn(i64, i64)> = Rc::new({
        let shell = s.clone();
        move |server, channel| open_channel(&shell, server, channel)
    });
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
                on_text_channel = open_made.clone(),
            )
        }
    };
    let rc_el = ui! {
        if rc_open.get() {
            RenameChannelModal(
                open = rc_open,
                what = rc_what,
                name = rc_name,
                busy = rc_busy,
                error = rc_err,
                channels = live_channels,
            )
        }
    };
    let invite_el = ui! {
        if let Some(server) = invite_to.get() {
            InviteModal(server = server, on_close = move || invite_to.set(None))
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
    let share_dialog_open = s.share_dialog_open;
    let share = voice_call::press(s, voice_call::share_screen);
    let dialog_el = ui! {
        if share_dialog_open.get() {
            ShareDialog(open = share_dialog_open, on_share = share.clone())
        }
    };
    // Built when it opens and dropped when it closes (see `overlays::build`'s user settings): built once at a cold start
    // with a saved session, Android showed it blank.
    let ss_el = ui! {
        if ss_open.get() {
            ServerSettingsPanel(
                open = ss_open,
                server_id = active_live_server,
                servers = live_servers,
                members = live_members,
            )
        }
    };
    ModalsParts { join_el, create_el, cc_el, rc_el, invite_el, ss_el, viewer_el, dialog_el }
}
