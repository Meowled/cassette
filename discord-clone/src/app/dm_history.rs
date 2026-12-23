//! The messages of the direct conversations that were opened. One that is
//! opened again shows what it had while its newest messages are on their way.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use discord_server::dms::DmMessage;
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
        let known: Vec<i64> = self.rows.borrow().get(&conversation).into_iter().flatten().map(|m| m.4).collect();
        let history = self.clone();
        pages::asked(conversation, false);
        // The shell keeps the messages; what asks for them may be gone when
        // they come.
        runtime_core::spawn_then_in(
            &super::shell_alive(),
            crate::backend::list_dm_messages(conversation, None),
            move |result| match result {
                Ok(page) => history.landed(conversation, page, &known),
                Err(e) => {
                    pages::lost(conversation, false);
                    crate::toast::failed(e);
                }
            },
        );
    }

    /// `page` takes the place of the `known` messages.
    fn landed(&self, conversation: i64, page: Vec<DmMessage>, known: &[i64]) {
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
        let page = page
            .into_iter()
            .map(|m| {
                let body = crate::sticker_msgs::dm_body(m.message_id, m.sticker.as_ref(), &m.content);
                (m.author_username, body, m.created_at, m.edited_at, m.message_id)
            })
            .collect();
        replace(self.rows.borrow_mut().entry(conversation).or_default(), page, known);
        pages::came(conversation, false);
        self.changed();
    }

    /// `message` came in.
    pub(crate) fn add(&self, conversation: i64, message: LiveDmMsg) {
        if push_new(self.rows.borrow_mut().entry(conversation).or_default(), message) {
            self.changed();
        }
    }

    /// The conversation is gone.
    pub(crate) fn forget(&self, conversation: i64) {
        self.rows.borrow_mut().remove(&conversation);
        pages::forget(conversation);
        self.changed();
    }

    fn changed(&self) {
        self.revision.update(|r| r + 1);
    }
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

/// Put `page` in the place of the `known` rows. The others came in while it was
/// on its way, so they stay after it.
fn replace(rows: &mut Vec<LiveDmMsg>, page: Vec<LiveDmMsg>, known: &[i64]) {
    for message in std::mem::replace(rows, page) {
        if !known.contains(&message.4) {
            push_new(rows, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{push_new, replace, LiveDmMsg};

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
        replace(&mut rows, vec![msg(1), msg(3), msg(4)], &[1, 2, 3]);
        assert_eq!(ids(&rows), [1, 3, 4, 5]);
    }
}
