//! Jumping to a message (from search results): open its channel, page older
//! history until the message is loaded, then scroll to it and highlight it
//! for a moment. The row of the target message binds [`row_ref`] and draws
//! the highlight while [`target`] names it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use runtime_core::{after_ms_detached, on_scope_drop, Ref, Signal, ViewHandle};

use super::message_view::LiveMsg;
use super::pages;
use crate::message_scroller::Follow;

thread_local! {
    /// The channel and the message of the jump under way.
    static TARGET: Cell<Option<(i64, i64)>> = const { Cell::new(None) };
    static ROW: Cell<Option<Ref<ViewHandle>>> = const { Cell::new(None) };
    static LIST: RefCell<Option<Follow>> = const { RefCell::new(None) };
}

/// Register the channel's message list (once, from `app_shell`). A jump ends
/// with the shell, whose list and signals it uses.
pub(super) fn install(list: Follow) {
    LIST.with(|l| *l.borrow_mut() = Some(list));
    ROW.with(|r| r.set(Some(Ref::new())));
    on_scope_drop(|| {
        TARGET.with(|t| t.set(None));
        ROW.with(|r| r.set(None));
        LIST.with(|l| *l.borrow_mut() = None);
    });
}

/// Show the newest message, wherever the reader has scrolled to.
pub(super) fn to_newest() {
    LIST.with(|l| {
        if let Some(list) = &*l.borrow() {
            list.to_newest();
        }
    });
}

/// The message being jumped to, if any.
pub(super) fn target() -> Option<i64> {
    TARGET.with(Cell::get).map(|(_, message)| message)
}

/// Another channel was opened. Whether a jump goes to it, and so finds the
/// place in it. A jump to anywhere else is over.
pub(super) fn goes_to(channel: Option<i64>) -> bool {
    let going = TARGET.with(Cell::get).is_some_and(|(to, _)| Some(to) == channel);
    if !going {
        TARGET.with(|t| t.set(None));
    }
    going
}

/// The ref the target message's row binds.
pub(super) fn row_ref() -> Ref<ViewHandle> {
    ROW.with(Cell::get).unwrap_or_default()
}

/// Scroll so the target row sits near the top. `false` while the row isn't
/// laid out yet.
fn scroll_to_target() -> bool {
    let row = row_ref().with(|h| h.absolute_frame()).flatten();
    LIST.with(|l| {
        let list = l.borrow();
        match (row, list.as_ref().and_then(|list| Some((list, list.top()?)))) {
            (Some(row), Some((list, top))) => {
                list.go_to((row.y - top - 80.0).max(0.0));
                true
            }
            _ => false,
        }
    })
}

/// What a jump needs from the app shell.
pub(super) struct Jump {
    pub(super) channel_id: i64,
    pub(super) message_id: i64,
    pub(super) live_messages: Rc<RefCell<HashMap<i64, Vec<LiveMsg>>>>,
    pub(super) live_revision: Signal<u32>,
    /// Asks for the newest page of history, or for the one before a message.
    pub(super) load: Rc<dyn Fn(Option<i64>)>,
}

impl Jump {
    /// Draw the target's row again, with the highlight and the ref or without.
    fn redraw(&self) {
        self.live_revision.set(self.live_revision.get() + 1);
    }

    fn end(&self) {
        TARGET.with(|t| t.set(None));
        self.redraw();
    }
}

/// Start jumping; the caller has already opened the channel.
pub(super) fn start(jump: Jump) {
    TARGET.with(|t| t.set(Some((jump.channel_id, jump.message_id))));
    step(Rc::new(jump), 0);
}

/// One poll: done when the message is loaded, else ask for what is missing
/// (one page at a time) and look again shortly. Gives up after ~15 s, or when
/// a page does not come.
fn step(jump: Rc<Jump>, attempt: u32) {
    if target() != Some(jump.message_id) {
        return;
    }
    let page = pages::of(jump.channel_id);
    let (loaded, oldest) = {
        let map = jump.live_messages.borrow();
        let msgs = map.get(&jump.channel_id);
        (
            msgs.is_some_and(|v| v.iter().any(|m| m.0 == jump.message_id)),
            msgs.and_then(|v| v.first().map(|m| m.0)),
        )
    };
    // Without the newest page no row shows.
    if loaded && page.here {
        jump.redraw();
        scroll_when_drawn(jump, 0);
        return;
    }
    // A page that did not come before the jump is asked for once more.
    if attempt >= 75 || (page.lost && attempt > 0) {
        jump.end();
        return;
    }
    // The first look leaves time for the channel's latest page to arrive.
    if (page.lost || attempt > 0) && !page.coming && (page.more || !page.here) {
        (jump.load)(oldest.filter(|_| page.here));
    }
    after_ms_detached(200, move || step(jump, attempt + 1));
}

fn scroll_when_drawn(jump: Rc<Jump>, attempt: u32) {
    if target() != Some(jump.message_id) {
        return;
    }
    if scroll_to_target() {
        // Fade the highlight after a moment.
        after_ms_detached(2_500, move || {
            if target() == Some(jump.message_id) {
                jump.end();
            }
        });
    } else if attempt < 20 {
        after_ms_detached(100, move || scroll_when_drawn(jump, attempt + 1));
    } else {
        jump.end();
    }
}
