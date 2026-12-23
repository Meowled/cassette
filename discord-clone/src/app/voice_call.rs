//! Getting into a voice channel's call and out of it again, and following how
//! the call does meanwhile.
//!
//! The server lets this account into a call at once, and everybody sees it
//! there. The sound takes a moment more: the browser asks for the microphone,
//! and the call's own server is dialled. Either can fail while the server goes
//! on counting this account in. So there are three things to show: the channel
//! being joined, the one joined, and what is wrong with its call.

use std::cell::Cell;

use super::*;

/// A voice channel this tab is on its way into.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Joining {
    pub(super) server: i64,
    pub(super) channel: i64,
    /// Tells two tries at the same channel apart.
    attempt: u32,
}

/// How often the call is asked who is speaking.
const ASK_MS: i32 = 400;

thread_local! {
    static ATTEMPTS: Cell<u32> = const { Cell::new(0) };
    /// Moves when another call is followed, which ends the asking for the one before.
    static FOLLOWED: Cell<u32> = const { Cell::new(0) };
}

fn next(count: &Cell<u32>) -> u32 {
    count.set(count.get().wrapping_add(1));
    count.get()
}

/// The server and the voice channel this tab is on its way into, or else in.
pub(super) fn current(joining: Option<Joining>, joined: Option<(u32, u32)>) -> Option<(i64, i64)> {
    joining.map(|on| (on.server, on.channel)).or(joined.map(|(server, at)| (server.into(), at.into())))
}

/// Join the call in `channel`, in place of the one this tab is in. For the
/// channel it is in already, dial that call again.
pub(super) fn join(s: &ShellState, server: i64, channel: i64) {
    let ShellState { joining, joined_voice, call_trouble, voice_error, voice_stage, muted, deafened, .. } = s.clone();
    let on = Joining { server, channel, attempt: ATTEMPTS.with(next) };
    let again = joined_voice.peek().is_some_and(|(_, at)| i64::from(at) == channel);
    joining.set(Some(on));
    voice_error.set(None);
    if !again {
        voice_stage.set(None);
    }
    runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::join_voice(channel), move |answer| {
        // Left again meanwhile, or another channel was pressed.
        if joining.peek() != Some(on) {
            return;
        }
        joining.set(None);
        if let Err(why) = answer {
            voice_error.set(Some((channel, why)));
            return;
        }
        joined_voice.set(Some((server as u32, channel as u32)));
        call_trouble.set(crate::backend::call_trouble(channel));
        // A new call starts with an open microphone, and the server remembers of a call dialled again what it sent before. So
        // tell both what the buttons say.
        let (mic_off, deaf) = (muted.peek(), deafened.peek());
        if mic_off || deaf || again {
            runtime_core::spawn_then_in(
                &crate::app::shell_alive(),
                crate::backend::set_voice_flags(channel, mic_off, deaf, false, false),
                move |answer| {
                    if let Err(why) = answer {
                        voice_error.set(Some((channel, why)));
                    }
                },
            );
        }
    });
}

/// Leave the call, or give up joining one.
pub(super) fn leave(s: &ShellState) {
    let ShellState { joining, joined_voice, voice_stage, .. } = s.clone();
    let mut left: Vec<i64> = joining.peek().map(|on| on.channel).into_iter().collect();
    left.extend(joined_voice.peek().map(|(_, at)| i64::from(at)).filter(|at| !left.contains(at)));
    joining.set(None);
    joined_voice.set(None);
    voice_stage.set(None);
    for channel in left {
        runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::leave_voice(channel), |answer| {
            if let Err(why) = answer {
                crate::toast::failed(why);
            }
        });
    }
}

/// While this tab is in a call, ask it who is speaking, which videos there are
/// and whether it still holds. The shell calls this once.
pub(super) fn follow(s: &ShellState) {
    let s = s.clone();
    runtime_core::effect!({
        let joined = s.joined_voice.get();
        runtime_core::untrack(|| {
            let turn = FOLLOWED.with(next);
            match joined {
                Some((_, at)) => ask(&s, at.into(), turn),
                None => {
                    s.call_trouble.set(None);
                    if crate::backend::clear_speaking() {
                        s.live_voice_rev.update(|r| r.wrapping_add(1));
                    }
                }
            }
        });
    });
}

/// Ask the call in `channel` now and then, until `turn` is over.
fn ask(s: &ShellState, channel: i64, turn: u32) {
    const BLOCKED: &str = "click anywhere on the page to hear the call";
    let s = s.clone();
    runtime_core::after_ms_detached(ASK_MS, move || {
        if FOLLOWED.with(Cell::get) != turn || !s.joined_voice.is_alive() {
            return;
        }
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            async move {
                let speaking = crate::backend::refresh_speaking(channel).await;
                let videos = crate::backend::refresh_video_feeds(channel).await;
                let blocked = crate::backend::call_audio_blocked(channel).await;
                (speaking || videos, blocked)
            },
            move |(changed, blocked)| {
                if changed {
                    s.live_voice_rev.update(|r| r.wrapping_add(1));
                }
                let err = s.voice_error;
                let showing = matches!(err.get(), Some((c, ref m)) if c == channel && m == BLOCKED);
                if blocked && !showing {
                    err.set(Some((channel, BLOCKED.to_string())));
                } else if !blocked && showing {
                    err.set(None);
                }
                // While the call is dialled again, the old one's end is no news.
                if s.joining.peek().is_none() {
                    s.call_trouble.set(crate::backend::call_trouble(channel));
                }
                ask(&s, channel, turn);
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::{current, Joining};

    #[test]
    fn the_channel_being_joined_comes_before_the_one_joined() {
        let joining = Joining { server: 1, channel: 7, attempt: 1 };
        assert_eq!(current(Some(joining), Some((2, 8))), Some((1, 7)));
        assert_eq!(current(None, Some((2, 8))), Some((2, 8)));
        assert_eq!(current(None, None), None);
    }
}
