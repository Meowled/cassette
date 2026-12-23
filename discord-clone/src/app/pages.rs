//! The messages of a conversation come in pages. This says of each one whether
//! its newest page is here, and whether a page is on its way or did not come.
//! Channels and direct conversations share one id space, so both are in it.

use std::cell::Cell;
use std::collections::HashMap;

use runtime_core::{signal, Signal};

/// How a conversation's pages stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pages {
    /// Its newest page has come, so what shows is what there is.
    pub(crate) here: bool,
    /// A page was asked for and has not come yet.
    pub(crate) coming: bool,
    /// The page asked for last did not come.
    pub(crate) lost: bool,
}

impl Pages {
    /// Whether a request changes what the reader sees. A newest page that only
    /// brings a conversation up to date does not.
    fn shows(self, earlier: bool) -> bool {
        earlier || !self.here
    }

    fn asked(self, earlier: bool) -> Self {
        if self.shows(earlier) { Self { coming: true, lost: false, ..self } } else { self }
    }

    fn came(self) -> Self {
        Self { here: true, coming: false, lost: false }
    }

    fn lost(self, earlier: bool) -> Self {
        if self.shows(earlier) { Self { coming: false, lost: true, ..self } } else { self }
    }
}

type Book = Signal<HashMap<i64, Pages>>;

thread_local! {
    static BOOK: Cell<Option<Book>> = const { Cell::new(None) };
}

/// Start with nothing here (once, from `app_shell`).
pub(super) fn install() {
    BOOK.with(|b| b.set(Some(signal(HashMap::new()))));
}

fn book() -> Option<Book> {
    BOOK.with(Cell::get).filter(|b| b.is_alive())
}

fn turn(conversation: i64, to: impl FnOnce(Pages) -> Pages) {
    if let Some(book) = book() {
        book.update(|all| {
            let mut all = all.clone();
            let now = to(all.get(&conversation).copied().unwrap_or_default());
            all.insert(conversation, now);
            all
        });
    }
}

/// How the pages of `conversation` stand. Read live.
pub(crate) fn of(conversation: i64) -> Pages {
    book().and_then(|b| b.with(|all| all.get(&conversation).copied())).unwrap_or_default()
}

/// The newest page of `conversation`, or an `earlier` one, was asked for.
pub(crate) fn asked(conversation: i64, earlier: bool) {
    turn(conversation, |pages| pages.asked(earlier));
}

/// It is here.
pub(crate) fn came(conversation: i64) {
    turn(conversation, Pages::came);
}

/// It will not come.
pub(crate) fn lost(conversation: i64, earlier: bool) {
    turn(conversation, |pages| pages.lost(earlier));
}

/// The messages of `conversation` are not kept any longer.
pub(super) fn forget(conversation: i64) {
    turn(conversation, |_| Pages::default());
}

#[cfg(test)]
mod tests {
    use super::Pages;

    #[test]
    fn a_first_page_that_did_not_come_can_be_asked_for_again() {
        let lost = Pages::default().asked(false).lost(false);
        assert_eq!(lost, Pages { lost: true, ..Default::default() });
        assert_eq!(lost.asked(false), Pages { coming: true, ..Default::default() });
        assert_eq!(lost.asked(false).came(), Pages { here: true, ..Default::default() });
    }

    #[test]
    fn bringing_a_conversation_up_to_date_changes_nothing_on_the_screen() {
        let here = Pages::default().came();
        assert_eq!(here.asked(false), here);
        assert_eq!(here.lost(false), here);
        // Older messages were asked for by somebody who looks at the button.
        assert!(here.asked(true).coming);
        assert!(here.asked(true).lost(true).lost);
    }
}
