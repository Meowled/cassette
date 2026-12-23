//! `gif_picker` — the composer's GIF picker card (Discord's GIF button).
//!
//! A dark rounded card the size of the emoji picker: a search field up top,
//! a two-column masonry grid of GIFs (Giphy's trending GIFs until something
//! is typed), "Load more" at the end of the grid, and the "Powered by GIPHY"
//! attribution Giphy asks for. Tapping a GIF hands it to `on_pick`; the
//! composer sends it at once.
//!
//! Results come from `discord_server::gifs::gif_search`, which talks to Giphy
//! on the server (the API key never reaches the browser) and caches answers.
//! Typing is debounced (`DEBOUNCE_MS`) and every request carries a generation
//! number, so only the newest search's answer lands; a development key's
//! 100 calls an hour is not spent one keystroke at a time.
use crate::theme;
use crate::style_helpers::{col, px, rounded};
use discord_server::gifs::{Gif, GifPage};
use icons_lucide::SEARCH;
use crate::composer_icons::gif_url;
use crate::icon_button::{Glyph, IconButton, IconButtonSize};
use runtime_core::{
    after_ms_detached, component, icon, memo, signal, ui, AlignItems, Element,
    FlexDirection, JustifyContent, ObjectFit, Overflow, Signal, StyleRules,
    TouchPhase, TouchResponse, Tokenized,
};
use std::rc::Rc;

// The emoji picker's palette, so the two cards match.

const CARD_W: f32 = 420.0;
const CARD_H: f32 = 440.0;
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const DEBOUNCE_MS: i32 = 400;

/// The card's width: a phone's window is narrower than the card.
fn card_width() -> f32 {
    crate::app::mobile::fit_width(CARD_W)
}

/// One grid column's width in a card this wide: two columns and a gap inside
/// the padding.
fn column_width(card: f32) -> f32 {
    (card - 2.0 * PAD - GAP) / 2.0
}

/// The composer's GIF button: opens and closes the picker (`on`), closing
/// `close_others`, the composer's other pickers. Shared by the channel
/// composer in `app/composer.rs` and the live DM composer in
/// `live_dm_view.rs`.
pub(crate) fn gif_button(on: Signal<bool>, close_others: Vec<Signal<bool>>) -> Element {
    ui! {
        IconButton(
            test_id = "gif-button",
            label = "GIFs",
            glyph = Glyph::Drawing(gif_url),
            size = IconButtonSize::Large,
            open = on,
            on_press = move || {
                for other in &close_others {
                    other.set(false);
                }
                on.set(!on.get());
            },
        )
    }
}

/// Split `gifs` into two columns, each GIF going to the shorter one (the
/// masonry layout), with its tile height at `col_w` wide.
fn masonry(gifs: &[Gif], col_w: f32) -> [Vec<(Gif, f32)>; 2] {
    let mut cols: [Vec<(Gif, f32)>; 2] = [Vec::new(), Vec::new()];
    let mut heights = [0.0f32; 2];
    for g in gifs {
        let h = (g.preview_height as f32 * col_w / g.preview_width.max(1) as f32).clamp(60.0, 360.0);
        let c = if heights[0] <= heights[1] { 0 } else { 1 };
        heights[c] += h + GAP;
        cols[c].push((g.clone(), h));
    }
    cols
}

/// One tile of the grid: its key, GIF and height in its column.
#[derive(Clone, PartialEq)]
struct Tile {
    key: String,
    gif: Gif,
    h: f32,
}

/// The picker's results so far, the offset of the next page, and a status
/// line ("" while results show).
#[derive(Clone, PartialEq, Default)]
struct Results {
    gifs: Vec<Gif>,
    next: Option<u32>,
    status: String,
}

