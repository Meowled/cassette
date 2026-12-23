//! The dialog that asks before a channel or a category is deleted.
//!
//! Its signals belong to the caller, which resets them when it opens the
//! dialog. What the server says against it shows under the question.

use runtime_core::{component, rx, ui, Element, Signal};

use crate::dialog::Dialog;
use crate::icon_button::Press;
use crate::styles::{DialogError, DialogText};
use crate::text_button::{ButtonKind, TextButton};

/// `channel_id` is the channel, or with `is_category` the category, and
/// `channel_name` its name. `channels` is refreshed when the server deleted it.
#[component]
pub fn DeleteChannelModal(
    open: Signal<bool>,
    server_id: Signal<Option<i64>>,
    channel_id: Signal<Option<i64>>,
    is_category: Signal<bool>,
    channel_name: Signal<String>,
    busy: Signal<bool>,
    error: Signal<String>,
    channels: Signal<Vec<crate::servers::ChannelSummary>>,
) -> Element {
    let name = channel_name.peek();
    let (title, question) = if is_category.peek() {
        ("Delete Category", format!("Delete {name}? The channels in it stay, and move to the top of the list."))
    } else {
        ("Delete Channel", format!("Delete {name}? Its messages are deleted with it, and this can't be undone."))
    };
    let close = move || open.set(false);
    let delete = Press::from(move || {
        let (Some(server), Some(channel)) = (server_id.get(), channel_id.get()) else { return };
        if busy.get() {
            return;
        }
        let is_category = is_category.get();
        busy.set(true);
        error.set(String::new());
        // Anchored on the app shell, where the dialog's signals live.
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            async move {
                let done = if is_category {
                    crate::backend::delete_category(server, channel).await
                } else {
                    crate::backend::delete_channel(server, channel).await.map(|_| ())
                };
                let list = match done {
                    Ok(()) => crate::backend::list_channels(server).await.ok(),
                    Err(_) => None,
                };
                (done, list)
            },
            move |(done, list)| {
                match done {
                    Ok(()) => {
                        if let Some(list) = list {
                            channels.set(list);
                        }
                        // A removed channel (or the channels under a removed category) leaves the permission snapshot stale.
                        crate::mentions::reload_perms(server);
                        open.set(false);
                    }
                    Err(why) => error.set(why),
                }
                busy.set(false);
            },
        );
    });
    let actions = vec![
        ui! {
            TextButton(test_id = "delete-channel-cancel", label = "Cancel", kind = ButtonKind::Secondary, on_press = close)
        },
        ui! {
            TextButton(
                test_id = "delete-channel-delete",
                label = rx!((if busy.get() { "Deleting…" } else { title }).to_string()),
                kind = ButtonKind::DestructiveConfirm,
                disabled = busy,
                on_press = delete,
            )
        },
    ];
    ui! {
        Dialog(test_id = "delete-channel", title = title, on_close = close, actions = actions) {
            text(style = DialogText()) { question }
            if !error.get().is_empty() {
                text(style = DialogError()) { move || error.get() }
            }
        }
    }
}
