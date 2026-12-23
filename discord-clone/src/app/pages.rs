//! The messages of a conversation come in pages. This says of each one whether
//! its newest page is here, whether it has older messages than that, and
//! whether a page is on its way or did not come. Channels and direct
//! conversations share one id space, so both are in it.

use std::cell::Cell;
use std::collections::HashMap;

use runtime_core::{signal, Signal};

/// How a conversation's pages stand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pages {
    /// Its newest page has come, so what shows is what there is.
    pub(crate) here: bool,
    /// It has older messages than the ones here.
    pub(crate) more: bool,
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

    fn came(self, more: bool) -> Self {
        Self { here: true, more, coming: false, lost: false }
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

/// A page of `conversation` came. [`fit`] says whether there are `more`.
pub(crate) fn came(conversation: i64, more: bool) {
    turn(conversation, |pages| pages.came(more));
}

/// It will not come.
pub(crate) fn lost(conversation: i64, earlier: bool) {
    turn(conversation, |pages| pages.lost(earlier));
}

/// There was no connection for a while, so any conversation may lack messages.
/// The `open` ones are brought up to date at once. The others start over when
/// they are opened.
pub(super) fn start_over(open: &[Option<i64>]) {
    if let Some(book) = book() {
        book.update(|all| all.iter().filter(|(id, _)| open.contains(&Some(**id))).map(|(id, pages)| (*id, *pages)).collect());
    }
}

/// The messages of `conversation` are not kept any longer.
pub(super) fn forget(conversation: i64) {
    turn(conversation, |_| Pages::default());
}

/// Prepare the `rows` of a conversation, oldest first, for a page that begins
/// with `first`. Rows from before the page stay if it goes on from them. If
/// not, messages are missing in between, so those rows go: they come back as
/// earlier messages. They also go if the server has nothing older than the
/// page. Answers whether the conversation has more messages than it then has
/// here, where `more` is what the server says of the page. `at` is a row's
/// place in time.
pub(crate) fn fit<T>(rows: &mut Vec<T>, now: Pages, first: Option<(i64, i64)>, more: bool, at: impl Fn(&T) -> (i64, i64)) -> bool {
    let before = first.map_or(0, |first| rows.partition_point(|row| at(row) < first));
    if more && now.here && before > 0 && rows.get(before).map(&at) == first {
        return now.more;
    }
    rows.drain(..before);
    more
}

#[cfg(test)]
mod tests {
    use super::{fit, Pages};

    const HERE: Pages = Pages { here: true, more: false, coming: false, lost: false };

    /// What stays of the messages `rows` when a page from `first` on comes.
    fn after(rows: &[i64], now: Pages, first: i64, more: bool) -> (Vec<i64>, bool) {
        let mut rows = rows.to_vec();
        let more = fit(&mut rows, now, Some((first, first)), more, |id| (*id, *id));
        (rows, more)
    }

    #[test]
    fn a_page_that_goes_on_from_the_messages_here_keeps_them() {
        assert_eq!(after(&[1, 2, 3, 4], HERE, 3, true), (vec![1, 2, 3, 4], false));
        assert_eq!(after(&[1, 2, 3, 4], Pages { more: true, ..HERE }, 3, true), (vec![1, 2, 3, 4], true));
    }

    #[test]
    fn a_page_with_messages_missing_before_it_starts_over() {
        assert_eq!(after(&[1, 2, 3], HERE, 9, true), (vec![], true));
        // What came in live before the newest page did is no beginning either.
        assert_eq!(after(&[7, 8, 9], Pages::default(), 8, true), (vec![8, 9], true));
    }

    #[test]
    fn nothing_stays_before_the_first_page() {
        // 1 and 2 were deleted while there was no connection.
        assert_eq!(after(&[1, 2, 3, 4], HERE, 3, false), (vec![3, 4], false));
    }

    #[test]
    fn earlier_messages_go_before_the_ones_here() {
        assert_eq!(after(&[7, 8, 9], Pages { more: true, ..HERE }, 4, true), (vec![7, 8, 9], true));
        assert_eq!(after(&[7, 8, 9], Pages { more: true, ..HERE }, 1, false), (vec![7, 8, 9], false));
    }

    #[test]
    fn a_first_page_that_did_not_come_can_be_asked_for_again() {
        let lost = Pages::default().asked(false).lost(false);
        assert_eq!(lost, Pages { lost: true, ..Default::default() });
        assert_eq!(lost.asked(false), Pages { coming: true, ..Default::default() });
        assert_eq!(lost.asked(false).came(false), HERE);
    }

    #[test]
    fn bringing_a_conversation_up_to_date_changes_nothing_on_the_screen() {
        assert_eq!(HERE.asked(false), HERE);
        assert_eq!(HERE.lost(false), HERE);
        // Older messages were asked for by somebody who looks at the button.
        assert!(HERE.asked(true).coming);
        assert!(HERE.asked(true).lost(true).lost);
    }
}
