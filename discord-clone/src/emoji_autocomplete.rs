//! `emoji_autocomplete` — `:shortcode:` completion for the message composer.
//!
//! The pure half (`shortcode_context`, `suggestions`) decides when the
//! composer text ends with an open `:shortcode` token and which emoji match
//! it; the UI half (`dropdown`) is the @-mention dropdown's machinery from
//! `app/composer.rs` (an absolutely-positioned rounded list above the
//! composer, rows keyed by their content, a shared apply on tap): at most
//! eight rows, the active server's custom emoji first and marked. Times like
//! `10:30`, a colon inside a URL, or a colon inside an inline code span or
//! fenced block open nothing.

use std::rc::Rc;

use runtime_core::{
    switch, ui, AlignItems, Element, FlexDirection, Overflow, Position, Signal, StyleRules,
    Tokenized, TouchPhase, TouchResponse,
};

use crate::backend::ServerEmoji;
use crate::style_helpers::{col, px, rounded};
use crate::theme;

/// Whether `b` may appear in a shortcode: an ASCII letter, a digit or `_`.
fn is_shortcode_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The open `:shortcode:` context at the end of the composer text: `Some`
/// with the shortcode typed so far when the text ends with a colon that
/// starts a word and is followed by at least two shortcode characters that
/// run to the end of the text, outside any code span or fence and outside
/// any URL. `None` means the suggestion list closes — a space, `a:b`,
/// `10:30`, or a colon inside a URL or code all give `None`.
pub(crate) fn shortcode_context(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    // While a context is open the shortcode run reaches the end of the text,
    // so the opening colon is the LAST colon in the text: any earlier colon
    // would carry a non-shortcode `:` inside its own run.
    let p = text.rfind(':')?;
    let after = &text[p + 1..];
    if after.len() < 2 || !after.bytes().all(|b| is_shortcode_byte(b)) {
        return None;
    }
    // Word start: `a:b` and `10:30` keep the colon inside a token.
    if p > 0 && is_shortcode_byte(bytes[p - 1]) {
        return None;
    }
    if in_code(text, p) || in_url(text, p) {
        return None;
    }
    Some(after.to_string())
}

/// Whether position `pos` (always a `:`) sits inside code: a fenced ```
/// block, or an inline span left open by a backtick before `pos`.
fn in_code(text: &str, pos: usize) -> bool {
    if inside_fence(text, pos) {
        return true;
    }
    // Inline spans: an ODD number of backticks before `pos` leaves a span
    // open, so everything after it reads as code.
    text[..pos].matches('`').count() % 2 == 1
}

/// Whether position `pos` sits inside a fenced ``` block: a line whose
/// trimmed text starts with ``` opens the fence, the next one closes it.
fn inside_fence(text: &str, pos: usize) -> bool {
    let mut open = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let end = offset + line.len();
        if line.trim_start().starts_with("```") {
            if pos >= offset && pos < end {
                // The marker line itself is fence chrome.
                return true;
            }
            open = !open;
        } else if open && pos >= offset && pos < end {
            return true;
        }
        offset = end;
    }
    false
}

/// Whether position `pos` sits inside a URL: the whitespace-delimited token
/// around it contains `://`. Catches `https://example.com/a:bc`, where the
/// word-start rule alone would let the `:` before `bc` through (`/` is a
/// non-word character).
fn in_url(text: &str, pos: usize) -> bool {
    let start = text[..pos].rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let rest = &text[start..];
    let end = rest
        .find(char::is_whitespace)
        .map_or(text.len(), |i| start + i);
    text[start..end].contains("://")
}

/// One row of the autocomplete: a built-in Unicode emoji (inserts its glyph)
/// or the active server's custom emoji (inserts its `:name:`, which the send
/// path turns into the server's `<:name:id>` token).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum EmojiSuggestion {
    BuiltIn {
        name: &'static str,
        glyph: &'static str,
    },
    Custom {
        name: String,
        id: i64,
        image: String,
    },
}

impl EmojiSuggestion {
    /// The text selecting the row inserts into the composer.
    pub(crate) fn insertion(&self) -> String {
        match self {
            Self::BuiltIn { glyph, .. } => (*glyph).to_string(),
            Self::Custom { name, .. } => format!(":{name}:"),
        }
    }

    /// The row's list key: names alone could collide between a server emoji
    /// and a built-in of the same name.
    fn key(&self) -> String {
        match self {
            Self::BuiltIn { name, .. } => format!("b:{name}"),
            Self::Custom { name, .. } => format!("c:{name}"),
        }
    }

    /// The suggestion's name — its `:shortcode:`.
    fn name(&self) -> &str {
        match self {
            Self::BuiltIn { name, .. } => name,
            Self::Custom { name, .. } => name,
        }
    }

    /// Whether the row is one of the active server's custom emoji.
    fn is_custom(&self) -> bool {
        matches!(self, Self::Custom { .. })
    }
}

/// The suggestion rows for `query`: the active server's custom emoji first
/// (the row marks them), then the built-in table, at most eight rows.
pub(crate) fn suggestions(query: &str, custom: &[ServerEmoji]) -> Vec<EmojiSuggestion> {
    const MAX_ROWS: usize = 8;
    let q = query.to_lowercase();
    let mut out: Vec<EmojiSuggestion> = Vec::new();
    for e in custom {
        if out.len() >= MAX_ROWS {
            break;
        }
        if e.name.to_lowercase().contains(&q) {
            out.push(EmojiSuggestion::Custom {
                name: e.name.clone(),
                id: e.id,
                image: e.image.clone(),
            });
        }
    }
    for e in crate::emoji_data::all_emojis() {
        if out.len() >= MAX_ROWS {
            break;
        }
        if crate::emoji_data::matches(&q, e) {
            out.push(EmojiSuggestion::BuiltIn {
                name: e.name,
                glyph: e.glyph,
            });
        }
    }
    out
}

