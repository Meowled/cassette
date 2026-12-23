//! Where the app starts: at the place the user was last, as soon as a
//! connection has said what they are in. And where it goes when they are out of
//! the server that is open.

use super::shell_state::{enter_live_server, show_direct};
use super::*;
use crate::servers::ServerSummary;

/// What to open: a server, with one of its channels if that was open, and in
/// front of it a direct conversation.
#[derive(Debug, Default, PartialEq)]
struct Start {
    server: Option<i64>,
    channel: Option<i64>,
    direct: Option<i64>,
}

/// Where to start when `last` was saved as the last place (see
/// [`crate::auth::load_last_view`]) and the user is in `servers` and `directs`
/// now. The first server stands in for one that is gone, and is behind a direct
/// conversation.
fn start_at(last: Option<(i64, i64, i64)>, servers: &[i64], directs: &[i64]) -> Start {
    let server = servers.first().copied();
    match last {
        Some((0, last, channel)) if servers.contains(&last) => {
            Start { server: Some(last), channel: Some(channel), direct: None }
        }
        Some((1, last, _)) if directs.contains(&last) => Start { server, channel: None, direct: Some(last) },
        _ => Start { server, ..Default::default() },
    }
}

/// A connection has its first state, which holds every server and every direct
/// conversation of the user. The first one after signing in also opens the
/// place to start at.
pub(super) fn state_arrived(s: &ShellState) {
    let s = s.clone();
    let lists = async { (crate::backend::list_servers().await, crate::backend::list_dms().await) };
    runtime_core::spawn_then_in(&shell_alive(), lists, move |(servers, directs)| {
        let (Ok(servers), Ok(directs)) = (servers, directs) else { return };
        if !s.loaded.get() {
            s.loaded.set(true);
            let server_ids: Vec<i64> = servers.iter().map(|server| server.id).collect();
            let direct_ids: Vec<i64> = directs.iter().map(|dm| dm.channel_id).collect();
            open(&s, start_at(crate::auth::load_last_view(), &server_ids, &direct_ids));
        }
        told_servers(&s, servers);
        directs::told(&s, directs);
    });
}

/// Take over `servers`, the ones the user is in now. Says which they are out of
/// since the last time: they left, were taken out, or it was deleted. When that
/// one is open, the first of the others opens in its place.
pub(super) fn told_servers(s: &ShellState, servers: Vec<ServerSummary>) {
    let gone = no_longer_in(&s.live_servers.get(), &servers);
    for server in &gone {
        crate::toast::done(format!("You are no longer in {}.", server.name));
    }
    if gone.iter().any(|server| s.active_live_server.get() == Some(server.id)) {
        // Its settings and the dialogs about it would go on with the server
        // that opens now.
        for about_it in [s.ss_open, s.cc_open, s.rc_open, s.invite_mode, s.live_invite_mode] {
            about_it.set(false);
        }
        // Whoever has a direct conversation in front stays there.
        if !s.live_dm_mode.get() {
            mobile::show(mobile::Pane::List);
        }
        let ids: Vec<i64> = servers.iter().map(|server| server.id).collect();
        open(s, start_at(None, &ids, &[]));
    }
    s.live_servers.set(servers);
}

/// The servers of `before` that are not in `now`.
fn no_longer_in(before: &[ServerSummary], now: &[ServerSummary]) -> Vec<ServerSummary> {
    before.iter().filter(|old| !now.iter().any(|server| server.id == old.id)).cloned().collect()
}

fn open(s: &ShellState, start: Start) {
    // Entering a server puts it in front, but the user may be at their direct
    // messages.
    let in_directs = s.live_dm_mode.get();
    match start.server {
        Some(server) => enter_live_server(s.clone(), server, s.live_unread.clone(), start.channel),
        None => {
            s.active_live_server.set(None);
            s.active_live_channel.set(None);
            s.live_channels.set(Vec::new());
            s.live_members.set(Vec::new());
        }
    }
    s.live_dm_mode.set(in_directs);
    if let Some(direct) = start.direct {
        show_direct(s, direct);
    }
}

#[cfg(test)]
mod tests {
    use super::{no_longer_in, start_at, ServerSummary, Start};

    #[test]
    fn a_server_that_is_not_in_the_new_list_is_gone() {
        let server = |id: i64| ServerSummary { id, name: format!("Server {id}"), icon_url: None };
        let (seven, eight, nine) = (server(7), server(8), server(9));
        let before = [seven.clone(), eight.clone()];
        assert_eq!(no_longer_in(&before, &[eight, nine]), vec![seven]);
        assert!(no_longer_in(&before, &before).is_empty());
        assert!(no_longer_in(&[], &before).is_empty());
    }

    #[test]
    fn it_starts_where_the_user_was() {
        let channel = Start { server: Some(8), channel: Some(81), direct: None };
        assert_eq!(start_at(Some((0, 8, 81)), &[7, 8], &[3]), channel);
        let direct = Start { server: Some(7), channel: None, direct: Some(3) };
        assert_eq!(start_at(Some((1, 3, 0)), &[7, 8], &[2, 3]), direct);
    }

    #[test]
    fn the_first_server_stands_in_for_a_place_that_is_gone() {
        let first = || Start { server: Some(7), channel: None, direct: None };
        assert_eq!(start_at(None, &[7, 8], &[3]), first());
        assert_eq!(start_at(Some((0, 9, 91)), &[7, 8], &[3]), first());
        assert_eq!(start_at(Some((1, 4, 0)), &[7, 8], &[3]), first());
        assert_eq!(start_at(Some((0, 9, 91)), &[], &[]), Start::default());
    }
}
