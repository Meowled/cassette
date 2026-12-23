//! The "Share your screen" dialog: asked before a share starts, what resolution (720p / 1080p) and what frame rate
//! (15 / 30 / 60). Go Live starts the share with those; the browser then shows its own screen picker. Opened by the user
//! panel's share button and the voice stage's.

use runtime_core::{component, rx};

use super::user_panel::watch_screen_share;
use super::*;
use crate::choice::ChoiceChip;
use crate::dialog::{Dialog, DialogPart};
use crate::styles::ChoiceRow;
use crate::text_button::{ButtonKind, TextButton};

/// A chip per option of `choices` (its label, its test id and its value),
/// lit when it is `picked`.
fn chips(picked: Signal<u32>, choices: &[(&'static str, &'static str, u32)]) -> Vec<Element> {
    let chip = |&(label, id, value): &(&'static str, &'static str, u32)| {
        ui! {
            ChoiceChip(
                test_id = id,
                label = label,
                chosen = rx!(picked.get() == value),
                on_press = move || picked.set(value),
            )
        }
    };
    choices.iter().map(chip).collect()
}

/// `joined` is the call (its server and channel) the share goes to; `err` takes
/// why it did not start.
#[component]
pub(super) fn ShareDialog(
    open: Signal<bool>,
    joined: Signal<Option<(u32, u32)>>,
    muted: Signal<bool>,
    deafened: Signal<bool>,
    camera: Signal<bool>,
    screen_share: Signal<bool>,
    err: Signal<Option<(i64, String)>>,
) -> Element {
    // What was picked the last time.
    let (height, fps) = crate::voice_prefs::share_options();
    let height = signal(height);
    let fps = signal(fps);

    let close = move || open.set(false);
    let go_live = move || {
        close();
        let Some((_, channel)) = joined.get() else { return };
        let channel = i64::from(channel);
        crate::backend::set_screen_options(height.get(), fps.get());
        runtime_core::spawn_then_in(
            &crate::app::shell_alive(),
            crate::backend::set_voice_flags(channel, muted.get(), deafened.get(), camera.get(), true),
            move |result| match result {
                Ok(_) => {
                    screen_share.set(true);
                    err.set(None);
                    watch_screen_share(channel, screen_share, muted, deafened, camera);
                }
                Err(why) => err.set(Some((channel, why))),
            },
        );
    };

    let sizes = chips(height, &[("720p", "share-res-720", 720), ("1080p", "share-res-1080", 1080)]);
    let rates = chips(fps, &[("15 fps", "share-fps-15", 15), ("30 fps", "share-fps-30", 30), ("60 fps", "share-fps-60", 60)]);
    let actions = vec![
        ui! { TextButton(test_id = "share-cancel", label = "Cancel", kind = ButtonKind::Secondary, on_press = close) },
        ui! { TextButton(test_id = "share-go-live", label = "Go Live", on_press = go_live) },
    ];
    ui! {
        Dialog(test_id = "share-dialog", title = "Share your screen", on_close = close, actions = actions) {
            DialogPart(label = "Resolution") {
                view(style = ChoiceRow()) { sizes }
            }
            DialogPart(label = "Frame rate") {
                view(style = ChoiceRow()) { rates }
            }
        }
    }
}
