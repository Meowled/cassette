// Line-splitting tests for the plain message renderer. Included by both
// `app::message_view` and the crate-root `message_view` test module, so the
// same tests run under both module paths.
use crate::app::message_view::plain_render_lines;

#[test]
fn single_line_unchanged() {
    assert_eq!(plain_render_lines("first line"), vec!["first line"]);
}

#[test]
fn two_lines_render_on_separate_lines() {
    assert_eq!(plain_render_lines("first line\nsecond line"), vec!["first line", "second line"]);
}

#[test]
fn blank_line_between_stays_blank() {
    assert_eq!(plain_render_lines("a\n\nb"), vec!["a", "", "b"]);
}

#[test]
fn trailing_newline_trimmed() {
    assert_eq!(plain_render_lines("first line\nsecond line\n"), vec!["first line", "second line"]);
    assert_eq!(plain_render_lines("\n\nfirst line\n\n"), vec!["first line"]);
}

#[test]
fn crlf_counts_as_one_break() {
    assert_eq!(plain_render_lines("first line\r\nsecond line\r\n"), vec!["first line", "second line"]);
}
