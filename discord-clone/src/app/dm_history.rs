//! The messages of the direct conversations that were opened. One that is
//! opened again shows what it had while its newest messages are on their way.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use discord_server::dms::{Dm, DmMessage};
use runtime_core::{signal, Signal};

use super::{outbox, pages};
use crate::live_dm_view::LiveDmMsg;

#[derive(Clone)]
pub(crate) struct DmHistory {
    rows: Rc<RefCell<HashMap<i64, Vec<LiveDmMsg>>>>,
    /// Moves with every change of `rows`.
    revision: Signal<u32>,
}

impl DmHistory {
    pub(super) fn new() -> Self {
        Self { rows: Rc::default(), revision: signal(0) }
    }

    /// The messages of `conversation` that are here, the oldest first. Read
    /// live.
    pub(crate) fn of(&self, conversation: i64) -> Vec<LiveDmMsg> {
        self.revision.get();
        self.rows.borrow().get(&conversation).cloned().unwrap_or_default()
    }

    /// Ask for the newest messages of `conversation`.
    pub(crate) fn load(&self, conversation: i64) {
        let known = self.rows.borrow().get(&conversation).into_iter().flatten().map(|m| m.4).collect();
        self.ask(conversation, None, known);
    }

    /// Ask for what `conversation` lacks: the messages before its oldest one,
    /// or its newest if they could not be loaded.
    pub(crate) fn load_missing(&self, conversation: i64) {
        let oldest = self.rows.borrow().get(&conversation).and_then(|rows| rows.first()).map(|m| m.4);
        match oldest.filter(|_| pages::of(conversation).here) {
            Some(oldest) => self.ask(conversation, Some(oldest), Vec::new()),
            None => self.load(conversation),
        }
    }

    /// Ask for the newest page, or for the one before the message `before`. It
    /// takes the place of the `known` messages.
    fn ask(&self, conversation: i64, before: Option<i64>, known: Vec<i64>) {
        let history = self.clone();
        pages::asked(conversation, before.is_some());
        // The shell keeps the messages; what asks for them may be gone when
        // they come.
        runtime_core::spawn_then_in(
            &super::shell_alive(),
            crate::backend::list_dm_messages(conversation, before),
            move |result| match result {
                Ok((page, more)) => history.landed(conversation, page, more, &known),
                Err(e) => {
                    pages::lost(conversation, before.is_some());
                    crate::toast::failed(e);
                }
            },
        );
    }

    fn landed(&self, conversation: i64, page: Vec<DmMessage>, more: bool, known: &[i64]) {
        let me = crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst);
        for m in page.iter().filter(|m| m.author_id == me) {
            outbox::came_back(outbox::Echo {
                conversation,
                id: m.message_id,
                text: m.content.clone(),
                sticker: m.sticker.as_ref().map(|s| s.id),
                files: 0,
                at: m.created_at / 1000,
            });
        }
        let page: Vec<LiveDmMsg> = page
            .into_iter()
            .map(|m| {
                let body = crate::sticker_msgs::dm_body(m.message_id, m.sticker.as_ref(), &m.content);
                (m.author_username, body, m.created_at, m.edited_at, m.message_id)
            })
            .collect();
        let more = {
            let mut all = self.rows.borrow_mut();
            let rows = all.entry(conversation).or_default();
            let more = pages::fit(rows, pages::of(conversation), page.first().map(at), more, at);
            put(rows, page, known);
            more
        };
        pages::came(conversation, more);
        self.changed();
    }

    /// `message` came in.
    pub(crate) fn add(&self, conversation: i64, message: LiveDmMsg) {
        if push_new(self.rows.borrow_mut().entry(conversation).or_default(), message) {
            self.changed();
        }
    }

    /// Only the conversations in `list` go on. The messages of one that is gone
    /// go with it: should it come back, more may have been said in between.
    pub(super) fn keep(&self, list: &[Dm]) {
        let gone = |id: &i64| !list.iter().any(|dm| dm.channel_id == *id);
        let gone: Vec<i64> = self.rows.borrow().keys().copied().filter(gone).collect();
        for conversation in &gone {
            self.rows.borrow_mut().remove(conversation);
            pages::forget(*conversation);
        }
        if !gone.is_empty() {
            self.changed();
        }
    }

    fn changed(&self) {
        self.revision.update(|r| r + 1);
    }
}

/// A message's place in time.
fn at(message: &LiveDmMsg) -> (i64, i64) {
    (message.2, message.4)
}

/// Add `message` at the end, unless it is there: the server can tell of one
/// more than once.
fn push_new(rows: &mut Vec<LiveDmMsg>, message: LiveDmMsg) -> bool {
    let is_new = rows.iter().all(|m| m.4 != message.4);
    if is_new {
        rows.push(message);
    }
    is_new
}

/// Put `page` into `rows`, which are in order. Of the rows from its first
/// message on, the `known` ones go: it says how they are now, or that they were
/// deleted. The others came in while it was on its way and stay after it.
fn put(rows: &mut Vec<LiveDmMsg>, page: Vec<LiveDmMsg>, known: &[i64]) {
    let before = page.first().map_or(0, |first| rows.partition_point(|row| at(row) < at(first)));
    let after = rows.split_off(before);
    rows.extend(page);
    for message in after {
        if !known.contains(&message.4) {
            push_new(rows, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{push_new, put, LiveDmMsg};

    fn msg(id: i64) -> LiveDmMsg {
        ("alice".to_string(), format!("m{id}"), 1_700_000_000_000 + id, None, id)
    }

    fn ids(rows: &[LiveDmMsg]) -> Vec<i64> {
        rows.iter().map(|m| m.4).collect()
    }

    #[test]
    fn a_message_told_twice_shows_once() {
        let mut rows = vec![msg(1)];
        assert!(push_new(&mut rows, msg(2)));
        assert!(!push_new(&mut rows, msg(2)));
        assert_eq!(ids(&rows), [1, 2]);
    }

    #[test]
    fn a_page_keeps_what_came_in_while_it_was_on_its_way() {
        // 2 was deleted since; 4 and 5 came in, and the page already has 4.
        let mut rows = vec![msg(1), msg(2), msg(3), msg(4), msg(5)];
        put(&mut rows, vec![msg(1), msg(3), msg(4)], &[1, 2, 3]);
        assert_eq!(ids(&rows), [1, 3, 4, 5]);
    }

    #[test]
    fn a_page_leaves_what_is_older_than_it() {
        let mut rows = vec![msg(1), msg(2), msg(3), msg(4)];
        put(&mut rows, vec![msg(3), msg(5)], &[1, 2, 3, 4]);
        assert_eq!(ids(&rows), [1, 2, 3, 5]);
    }

    #[test]
    fn an_older_page_goes_before_what_is_here() {
        let mut rows = vec![msg(3), msg(4)];
        put(&mut rows, vec![msg(1), msg(2)], &[]);
        assert_eq!(ids(&rows), [1, 2, 3, 4]);
    }

    #[test]
    fn an_empty_conversation_stays_empty() {
        // Its one message was deleted.
        let mut rows = vec![msg(1)];
        put(&mut rows, Vec::new(), &[1]);
        assert!(rows.is_empty());
    }
}
