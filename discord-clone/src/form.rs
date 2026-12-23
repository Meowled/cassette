//! A form on a settings page: it is sent once at a time, and says what came of
//! it.

use std::future::Future;

use runtime_core::{component, rx, signal, ui, Element, Signal};

use crate::icon_button::Press;
use crate::styles::{FormFootBox, FormNote, FormNoteTone};
use crate::text_button::TextButton;

#[derive(Clone, Copy)]
pub(crate) struct Form {
    /// It was sent, and the answer is on its way.
    pub(crate) busy: Signal<bool>,
    /// Why the last try failed.
    pub(crate) error: Signal<String>,
}

impl Form {
    pub(crate) fn new() -> Self {
        Form { busy: signal(false), error: signal(String::new()) }
    }

    /// Wait for `sent`. A toast says `done` when it worked, and `then` runs
    /// while the page is still open; the form says why it did not.
    pub(crate) fn send(
        self,
        sent: impl Future<Output = Result<(), String>> + 'static,
        done: &'static str,
        then: impl FnOnce() + 'static,
    ) {
        if self.busy.get() {
            return;
        }
        self.busy.set(true);
        self.error.set(String::new());
        runtime_core::spawn_then_in(&crate::app::shell_alive(), sent, move |answer| {
            // The page may be closed by now.
            let open = self.busy.is_alive();
            if open {
                self.busy.set(false);
            }
            match answer {
                Ok(()) => {
                    crate::toast::done(done);
                    if open {
                        then();
                    }
                }
                Err(why) if open => self.error.set(why),
                Err(why) => crate::toast::failed(why),
            }
        });
    }
}

/// What stands under a form's fields: why the last try failed, or else a
/// `hint`, and the button that sends it once it is `ready`.
#[component]
pub(crate) fn FormFoot(
    #[prop(static)] test_id: &'static str,
    #[prop(required)] form: Form,
    #[prop(static)] hint: &'static str,
    #[prop(static)] label: &'static str,
    ready: bool,
    #[prop(static)] on_press: Press,
) -> Element {
    let Form { busy, error } = form;
    let tone = rx!(if error.get().is_empty() { FormNoteTone::Hint } else { FormNoteTone::Error });
    ui! {
        view(style = FormFootBox()) {
            text(style = FormNote().tone(tone)) {
                move || Some(error.get()).filter(|why| !why.is_empty()).unwrap_or_else(|| hint.to_string())
            }
            TextButton(
                test_id = test_id,
                label = rx!(if busy.get() { "Saving…" } else { label }.to_string()),
                disabled = rx!(busy.get() || !ready.get()),
                on_press = on_press,
            )
        }
    }
}
