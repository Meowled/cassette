//! The "Invite People" dialog: asks how long the invite should last, makes
//! it, and shows its code.
//!
//! Its signals belong to the caller, which resets them when it opens the
//! dialog.

use runtime_core::{component, rx, ui, Element, Signal};

use discord_server::invites::Invite;

use crate::choice::ChoiceChip;
use crate::dialog::{Dialog, DialogPart};
use crate::invite_link_display::InviteLinkDisplay;
use crate::styles::ChoiceRow;
use crate::text_button::{ButtonKind, TextButton};

/// How long an invite can last, in seconds.
const MINUTES_30: i64 = 30 * 60;
const DAY: i64 = 24 * 60 * 60;

/// `expiry` is the picked chip: 30 minutes, 1 day or never. `created` holds the
/// invite once the server made it, `created_err` what it said against it.
#[component]
pub fn InviteModal(
    open: Signal<bool>,
    server_id: Signal<Option<i64>>,
    expiry: Signal<usize>,
    created: Signal<Option<Invite>>,
    created_err: Signal<String>,
) -> Element {
    let close = move || open.set(false);
    let create = move || {
        let Some(server) = server_id.get() else { return };
        let lasts = match expiry.get() {
            0 => Some(MINUTES_30),
            1 => Some(DAY),
            _ => None,
        };
        let until = lasts.map(|secs| crate::data::now_secs() + secs);
        created_err.set(String::new());
        // Anchored on the app shell, where the dialog's signals live.
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            crate::backend::create_invite(server, until, None),
            move |made| match made {
                Ok(invite) => created.set(Some(invite)),
                Err(why) => created_err.set(why),
            },
        );
    };
    let actions = vec![ui! {
        if created.get().is_some() {
            TextButton(test_id = "invite-close", label = "Done", on_press = close)
        } else {
            TextButton(test_id = "invite-cancel", label = "Cancel", kind = ButtonKind::Secondary, on_press = close)
            TextButton(test_id = "invite-create", label = "Create invite", on_press = create)
        }
    }];
    ui! {
        Dialog(test_id = "invite", title = "Invite People", on_close = close, actions = actions) {
            match created.get().map(|invite| invite.code) {
                Some(code) => { InviteLinkDisplay(code = code.clone()) },
                None => {
                    DialogPart(label = "Expires after", error = created_err) {
                        view(style = ChoiceRow()) {
                            ChoiceChip(
                                test_id = "invite-30-minutes",
                                label = "30 minutes",
                                chosen = rx!(expiry.get() == 0),
                                on_press = move || expiry.set(0),
                            )
                            ChoiceChip(
                                test_id = "invite-1-day",
                                label = "1 day",
                                chosen = rx!(expiry.get() == 1),
                                on_press = move || expiry.set(1),
                            )
                            ChoiceChip(
                                test_id = "invite-never",
                                label = "Never",
                                chosen = rx!(expiry.get() == 2),
                                on_press = move || expiry.set(2),
                            )
                        }
                    }
                },
            }
        }
    }
}
