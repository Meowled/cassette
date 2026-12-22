//! A conversation's scroll view. It opens at the newest message and stays
//! there until the reader scrolls up.
//!
//! The list keeps to its end whatever changes its height (a page of history, a
//! new message, a picture that loads) or the height of the window onto it (the
//! reply bar, a longer draft, a phone's pane opening). A reader who scrolls up
//! stays where they are until they come back down, press "Jump to bottom",
//! send something or open another conversation.

use std::cell::Cell;
use std::rc::Rc;

use runtime_core::{
    after_ms_detached, component, on_scope_drop, signal, ui, Element, FlexDirection, Overflow,
    Position, Ref, ScrollViewHandle, Signal, StyleRules, Tokenized, ViewHandle,
};

use crate::jump_to_bottom_button::JumpToBottomButton;

/// How far above its end a list still counts as being there.
const NEAR_END_PX: f32 = 48.0;

/// Further down than any list reaches: the scroll view stops at its end.
const END: f32 = 1_000_000.0;

/// Where a list stands: its scroll offset, its own height and the height of
/// the window onto it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Place {
    offset: f32,
    list: f32,
    window: f32,
}

impl Place {
    fn at_end(self) -> bool {
        self.offset + self.window >= self.list - NEAR_END_PX
    }

    /// Whether the reader scrolled up from `before`. A list or a window that
    /// changes size moves the offset too, so a move counts as the reader's
    /// only when both kept their size.
    fn read_up_from(self, before: Place) -> bool {
        self.offset < before.offset && self.list == before.list && self.window == before.window
    }
}

/// Keeps one [`MessageScroller`] at its newest message. It outlives the scroll
/// view, so a conversation that is drawn again keeps the reader's place.
#[derive(Clone)]
pub struct Follow {
    scroll: Ref<ScrollViewHandle>,
    list: Ref<ViewHandle>,
    window: Ref<ViewHandle>,
    /// The reader has scrolled up, away from the newest message.
    away: Signal<bool>,
    place: Rc<Cell<Place>>,
    /// The scroll view was just mounted, so it stands at its top.
    mounted: Rc<Cell<bool>>,
}

impl Follow {
    pub fn new() -> Self {
        Self {
            scroll: Ref::new(),
            list: Ref::new(),
            window: Ref::new(),
            away: signal(false),
            place: Rc::default(),
            mounted: Rc::default(),
        }
    }

    /// Scroll to the newest message and stay there.
    pub fn to_newest(&self) {
        self.away.set(false);
        self.scroll.with(|s| s.scroll_to(0.0, END));
        let now = self.place_at(0.0);
        self.place.set(Place { offset: (now.list - now.window).max(0.0), ..now });
    }

    /// Another conversation takes the list's place: it opens at its newest
    /// message, once its rows are in.
    pub fn open_at_newest(&self) {
        self.away.set(false);
        let follow = self.clone();
        after_ms_detached(0, move || follow.to_newest());
    }

    /// Scroll to `offset` and stay there, unless that is the end.
    pub fn go_to(&self, offset: f32) {
        self.scroll.with(|s| s.scroll_to(0.0, offset));
        let now = self.place_at(offset);
        self.place.set(now);
        self.away.set(!now.at_end());
    }

    /// The window `y` of the list's first row, `None` before it is laid out.
    pub fn top(&self) -> Option<f32> {
        self.list.with(|v| v.absolute_frame()).flatten().map(|r| r.y)
    }

    fn place_at(&self, offset: f32) -> Place {
        let height = |view: Ref<ViewHandle>| view.with(|v| v.absolute_frame()).flatten().map_or(0.0, |r| r.height);
        Place { offset, list: height(self.list), window: height(self.window) }
    }

    fn scrolled(&self, offset: f32) {
        let now = self.place_at(offset);
        let before = self.place.replace(now);
        if now.at_end() {
            self.away.set(false);
        } else if now.read_up_from(before) {
            self.away.set(true);
        }
    }

    fn resized(&self) {
        let mounted = self.mounted.replace(false);
        if !self.away.get() {
            self.to_newest();
            return;
        }
        let now = self.place_at(self.place.get().offset);
        self.place.set(now);
        if mounted {
            self.scroll.with(|s| s.scroll_to(0.0, now.offset));
        }
    }

    /// Hold the list in place whenever `view` changes size.
    fn watch(&self, view: &ViewHandle) {
        self.mounted.set(true);
        let follow = self.clone();
        let sizes = view.on_layout(move |_, _| follow.resized());
        on_scope_drop(move || drop(sizes));
    }
}

/// A scroll view holding a conversation's messages (`children`), kept in place
/// by `follow`, with the "Jump to bottom" pill over its corner while the reader
/// is away from the newest message.
#[component]
pub fn MessageScroller(
    #[prop(static)] test_id: &'static str,
    #[prop(required)] follow: Follow,
    children: Vec<Element>,
) -> Element {
    let jump = {
        let follow = follow.clone();
        JumpToBottomButton(follow.away, Rc::new(move || follow.to_newest()))
    };
    let (on_scroll, list, window) = (follow.clone(), follow.clone(), follow.clone());
    ui! {
        view(style = StyleRules {
            position: Some(Position::Relative),
            flex_grow: Some(Tokenized::Literal(1.0)),
            overflow: Some(Overflow::Hidden),
            ..Default::default()
        }) {
            scroll_view(style = StyleRules {
                flex_grow: Some(Tokenized::Literal(1.0)),
                ..Default::default()
            }, test_id = test_id) {
                // Sizes to its rows, so its height is all there is to scroll.
                view(style = StyleRules {
                    flex_direction: Some(FlexDirection::Column),
                    ..Default::default()
                }) { children }
                    .bind(follow.list)
                    .on_mount(move |view| list.watch(view))
            }
                .bind(follow.scroll)
                .on_scroll(move |_x, y| on_scroll.scrolled(y))
            jump
        }
            .bind(follow.window)
            .on_mount(move |view| window.watch(view))
    }
}

#[cfg(test)]
mod tests {
    use super::Place;

    const END: Place = Place { offset: 1200.0, list: 2000.0, window: 800.0 };

    #[test]
    fn a_list_shorter_than_its_window_is_at_its_end() {
        assert!(Place { offset: 0.0, list: 300.0, window: 800.0 }.at_end());
    }

    #[test]
    fn a_line_or_two_above_the_end_still_counts_as_the_end() {
        assert!(END.at_end());
        assert!(Place { offset: 1160.0, ..END }.at_end());
        assert!(!Place { offset: 1100.0, ..END }.at_end());
    }

    #[test]
    fn a_reader_who_scrolls_up_moves_the_list_at_the_same_sizes() {
        assert!(Place { offset: 900.0, ..END }.read_up_from(END));
        assert!(!Place { offset: 1300.0, ..END }.read_up_from(END));
    }

    #[test]
    fn an_offset_that_moves_with_the_sizes_is_not_the_reader() {
        // Another channel, with less to show.
        assert!(!Place { offset: 0.0, list: 500.0, window: 800.0 }.read_up_from(END));
        // The reply bar closed, so the window is taller.
        assert!(!Place { offset: 1160.0, window: 840.0, ..END }.read_up_from(END));
    }
}
