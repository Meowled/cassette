//! The "Join a Server" dialog: takes an invite code (or a link that ends in
//! one) and says what came of it.
//!
//! Its signals belong to the caller, which resets them when it opens the
//! dialog.

use std::rc::Rc;

use runtime_core::{component, rx, ui, Element, Signal};

use discord_server::invites::RedeemResult;

use crate::dialog::{Dialog, DialogField};
use crate::icon_button::Press;
use crate::styles::DialogText;
use crate::text_button::{ButtonKind, TextButton};

/// What the dialog says once the server let the person in.
fn joined_line(joined: &RedeemResult) -> String {
    if joined.already_member {
        format!("You're already a member of this server (role: {})", joined.role)
    } else {
        format!("Joined! Your role is: {}", joined.role)
    }
}

/// `result` is set once the server took the code, `error` when it did not.
/// `servers` is refreshed then, and `on_enter` opens the joined server.
#[component]
pub fn JoinServerModal(
    open: Signal<bool>,
    code: Signal<String>,
    result: Signal<Option<RedeemResult>>,
    error: Signal<String>,
    busy: Signal<bool>,
    servers: Signal<Vec<crate::servers::ServerSummary>>,
    on_enter: Option<Rc<dyn Fn(i64)>>,
) -> Element {
    let close = move || open.set(false);
    let join = Press::from(move || {
        let typed = crate::invite::code_from_input(&code.get());
        if typed.is_empty() || busy.get() {
            return;
        }
        busy.set(true);
        error.set(String::new());
        let on_enter = on_enter.clone();
        // Anchored on the app shell, where the dialog's signals live.
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            async move {
                let joined = crate::backend::redeem_invite(typed).await;
                let list = crate::backend::list_servers().await.unwrap_or_default();
                (joined, list)
            },
            move |(joined, list)| {
                match joined {
                    Ok(joined) => {
                        let server_id = joined.server_id;
                        result.set(Some(joined));
                        servers.set(list);
                        if let Some(enter) = on_enter {
                            enter(server_id);
                        }
                    }
                    Err(why) => error.set(why),
                }
                busy.set(false);
            },
        );
    });
    let submit = join.clone();
    let actions = vec![ui! {
        if result.get().is_some() {
            TextButton(test_id = "join-server-done", label = "Done", on_press = close)
        } else {
            TextButton(test_id = "join-server-cancel", label = "Cancel", kind = ButtonKind::Secondary, on_press = close)
            TextButton(
                test_id = "join-server-join",
                label = rx!((if busy.get() { "Joining…" } else { "Join" }).to_string()),
                disabled = rx!(busy.get() || code.get().trim().is_empty()),
                on_press = join.clone(),
            )
        }
    }];
    ui! {
        Dialog(
            test_id = "join-server",
            title = "Join a Server",
            about = rx!((if result.get().is_some() { "" } else { "Paste the invite a friend sent you." }).to_string()),
            on_close = close,
            actions = actions,
        ) {
            if result.get().is_some() {
                text(style = DialogText()) { move || result.get().as_ref().map(joined_line).unwrap_or_default() }
            } else {
                DialogField(
                    test_id = "join-server-code-input",
                    label = "Invite code or link",
                    value = code,
                    error = error,
                    on_submit = submit.clone(),
                )
            }
        }
    }
}