/// Ask the server for `query` at `offset`; the answer replaces (offset 0) or
/// extends the results, unless a newer request (`gen`) was made meanwhile or
/// the picker (`alive`) has closed.
fn fetch(alive: &runtime_core::ScopeAlive, query: String, offset: u32, results: Signal<Results>, gen: Signal<u32>) {
    let mine = gen.get() + 1;
    gen.set(mine);
    if offset == 0 {
        results.set(Results { status: "Loading…".to_string(), ..Default::default() });
    }
    runtime_core::spawn_then_in(alive, crate::backend::gif_search(query, offset), move |answer| {
        if gen.get() != mine {
            return;
        }
        let mut r = if offset == 0 { Results::default() } else { results.get() };
        match answer {
            Ok(GifPage { gifs, next_offset }) => {
                r.gifs.extend(gifs);
                r.next = next_offset;
                r.status = if r.gifs.is_empty() { "No GIFs found".to_string() } else { String::new() };
            }
            Err(msg) => {
                r.next = None;
                r.status = msg;
            }
        }
        results.set(r);
    });
}

#[component]
pub fn GifPicker(on_pick: Option<Rc<dyn Fn(Gif)>>) -> Element {
    let query = signal(String::new());
    let results = signal(Results::default());
    let gen = signal(0u32);

    // Trending on open; a search DEBOUNCE_MS after the last keystroke.
    let alive = runtime_core::ScopeAlive::current();
    fetch(&alive, String::new(), 0, results, gen);
    let typing_alive = alive.clone();
    let on_change = move |s: String| {
        query.set(s.clone());
        let typed = gen.get() + 1;
        gen.set(typed);
        let alive = typing_alive.clone();
        after_ms_detached(DEBOUNCE_MS, move || {
            if gen.get() == typed {
                fetch(&alive, s.trim().to_string(), 0, results, gen);
            }
        });
    };

    // The grid's two masonry columns, each a keyed list, so "Load more" adds
    // tiles instead of rebuilding the ones already shown. The key is the
    // tile's place in its column plus the GIF id (Giphy can repeat an id
    // across pages).
    let card_w = card_width();
    let col_w = column_width(card_w);
    let column = move |i: usize| {
        memo(move || -> Vec<Tile> {
            masonry(&results.get().gifs, col_w)[i]
                .iter()
                .enumerate()
                .map(|(n, (gif, h))| Tile { key: format!("{n}:{}", gif.id), gif: gif.clone(), h: *h })
                .collect()
        })
    };
    let (left, right) = (column(0), column(1));
    let tile: Rc<dyn Fn(&Tile) -> Element> = {
        let on_pick = on_pick.clone();
        Rc::new(move |t: &Tile| -> Element {
            let pick = on_pick.clone();
            let gif = t.gif.clone();
            let h = t.h;
            let (src, alt) = (gif.preview_url.clone(), gif.title.clone());
            ui! {
                view(style = StyleRules {
                    width: Some(px(col_w)),
                    height: Some(px(h)),
                    background: Some(col(theme::BG_PRIMARY)),
                    overflow: Some(Overflow::Hidden),
                    ..rounded(6.0)
                }, test_id = "gif-tile") {
                    image(
                        src = src,
                        alt = alt,
                        style = StyleRules {
                            width: Some(px(col_w)),
                            height: Some(px(h)),
                            object_fit: Some(ObjectFit::Cover),
                            ..Default::default()
                        },
                    )
                }
                .on_touch(move |ev| {
                    if ev.phase == TouchPhase::Ended {
                        if let Some(p) = &pick {
                            (p)(gif.clone());
                        }
                    }
                    TouchResponse::CONSUMED
                })
            }
        })
    };
    let (tile_left, tile_right) = (tile.clone(), tile);
    let column_style = || StyleRules {
        width: Some(px(col_w)),
        flex_direction: Some(FlexDirection::Column),
        gap: Some(px(GAP)),
        ..Default::default()
    };
    let more = ui! {
        match results.get().next {
            Some(next) => {{
                let next = *next;
                ui! {
                    view(style = StyleRules {
                        height: Some(px(36.0)),
                        margin_top: Some(px(GAP)),
                        align_items: Some(AlignItems::Center),
                        justify_content: Some(JustifyContent::Center),
                        background: Some(col(theme::BG_PRIMARY)),
                        ..rounded(6.0)
                    }) {
                        text(style = StyleRules { font_size: Some(px(14.0)), color: Some(col(theme::TEXT_STRONG)), ..Default::default() }) { "Load more".to_string() }
                    }
                    .on_touch({
                        let alive = alive.clone();
                        move |ev| {
                            if ev.phase == TouchPhase::Ended {
                                fetch(&alive, query.get().trim().to_string(), next, results, gen);
                            }
                            TouchResponse::CONSUMED
                        }
                    })
                }
            }},
            None => { ui! { view {} } },
        }
    };
    let status = memo(move || results.get().status);
    let grid = ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Column),
            padding_left: Some(px(PAD)),
            padding_right: Some(px(PAD)),
            padding_bottom: Some(px(PAD)),
            ..Default::default()
        }) {
            if !status.get().is_empty() {
                view(style = StyleRules {
                    height: Some(px(200.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::Center),
                    padding_left: Some(px(24.0)),
                    padding_right: Some(px(24.0)),
                    ..Default::default()
                }) {
                    text(style = StyleRules { font_size: Some(px(14.0)), color: Some(col(theme::TEXT_MUTED)), ..Default::default() }) { move || status.get() }
                }
            }
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Row),
                align_items: Some(AlignItems::FlexStart),
                gap: Some(px(GAP)),
                ..Default::default()
            }) {
                view(style = column_style()) {
                    for t in left, key = t.key.clone() {
                        { tile_left(&t) }
                    }
                }
                view(style = column_style()) {
                    for t in right, key = t.key.clone() {
                        { tile_right(&t) }
                    }
                }
            }
            { more }
        }
    };

    ui! {
        view(style = StyleRules {
            width: Some(px(card_w)),
            height: Some(px(CARD_H)),
            overflow: Some(Overflow::Hidden),
            ..crate::style_helpers::popover_panel()
        }, test_id = "gif-picker") {
            // Search field (the emoji picker's shape).
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Row),
                align_items: Some(AlignItems::Center),
                margin_top: Some(px(PAD)),
                margin_right: Some(px(PAD)),
                margin_bottom: Some(px(PAD)),
                margin_left: Some(px(PAD)),
                gap: Some(px(8.0)),
                height: Some(px(38.0)),
                flex_shrink: Some(Tokenized::Literal(0.0)),
                ..Default::default()
            }) {
                icon(SEARCH).color(|| theme::live(theme::TEXT_MUTED)).size(16.0)
                text_input(
                    value = query,
                    on_change = on_change,
                    placeholder = "Search GIPHY",
                    test_id = "gif-search-input",
                    style = StyleRules {
                        flex_grow: Some(Tokenized::Literal(1.0)),
                        color: Some(col(theme::TEXT_STRONG)),
                        font_size: Some(px(14.0)),
                        ..crate::style_helpers::text_field_style()
                    },
                )
            }

            scroll_view(style = StyleRules {
                flex_grow: Some(Tokenized::Literal(1.0)),
                min_height: Some(px(0.0)),
                ..Default::default()
            }) {
                grid
            }

            // Giphy's required attribution.
            view(style = StyleRules {
                height: Some(px(28.0)),
                flex_shrink: Some(Tokenized::Literal(0.0)),
                align_items: Some(AlignItems::Center),
                justify_content: Some(JustifyContent::Center),
                border_top_width: Some(Tokenized::Literal(1.0)),
                border_top_color: Some(col(theme::BG_TERTIARY)),
                ..Default::default()
            }) {
                text(style = StyleRules { font_size: Some(px(11.0)), color: Some(col(theme::TEXT_MUTED)), ..Default::default() }) {
                    "Powered by GIPHY".to_string()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gif(w: u32, h: u32) -> Gif {
        Gif {
            id: format!("{w}x{h}"),
            title: String::new(),
            preview_url: String::new(),
            preview_width: w,
            preview_height: h,
            url: String::new(),
            width: w,
            height: h,
        }
    }

    #[test]
    fn masonry_fills_the_shorter_column() {
        // A tall GIF goes left; the next two both fit under it on the right.
        let col_w = column_width(CARD_W);
        let cols = masonry(&[gif(100, 300), gif(200, 100), gif(200, 100)], col_w);
        assert_eq!(cols[0].len(), 1);
        assert_eq!(cols[1].len(), 2);
        assert!((cols[1][0].1 - col_w / 2.0).abs() < 0.5);
    }
}
