//! The "Add a Server" dialog: names a new server, or leads to joining one.
//!
//! Its signals belong to the caller, which resets them when it opens the
//! dialog and closes it once the server is there. What the server says about
//! the name shows under the field.

use std::rc::Rc;

use runtime_core::{component, rx, ui, Element, Signal};

use crate::dialog::{Dialog, DialogField};
use crate::icon_button::Press;
use crate::styles::{DialogAbout, DialogAside};
use crate::text_button::{ButtonKind, TextButton};

/// `on_create` gets the typed name; `on_join` opens the dialog for joining a
/// server in place of this one.
#[component]
pub fn CreateServerModal(
    open: Signal<bool>,
    name: Signal<String>,
    error: Signal<String>,
    busy: Signal<bool>,
    on_create: Option<Rc<dyn Fn(String)>>,
    #[prop(static)] on_join: Press,
) -> Element {
    let close = move || open.set(false);
    let create = Press::from(move || {
        let typed = name.get().trim().to_string();
        if typed.is_empty() || busy.get() {
            return;
        }
        busy.set(true);
        error.set(String::new());
        if let Some(on_create) = &on_create {
            on_create(typed);
        }
    });
    let submit = create.clone();
    let actions = vec![
        ui! {
            TextButton(test_id = "create-server-cancel", label = "Cancel", kind = ButtonKind::Secondary, on_press = close)
        },
        ui! {
            TextButton(
                test_id = "create-server-create",
                label = rx!((if busy.get() { "Creating…" } else { "Create" }).to_string()),
                disabled = rx!(busy.get() || name.get().trim().is_empty()),
                on_press = create,
            )
        },
    ];
    ui! {
        Dialog(
            test_id = "create-server",
            title = "Add a Server",
            about = "Your server is where you and your friends hang out.",
            on_close = close,
            actions = actions,
        ) {
            DialogField(
                test_id = "create-server-name-input",
                label = "Server name",
                value = name,
                error = error,
                on_submit = submit,
            )
            view(style = DialogAside()) {
                text(style = DialogAbout()) { "Have an invite already?" }
                TextButton(
                    test_id = "create-server-join-link",
                    label = "Join a Server",
                    kind = ButtonKind::Link,
                    on_press = move || {
                        close();
                        on_join.run();
                    },
                )
            }
        }
    }
}
