// Line-splitting tests for the plain message renderer. Included by both
// `app::message_view` and the crate-root `message_view` test module, so the
// same tests run under both module paths.
use crate::app::message_view::plain_line_min_height;
use crate::app::message_view::plain_render_lines;
use crate::app::message_view::BLANK_LINE_HEIGHT_PX;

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

#[test]
fn blank_middle_line_keeps_one_line_height() {
    // QA check 2: "a", blank, "b" rendered the blank middle row at height 0,
    // so the message looked identical to a two-line one. The blank middle
    // line must keep one line of height; the lines around it keep their
    // natural text height (no min-height override).
    let lines = plain_render_lines("a\n\nb");
    assert_eq!(lines, vec!["a", "", "b"]);
    assert_eq!(plain_line_min_height(&lines[1]), Some(BLANK_LINE_HEIGHT_PX));
    assert_eq!(plain_line_min_height(&lines[0]), None);
    assert_eq!(plain_line_min_height(&lines[2]), None);
    assert!(BLANK_LINE_HEIGHT_PX > 0.0);
}
