//! The notification settings dialog for one server or channel: mute it for
//! a while (or until turned back on), and pick what notifies — all
//! messages, only @mentions, nothing, or the default. Opened from the
//! server menu and a channel's menu.

use std::cell::Cell;

use discord_server::notification_settings::{Level, NotificationSetting, Scope, MUTED_UNTIL_TURNED_OFF};
use runtime_core::{
    signal, switch, ui, AlignItems, Element, FlexDirection, Signal, StyleRules, TouchPhase, TouchResponse,
};

use crate::dialog::{Dialog, DialogPart, DialogSize};
use crate::style_helpers::{col, px, rounded};
use crate::styles::{DialogAbout, DialogList, OptionList};
use crate::theme;

/// What the dialog is open for: the scope, its id and a display name.
type Target = Option<(Scope, i64, String)>;

thread_local! {
    static OPEN: Cell<Option<Signal<Target>>> = const { Cell::new(None) };
}

/// Set up the dialog's state (once, from `app_shell`).
pub(crate) fn install() {
    OPEN.with(|o| o.set(Some(signal(None))));
}

/// The open/closed signal, for Escape (see `app::popups`).
pub(crate) fn open_signal() -> Signal<Target> {
    OPEN.with(|o| o.get()).expect("notif_menu::install runs in app_shell")
}

/// Open the dialog for a server or channel.
pub(crate) fn open_for(scope: Scope, id: i64, name: String) {
    open_signal().set(Some((scope, id, name)));
}

const MUTES: [(&str, i64, &str); 5] = [
    ("For 15 minutes", 15 * 60_000, "notif-mute-15m"),
    ("For 1 hour", 60 * 60_000, "notif-mute-1h"),
    ("For 8 hours", 8 * 60 * 60_000, "notif-mute-8h"),
    ("For 24 hours", 24 * 60 * 60_000, "notif-mute-24h"),
    ("Until I turn it back on", 0, "notif-mute-forever"),
];

/// "Muted for 37 more minutes" and the like.
fn mute_note(until: i64) -> String {
    if until == MUTED_UNTIL_TURNED_OFF {
        return "Muted until you turn it back on".to_string();
    }
    let mins = ((until - runtime_shared::time::epoch_millis()) / 60_000).max(1);
    if mins < 90 {
        format!("Muted for {mins} more minute{}", if mins == 1 { "" } else { "s" })
    } else {
        format!("Muted for about {} more hours", (mins + 30) / 60)
    }
}

fn option_row(label: String, picked: bool, on_tap: impl Fn() + 'static, test_id: &'static str) -> Element {
    let hovered = signal(false);
    let mark = if picked { "✓" } else { "" }.to_string();
    ui! {
        view(style = move || StyleRules {
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            height: Some(px(34.0)),
            padding_left: Some(px(10.0)),
            padding_right: Some(px(10.0)),
            background: Some(col(if hovered.get() { theme::BG_HOVER } else { "transparent" })),
            ..rounded(4.0)
        }, test_id = test_id) {
            text(style = StyleRules {
                font_size: Some(px(14.0)),
                color: Some(col(theme::TEXT_NORMAL)),
                flex_grow: Some(runtime_core::Tokenized::Literal(1.0)),
                ..Default::default()
            }) { label }
            text(style = StyleRules {
                font_size: Some(px(14.0)),
                color: Some(col(theme::ACCENT)),
                ..Default::default()
            }, test_id = "notif-mark") { mark }
        }
        .on_hover(move |on| hovered.set(on))
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended {
                on_tap();
            }
            TouchResponse::CONSUMED
        })
    }
}

/// The settings of `id`: mute it for a while, and what notifies.
fn choices(scope: Scope, id: i64) -> Element {
    let current = crate::notif_prefs::get(scope, id);
    let save = move |s: NotificationSetting| crate::notif_prefs::set(s);
    let muted = crate::notif_prefs::muted(scope, id);
    let note = mute_note(current.muted_until.unwrap_or(MUTED_UNTIL_TURNED_OFF));
    let (mute_heading, default_label) = match scope {
        Scope::Server => ("Mute server", "Use my default (User Settings)"),
        Scope::Channel => ("Mute channel", "Use the server's setting"),
    };
    let levels = [
        ("All messages", Some(Level::All), "notif-level-all"),
        ("Only @mentions", Some(Level::Mentions), "notif-level-mentions"),
        ("Nothing", Some(Level::Nothing), "notif-level-nothing"),
        (default_label, None, "notif-level-default"),
    ];
    let muting = if muted {
        let unmute = move || save(NotificationSetting { muted_until: None, ..current });
        vec![
            ui! { text(style = DialogAbout()) { note } },
            option_row("Unmute".to_string(), false, unmute, "notif-unmute"),
        ]
    } else {
        let mute = |&(label, lasts, test_id): &(&'static str, i64, &'static str)| {
            option_row(label.to_string(), false, move || {
                let until = if lasts == 0 { MUTED_UNTIL_TURNED_OFF } else { runtime_shared::time::epoch_millis() + lasts };
                save(NotificationSetting { muted_until: Some(until), ..current });
            }, test_id)
        };
        MUTES.iter().map(mute).collect()
    };
    let level = |&(label, level, test_id): &(&'static str, Option<Level>, &'static str)| {
        option_row(label.to_string(), current.level == level, move || {
            save(NotificationSetting { level, ..current });
        }, test_id)
    };
    let levels: Vec<Element> = levels.iter().map(level).collect();
    ui! {
        view(style = DialogList()) {
            DialogPart(label = mute_heading) {
                view(style = OptionList()) { muting }
            }
            DialogPart(label = "Notify me about") {
                view(style = OptionList()) { levels }
            }
        }
    }
}

/// The dialog, in the page while it is open for a server or a channel.
pub(crate) fn dialog() -> Element {
    let open = open_signal();
    ui! {
        match open.get() {
            None => {},
            Some((scope, id, name)) => {{
                let (scope, id) = (*scope, *id);
                let place = match scope {
                    Scope::Server => name.clone(),
                    Scope::Channel => format!("#{name}"),
                };
                ui! {
                    Dialog(
                        test_id = "notif-menu",
                        title = "Notification Settings",
                        about = place,
                        size = DialogSize::Narrow,
                        on_close = move || open.set(None),
                    ) {
                        switch(crate::notif_prefs::revision, move |_| choices(scope, id))
                    }
                }
            }},
        }
    }
}
