//! Reconnect detection for the live socket: a small pure tracker that
//! reports when the socket comes back up after having been up before.
//!
//! Messages posted while the live socket was down never reach an
//! already-open channel (history is only requested when a channel is
//! entered, and the reconnect snapshot carries no messages), so the app
//! refills the open channel's history at that transition.

/// Watches the live socket's open/closed transitions.
///
/// `update` is fed the current status on every socket-status change and
/// returns `true` only when the socket becomes open again AFTER having
/// been open before: the first ever open is not a reconnect (a fresh app
/// loads history when a channel is entered), and staying open is not a
/// reconnect.
pub(crate) struct ReconnectWatch {
    /// The socket has been open at least once since this tracker was made.
    seen_open: bool,
    /// The socket is open right now (the last status fed to `update`).
    was_open: bool,
}

impl ReconnectWatch {
    pub(crate) fn new() -> Self {
        Self { seen_open: false, was_open: false }
    }

    /// Feed the current socket state (`open` = the status is the Open
    /// variant). Returns `true` only on the transition back to open after
    /// the socket has been open before.
    pub(crate) fn update(&mut self, open: bool) -> bool {
        let reconnect = open && self.seen_open && !self.was_open;
        self.seen_open = self.seen_open || open;
        self.was_open = open;
        reconnect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_open_is_not_a_reconnect() {
        let mut watch = ReconnectWatch::new();
        assert!(!watch.update(true), "a fresh connect is the first open");
    }

    #[test]
    fn an_open_after_a_drop_is_a_reconnect() {
        let mut watch = ReconnectWatch::new();
        assert!(!watch.update(true));
        assert!(!watch.update(false), "the drop itself is not a reconnect");
        assert!(watch.update(true), "open again after a drop is a reconnect");
        assert!(!watch.update(true), "still open afterwards: no second reconnect");
    }

    #[test]
    fn staying_open_is_not_a_reconnect() {
        let mut watch = ReconnectWatch::new();
        assert!(!watch.update(true));
        assert!(!watch.update(true));
        assert!(!watch.update(true));
    }
}