//! Half-written messages. Each conversation has its own: what was typed, the
//! message it answers and the files waiting to go with it. Opening another
//! conversation puts this one's away and brings that one's back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use runtime_core::Signal;

use crate::staged_files::StagedFile;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Draft {
    pub(crate) text: String,
    /// The message this one answers: its id, and what the bar over the message
    /// box says of it (author, snippet).
    pub(crate) reply: Option<(i64, (String, String))>,
    pub(crate) files: Vec<StagedFile>,
}

thread_local! {
    static DRAFTS: RefCell<HashMap<i64, Draft>> = RefCell::default();
}

/// Start without drafts (once, from `app_shell`: someone else may have signed
/// in).
pub(super) fn install() {
    DRAFTS.with(|d| d.borrow_mut().clear());
}

fn put_away(conversation: i64, draft: Draft) {
    DRAFTS.with(|d| {
        let mut drafts = d.borrow_mut();
        if draft == Draft::default() {
            drafts.remove(&conversation);
        } else {
            drafts.insert(conversation, draft);
        }
    });
}

fn bring_back(conversation: i64) -> Draft {
    DRAFTS.with(|d| d.borrow().get(&conversation).cloned()).unwrap_or_default()
}

/// Let a message box hold the draft of the conversation in `open`. `read` is
/// what the box holds now, and `show` fills it.
pub(crate) fn keep(open: Signal<Option<i64>>, read: impl Fn() -> Draft + 'static, show: impl Fn(Draft) + 'static) {
    // The conversation whose draft is in the box.
    let in_box: Rc<Cell<Option<i64>>> = Rc::default();
    {
        let in_box = in_box.clone();
        runtime_core::effect!({
            let draft = read();
            if let Some(conversation) = in_box.get() {
                put_away(conversation, draft);
            }
        });
    }
    runtime_core::effect!({
        let now = open.get();
        if in_box.replace(now) != now {
            show(now.map(bring_back).unwrap_or_default());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Draft {
        Draft { text: text.to_string(), ..Default::default() }
    }

    #[test]
    fn a_conversation_gets_its_own_draft_back() {
        install();
        put_away(1, typed("for one"));
        put_away(2, Draft { reply: Some((9, ("amy".into(), "hi".into()))), ..typed("for two") });
        assert_eq!(bring_back(1), typed("for one"));
        assert_eq!(bring_back(2).reply.map(|(id, _)| id), Some(9));
        assert_eq!(bring_back(3), Draft::default());
    }

    #[test]
    fn a_sent_draft_is_gone() {
        install();
        put_away(1, typed("sent"));
        put_away(1, Draft::default());
        assert_eq!(bring_back(1), Draft::default());
    }
}
