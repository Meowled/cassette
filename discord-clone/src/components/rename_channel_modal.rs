//! The dialog that renames a channel or a category.
//!
//! Its signals belong to the caller, which puts the present name in the field
//! when it opens the dialog. What the server says against a name shows under
//! the field.

use runtime_core::{component, rx, ui, Element, Signal};

use crate::dialog::{Dialog, DialogField};
use crate::icon_button::Press;
use crate::text_button::{ButtonKind, TextButton};

/// `channel_id` is the channel, or with `is_category` the category.
/// `channels` is refreshed when the server took the name.
#[component]
pub fn RenameChannelModal(
    open: Signal<bool>,
    server_id: Signal<Option<i64>>,
    channel_id: Signal<Option<i64>>,
    is_category: Signal<bool>,
    name: Signal<String>,
    busy: Signal<bool>,
    error: Signal<String>,
    channels: Signal<Vec<crate::servers::ChannelSummary>>,
) -> Element {
    let (title, label) = if is_category.peek() {
        ("Rename Category", "Category name")
    } else {
        ("Rename Channel", "Channel name")
    };
    let close = move || open.set(false);
    let rename = Press::from(move || {
        let typed = name.get().trim().to_string();
        let (Some(server), Some(channel)) = (server_id.get(), channel_id.get()) else { return };
        if typed.is_empty() || busy.get() {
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
                    crate::backend::rename_category(server, channel, typed).await
                } else {
                    crate::backend::rename_channel(server, channel, typed).await.map(|_| ())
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
                        open.set(false);
                    }
                    Err(why) => error.set(why),
                }
                busy.set(false);
            },
        );
    });
    let submit = rename.clone();
    let actions = vec![
        ui! {
            TextButton(test_id = "rename-channel-cancel", label = "Cancel", kind = ButtonKind::Secondary, on_press = close)
        },
        ui! {
            TextButton(
                test_id = "rename-channel-rename",
                label = rx!((if busy.get() { "Renaming…" } else { "Rename" }).to_string()),
                disabled = rx!(busy.get() || name.get().trim().is_empty()),
                on_press = rename,
            )
        },
    ];
    ui! {
        Dialog(test_id = "rename-channel", title = title, on_close = close, actions = actions) {
            DialogField(
                test_id = "rename-channel-name-input",
                label = label,
                value = name,
                error = error,
                on_submit = submit,
            )
        }
    }
}
