//! The strip above the user panel while this tab is in a call, or on its way
//! into one: how the call does, where it is, and the button that leaves it.

use crate::icon_button::{IconButton, IconButtonSize, Press};
use crate::styles::{VoiceStripBox, VoiceStripLine, VoiceStripPlace, VoiceStripText, VoiceStripWhy};
use crate::text_button::{ButtonKind, ButtonSize, TextButton};
use crate::theme;
use super::voice_call::{current, Joining};
use super::*;
use runtime_core::accessibility::Role;
use runtime_core::{component, Memo};

const SIGNAL_PX: f32 = 18.0;
const TITLE_PX: f32 = 13.0;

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

/// How the call does.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    Joining,
    Up,
    /// The server counts this account in, but no sound goes through.
    Down,
}

impl Line {
    fn title(self) -> &'static str {
        match self {
            Line::Joining => "Connecting…",
            Line::Up => "Voice Connected",
            Line::Down => "No Connection",
        }
    }

    fn tint(self) -> &'static str {
        match self {
            Line::Joining => theme::WARNING,
            Line::Up => theme::SUCCESS,
            Line::Down => theme::DANGER,
        }
    }
}

/// Shows nothing while this tab is in no call. `trouble` says why no sound
/// goes through; under it, `on_retry` dials the call again.
#[component]
pub(super) fn VoiceStrip(
    #[prop(required)] joining: Signal<Option<Joining>>,
    #[prop(required)] joined: Signal<Option<(u32, u32)>>,
    #[prop(required)] trouble: Signal<Option<String>>,
    #[prop(required)] channels: Signal<Vec<crate::servers::ChannelSummary>>,
    #[prop(required)] servers: Signal<Vec<crate::servers::ServerSummary>>,
    #[prop(required)] button_size: Memo<IconButtonSize>,
    #[prop(static)] on_retry: Press,
    #[prop(static)] on_leave: Press,
) -> Element {
    let call = memo(move || current(joining.get(), joined.get()));
    let why = memo(move || trouble.get().filter(|_| joining.get().is_none()));
    let line = memo(move || {
        if joining.get().is_some() {
            Line::Joining
        } else if why.with(|why| why.is_some()) {
            Line::Down
        } else {
            Line::Up
        }
    });
    let title = move || StyleRules {
        font_size: Some(px(TITLE_PX)),
        font_weight: Some(FontWeight::SemiBold),
        color: Some(col(line.get().tint())),
        ..Default::default()
    };
    ui! {
        match call.get() {
            None => {},
            Some((server, channel)) => {{
                let (server, channel) = (*server, *channel);
                let (retry, leave) = (on_retry.clone(), on_leave.clone());
                ui! {
                    view(style = VoiceStripBox(), test_id = "voice-strip") {
                        view(style = VoiceStripLine()) {
                            icon(icons_lucide::SIGNAL).color(move || theme::live(line.get().tint())).size(SIGNAL_PX)
                            view(style = VoiceStripText()) {
                                text(style = title) { move || line.get().title().to_string() }
                                text(style = VoiceStripPlace()) { move || place(server, channel, channels, servers) }
                            }
                            .a11y_role(Role::Status)
                            IconButton(
                                test_id = "voice-disconnect",
                                label = "Disconnect",
                                glyph = icons_lucide::PHONE_OFF,
                                size = button_size,
                                on_press = leave,
                            )
                        }
                        match why.get() {
                            None => {},
                            Some(why) => {
                                text(style = VoiceStripWhy(), test_id = "voice-trouble") { why.clone() }
                                TextButton(
                                    test_id = "voice-retry",
                                    label = "Try Again",
                                    kind = ButtonKind::Secondary,
                                    size = ButtonSize::Small,
                                    on_press = retry.clone(),
                                )
                            }
                        }
                    }
                }
            }}
        }
    }
}