/// The suggestion popup: the @-mention dropdown's machinery — an absolutely
/// positioned rounded list above the composer, rows keyed by their content,
/// the shared `apply` closure on tap — switched on query + highlight + list
/// so every rebuild reads current state (the switch-key rule).
pub(crate) fn dropdown(
    query: Signal<String>,
    hi: Signal<i64>,
    sugg: Signal<Vec<EmojiSuggestion>>,
    apply: Rc<dyn Fn(String)>,
) -> Element {
    switch(
        move || (query.get(), hi.get(), sugg.get()),
        move |key: &(String, i64, Vec<EmojiSuggestion>)| {
            let (q, h, list) = key;
            if q.is_empty() {
                return ui! {
                    view(style = StyleRules { height: Some(px(0.0)), ..Default::default() }) {}
                };
            }
            let apply_touch = apply.clone();
            ui! {
                view(style = StyleRules {
                    position: Some(Position::Absolute),
                    left: Some(px(16.0)),
                    right: Some(px(16.0)),
                    bottom: Some(px(60.0)),
                    max_height: Some(px(290.0)),
                    background: Some(col(theme::BG_SECONDARY)),
                    overflow: Some(Overflow::Hidden),
                    ..rounded(8.0)
                }) {
                    for (i, sug) in list.iter().enumerate(), key = sug.key() {
                        { row(i as i64, *h, sug.clone(), apply_touch.clone()) }
                    }
                }
            }
        },
    )
}

/// One row: the emoji (glyph, or the server's image for a custom one), its
/// `:name:`, and a "server" mark on custom emoji. Highlighted when `h`
/// matches; tapping applies the suggestion through the shared closure.
fn row(i: i64, h: i64, sug: EmojiSuggestion, apply_touch: Rc<dyn Fn(String)>) -> Element {
    let on = i == h;
    let insert = sug.insertion();
    let lead: Element = match &sug {
        EmojiSuggestion::BuiltIn { glyph, .. } => ui! {
            text(style = StyleRules { font_size: Some(px(16.0)), ..Default::default() }) { (*glyph).to_string() }
        },
        EmojiSuggestion::Custom { id, name, .. } => {
            crate::custom_emoji::emoji_view(*id, name, 20.0)
        }
    };
    let name_text = format!(":{}:", sug.name());
    ui! {
        view(style = StyleRules {
            height: Some(px(34.0)),
            padding_left: Some(px(14.0)),
            padding_right: Some(px(14.0)),
            background: Some(col(if on { theme::BG_SELECTED } else { "transparent" })),
            flex_direction: Some(FlexDirection::Row),
            align_items: Some(AlignItems::Center),
            gap: Some(px(8.0)),
            ..Default::default()
        }) {
            { lead }
            text(style = StyleRules {
                font_size: Some(px(14.0)),
                color: Some(col(if on { theme::TEXT_STRONG } else { theme::TEXT_NORMAL })),
                ..Default::default()
            }) { name_text }
            view(style = StyleRules { flex_grow: Some(Tokenized::Literal(1.0)), ..Default::default() }) {}
            if sug.is_custom() {
                text(style = StyleRules {
                    font_size: Some(px(12.0)),
                    color: Some(col(theme::TEXT_MUTED)),
                    ..Default::default()
                }) { "server".to_string() }
            }
        }
        .on_touch(move |ev| {
            if ev.phase == TouchPhase::Ended {
                (apply_touch)(insert.clone());
            }
            TouchResponse::CONSUMED
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_custom_first_and_capped() {
        let custom = vec![
            ServerEmoji {
                id: 1,
                server_id: 1,
                name: "partyparrot".into(),
                image: "/media/1.png".into(),
            },
            ServerEmoji {
                id: 2,
                server_id: 1,
                name: "SMILE_custom".into(),
                image: "/media/2.png".into(),
            },
        ];
        // Custom matches come first, case-insensitively, and are marked.
        let got = suggestions("sm", &custom);
        assert!(
            matches!(got[0], EmojiSuggestion::Custom { .. }),
            "custom first"
        );
        assert_eq!(got[0].name(), "SMILE_custom");
        assert!(got
            .iter()
            .all(|s| s.is_custom() || matches!(s, EmojiSuggestion::BuiltIn { .. })));
        // Never more than eight rows, whatever matches.
        assert!(got.len() <= 8);
        assert!(suggestions("e", &custom).len() <= 8);
        // Insertion text: a custom row keeps `:name:`, a built-in is the glyph.
        let custom_row = EmojiSuggestion::Custom {
            name: "x".into(),
            id: 1,
            image: String::new(),
        };
        assert_eq!(custom_row.insertion(), ":x:");
        let grin = suggestions("grinning", &[])
            .into_iter()
            .find(|s| matches!(s, EmojiSuggestion::BuiltIn { name, .. } if *name == "grinning"))
            .expect("grinning is in the built-in table");
        assert_eq!(grin.insertion(), "😀");
    }
}
