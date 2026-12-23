//! The strip above the user panel while this tab is in a call: a green "Voice
//! Connected", where the call is, and the button that leaves it.

use crate::icon_button::{IconButton, IconButtonSize};
use crate::styles::{VoiceStripBox, VoiceStripPlace, VoiceStripText, VoiceStripTitle};
use crate::theme;
use super::*;
use runtime_core::{component, Memo};

const SIGNAL_PX: f32 = 18.0;

/// The channel and its server, by name. Another server than the one of the
/// call can be open, so the channel is looked up by itself; `channels` only
/// tells when to look again.
fn place(
    server: i64,
    channel: i64,
    channels: Signal<Vec<crate::servers::ChannelSummary>>,
    servers: Signal<Vec<crate::servers::ServerSummary>>,
) -> String {
    channels.with(|_| ());
    let channel = crate::backend::channel_name(channel).unwrap_or_else(|| "Voice".to_string());
    match servers.with(|all| all.iter().find(|s| s.id == server).map(|s| s.name.clone())) {
        Some(server) => format!("{channel} / {server}"),
        None => channel,
    }
}

#[component]
pub(super) fn VoiceStrip(
    #[prop(required)] joined: Signal<Option<(u32, u32)>>,
    #[prop(required)] channels: Signal<Vec<crate::servers::ChannelSummary>>,
    #[prop(required)] servers: Signal<Vec<crate::servers::ServerSummary>>,
    #[prop(required)] button_size: Memo<IconButtonSize>,
) -> Element {
    // Hangs up as the stage does. The marker alone would leave the call
    // running, microphone and all, while the app says you have left.
    let leave = move || {
        let Some((_, at)) = joined.get() else { return };
        let cid = i64::from(at);
        runtime_core::spawn_then_in(&crate::app::shell_alive(), crate::backend::leave_voice(cid), move |_| {
            if joined.get().is_some_and(|(_, now)| now == at) {
                joined.set(None);
            }
        });
    };
    ui! {
        match joined.get() {
            None => {},
            Some((server, channel)) => {{
                let (server, channel) = (i64::from(*server), i64::from(*channel));
                ui! {
                    view(style = VoiceStripBox(), test_id = "voice-strip") {
                        icon(icons_lucide::SIGNAL).color(|| theme::live(theme::SUCCESS)).size(SIGNAL_PX)
                        view(style = VoiceStripText()) {
                            text(style = VoiceStripTitle()) { "Voice Connected" }
                            text(style = VoiceStripPlace()) { move || place(server, channel, channels, servers) }
                        }
                        IconButton(
                            test_id = "voice-disconnect",
                            label = "Disconnect",
                            glyph = icons_lucide::PHONE_OFF,
                            size = button_size,
                            on_press = leave,
                        )
                    }
                }
            }}
        }
    }
}
