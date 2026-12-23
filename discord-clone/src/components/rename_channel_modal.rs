//! The dialog that renames a channel, a category or a group conversation.
//!
//! Its signals belong to the caller, which puts the present name in the field
//! when it opens the dialog. What the server says against a name shows under
//! the field.

use runtime_core::{component, rx, ui, Element, Signal};

use crate::dialog::{Dialog, DialogField};
use crate::icon_button::Press;
use crate::text_button::{ButtonKind, TextButton};

/// What gets another name.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Renamed {
    Channel { server: i64, id: i64 },
    Category { server: i64, id: i64 },
    Group { id: i64 },
}

/// `channels` is refreshed when the server took the name of a channel or a
/// category. A group's comes back as a `DmChanged` frame.
#[component]
pub fn RenameChannelModal(
    open: Signal<bool>,
    what: Signal<Option<Renamed>>,
    name: Signal<String>,
    busy: Signal<bool>,
    error: Signal<String>,
    channels: Signal<Vec<crate::servers::ChannelSummary>>,
) -> Element {
    let (title, label) = match what.peek() {
        Some(Renamed::Category { .. }) => ("Rename Category", "Category name"),
        Some(Renamed::Group { .. }) => ("Rename Group", "Group name"),
        _ => ("Rename Channel", "Channel name"),
    };
    let close = move || open.set(false);
    let rename = Press::from(move || {
        let typed = name.get().trim().to_string();
        let Some(what) = what.get() else { return };
        if typed.is_empty() || busy.get() {
            return;
        }
        busy.set(true);
        error.set(String::new());
        // Anchored on the app shell, where the dialog's signals live.
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            async move {
                let (server, done) = match what {
                    Renamed::Channel { server, id } => {
                        (Some(server), crate::backend::rename_channel(server, id, typed).await.map(|_| ()))
                    }
                    Renamed::Category { server, id } => {
                        (Some(server), crate::backend::rename_category(server, id, typed).await)
                    }
                    Renamed::Group { id } => (None, crate::backend::rename_group_dm(id, typed).await.map(|_| ())),
                };
                let list = match (&done, server) {
                    (Ok(()), Some(server)) => crate::backend::list_channels(server).await.ok(),
                    _ => None,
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
