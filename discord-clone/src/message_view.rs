//! Crate-root mirror of `app::message_view` for tests only: it hosts the
//! plain-line renderer tests under the `message_view::` module path as well,
//! so they can be addressed both as `message_view::plain_line_tests::…` and
//! as `app::message_view::plain_line_tests::…`. The app itself renders
//! through `crate::app::message_view`.
#[cfg(test)]
#[path = "app/plain_line_tests.rs"]
mod plain_line_tests;
