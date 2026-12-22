//! The files waiting to go with the message being written: a card for each, in
//! one row over the message box. A full row scrolls sideways, so ten files take
//! no more of the conversation's height than one.

use std::rc::Rc;

use runtime_core::{component, icon, ui, Element, Signal};

use crate::icon_button::{IconButton, IconButtonSize};
use crate::styles::{StagedCard, StagedImage, StagedName, StagedPreview, StagedRemove, StagedRow};
use crate::theme;

/// One staged file: its key, its name, its type and its `data:` address.
type Staged = (i64, String, String, Rc<str>);

#[component]
pub fn StagedFiles(#[prop(required)] files: Signal<Vec<Staged>>) -> Element {
    ui! {
        if !files.get().is_empty() {
            scroll_view(horizontal = true, style = StagedRow()) {
                for file in files, key = file.0 {
                    StagedFile(file = file.clone(), files = files)
                }
            }
        }
    }
}

/// A picture shows itself; any other file shows a document icon.
#[component]
fn StagedFile(#[prop(required)] file: Staged, #[prop(required)] files: Signal<Vec<Staged>>) -> Element {
    let (key, name, _, url) = file;
    let picture = url.starts_with("data:image/").then(|| url.to_string());
    ui! {
        view(style = StagedCard(), test_id = "composer-staged") {
            view(style = StagedPreview()) {
                if let Some(src) = picture {
                    image(src = src, alt = "", style = StagedImage())
                } else {
                    icon(icons_lucide::FILE).color(|| theme::live(theme::INTERACTIVE)).size(28.0)
                }
            }
            text(style = StagedName()) { name }
            view(style = StagedRemove()) {
                IconButton(
                    test_id = "composer-unstage",
                    label = "Remove Attachment",
                    glyph = icons_lucide::X,
                    size = IconButtonSize::Small,
                    on_press = move || files.update(|staged| staged.iter().filter(|file| file.0 != key).cloned().collect()),
                )
            }
        }
    }
}
