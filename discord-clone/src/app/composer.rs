//! `app_shell` section, split out of `app.rs`. Reads the shared state
//! through `ShellState`; returns the elements the final layout places.

use super::*;
use super::completions::{CompletionList, Completions};
use crate::gif_picker::{GifPicker, gif_button};
use crate::icon_button::{Glyph, IconButton, IconButtonSize};
use crate::staged_files::StagedFiles;
use crate::sticker_picker::{StickerPicker, StickerButton};

/// The composer text area's starting field height (px) — the height the
/// single-line input used, so the bar's proportions do not change.
const COMPOSER_MIN_HEIGHT: f32 = 40.0;
/// The height of a line in the composer, and the space over and under the text
/// that puts one line in the middle of the starting height.
const COMPOSER_LINE: f32 = 22.0;
const COMPOSER_PAD_Y: f32 = (COMPOSER_MIN_HEIGHT - COMPOSER_LINE) / 2.0;
/// The composer text area grows with the content up to this many lines of
/// text, then scrolls inside itself.
const COMPOSER_MAX_ROWS: u32 = 8;

/// What an Enter-family key press does in the composer. The decision is a
/// pure function of the key event so it is unit-testable without a DOM.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum EnterAction {
    /// Plain Enter: send the message and swallow the key.
    Send,
    /// A modified Enter (Shift/Alt/Ctrl/Meta): do not send. The platform
    /// default runs, which in the composer's text area inserts a newline
    /// (Shift+Enter, Alt+Enter); Ctrl/Cmd+Enter types nothing.
    Newline,
    /// Not an Enter press the composer decides: another key, or Enter while
    /// an IME composition is open (the composition owns it).
    Other,
}

/// Decide what an Enter-family key press does. Pure: the caller maps the
/// outcome to a `KeyOutcome`.
pub(crate) fn enter_action(ev: &KeyEvent) -> EnterAction {
    if ev.key != "Enter" {
        return EnterAction::Other;
    }
    // An open IME composition owns Enter: it confirms the conversion.
    if ev.composing {
        return EnterAction::Other;
    }
    if ev.shift || ev.alt || ev.ctrl || ev.meta {
        EnterAction::Newline
    } else {
        EnterAction::Send
    }
}

pub(super) struct ComposerParts {
    pub(super) composer_area: Element,
}

/// One rounded bar holds the whole composer row: the '+' attach icon on the
/// left, the borderless text input filling the middle, and the GIF and emoji
/// icon buttons inside on the right (Discord's composer). `COMPOSER` (theme's
/// BG_INPUT, #383a40) is the bar's fill, 48px tall, 8px corners; the input
/// itself is transparent so the bar reads as one surface. With the 8px gap
/// under it, its top lines up with the user panel's (a 56px band) and its
/// rounded bottom stays clear of the window edge.
fn composer_bar() -> StyleRules {
    StyleRules {
        // Holds the "no permission" cover (see `build`).
        position: Some(Position::Relative),
        min_height: Some(px(48.0)),
        margin_bottom: Some(px(8.0)),
        flex_shrink: Some(grow(0.0)),
        padding_left: Some(px(4.0)),
        padding_right: Some(px(4.0)),
        background: Some(col(COMPOSER)),
        gap: Some(px(8.0)),
        flex_direction: Some(FlexDirection::Row),
        align_items: Some(AlignItems::Center),
        ..rounded(8.0)
    }
}

pub(super) fn build(s: &ShellState) -> ComposerParts {
    let ShellState { active_live_channel, attach_busy, attach_error, attach_next_key, composer, emoji_open, gif_open, live_channels, loaded, pending_attachment, reply_ctx, reply_target, .. } = s.clone();
    // --- composer --------------------------------------------------------
    // The composer input is a real multi-line text area: it fills the middle
    // of the bar, transparent so the bar's own background reads as one
    // surface, starts at the bar's 40px field height, and grows with the
    // content up to `COMPOSER_MAX_ROWS` lines before it starts to scroll.
    // Its icon buttons (the '+' and the pickers) sit inside the bar too.

    // What the message box holds.
    let in_box = move || drafts::Draft {
        text: composer.get(),
        reply: reply_target.get().zip(reply_ctx.get()),
        files: pending_attachment.get(),
    };
    // Whatever is sent answers the message named over the box, once.
    let take_reply = move || {
        let reply = reply_target.get().zip(reply_ctx.get());
        reply_target.set(None);
        reply_ctx.set(None);
        reply
    };

    // One send action, fired by the Enter key on the composer (Discord has no
    // visible Send button — Enter is the only submit affordance). The outbox
    // shows the message until the server's copy of it arrives.
    let do_send = move || {
        let Some(channel) = active_live_channel.get() else { return };
        let draft = in_box();
        // A message carries text or at least one file, as the server demands.
        if draft.text.trim().is_empty() && draft.files.is_empty() {
            return;
        }
        crate::app::request_scroll_to_latest();
        let text = crate::emoji_shortcode::encode_draft(&draft.text);
        outbox::send(channel, drafts::Draft { text, ..draft }, None);
        take_reply();
        composer.set(String::new());
        pending_attachment.set(Vec::new());
        attach_error.set(String::new());
    };
    let on_send = Rc::new(do_send);
    // Robot test hook (`send.now`): Enter on the composer is a raw keyboard
    // event the robot bridge cannot synthesize, so an E2E test drives the
    // exact action Enter invokes — the same `on_send` `Rc` the `on_key_down`
    // handler calls — body + staged attachments included.
    runtime_vocabulary::robot_only! {
        register_send_now_hook(on_send.clone());
    };
    // Enter on the composer → send on a plain Enter only (`enter_action`
    // decides). Every other Enter falls through to the platform default,
    // which in the composer's text area inserts a newline (Shift+Enter,
    // Alt+Enter); Ctrl/Cmd+Enter types nothing. `PreventDefault` stops the
    // text area's default Enter handling (no newline) now that we've sent.
    let send_key = on_send.clone();
    let on_enter = move |ev: &KeyEvent| {
        match enter_action(ev) {
            EnterAction::Send => {
                (send_key)();
                KeyOutcome::PreventDefault
            }
            EnterAction::Newline | EnterAction::Other => KeyOutcome::Default,
        }
    };

    // Derives the active live channel's display name (from the live backend's
    // channel list — the mock server/channel lookup is gone) and prefixes it
    // with "Message #". With no live channel there is no name, so no
    // placeholder.
    let ph_live = active_live_channel.clone();
    let ph_channels = live_channels.clone();
    let composer_placeholder = memo(move || {
        let Some(live_id) = ph_live.get() else { return Some(String::new()) };
        let name = ph_channels
            .get()
            .iter()
            .find(|c| c.id == live_id)
            .map(|c| c.name.to_string())
            .unwrap_or_default();
        Some(format!("Message #{name}"))
    });

    // What can complete the word being written.
    let completions = Completions::of(composer);
    // Each channel has its own draft. The completions, and what was wrong with
    // a file, belong to the draft that goes away.
    let field: Ref<TextAreaHandle> = Ref::new();
    drafts::keep(
        active_live_channel,
        in_box,
        move |draft| {
            let (target, quoted) = draft.reply.unzip();
            composer.set(draft.text);
            reply_target.set(target);
            reply_ctx.set(quoted);
            pending_attachment.set(draft.files);
            attach_error.set(String::new());
            completions.close();
        },
        move || {
            field.with(|field| field.focus());
        },
    );
    // On every keystroke. It also tells the others in the channel.
    let update_on_type = move |s: String| {
        typing::announce(active_live_channel.get(), &s);
        composer.set(s);
        completions.typed();
    };

    // --- files and pickers -----------------------------------------------
    // The staged files are a row over the input (`StagedFiles`), and the
    // pickers float over it: both are siblings of the input inside the same
    // `Position::Relative` ancestor.

    // Attach flow: open the file picker (multi-image) and stage every picked
    // file through `stage_attachment` — the SAME validate + encode the
    // avatar-upload picker callback runs (`profile_settings`), against the
    // message-attachment limits. Rejections (empty / oversize / over count)
    // land in the visible `attach_error` line below the composer.
    // Same busy/error/picker triple idiom as the profile screen's avatar
    // upload; the '+' button calls it from its `on_touch`.
    let do_attach = move || {
        if attach_busy.get() {
            return;
        }
        let busy = attach_busy;
        let err = attach_error;
        let pending = pending_attachment;
        let nextk = attach_next_key;
        busy.set(true);
        err.set(String::new());
        runtime_core::spawn_then_in(
            // Anchored on the app shell: the staged-attachment signals live
            // there, and the '+' handler rebuilds the composer it is inside.
            &crate::app::shell_alive(),
            // The picker and each file read await in the future; every signal
            // write happens in the callback. Per-file results keep their
            // order, and `err` keeps what was wrong with the last refused one.
            async move {
                match FilePicker::new()
                    .pick(PickRequest::documents(Vec::<String>::new()).multiple())
                    .await
                {
                    Err(e) => (Some(format!("file picker: {e}")), Vec::<(String, String, Result<Vec<u8>, String>)>::new()),
                    Ok(outcome) => {
                        match outcome {
                            PickOutcome::Picked(files) => {
                                let mut staged: Vec<(String, String, Result<Vec<u8>, String>)> = Vec::new();
                                for file in files.iter() {
                                    let read = match file.read_all().await {
                                        Ok(bytes) => Ok(bytes),
                                        Err(e) => Err(format!("could not read the file: {e}")),
                                    };
                                    staged.push((file.name().to_string(), file.mime().to_string(), read));
                                }
                                (None, staged)
                            }
                            // Cancelled (dismissed picker): back to idle, not an error.
                            _ => (None, Vec::<(String, String, Result<Vec<u8>, String>)>::new()),
                        }
                    }
                }
            },
            move |picked| {
                let (picker_err, staged) = picked;
                if let Some(msg) = picker_err {
                    err.set(msg);
                    busy.set(false);
                    return;
                }
                for (name, mime, read) in staged {
                    match read {
                        Ok(bytes) => stage_attachment(pending.clone(), nextk.clone(), err.clone(), name, mime, &bytes),
                        Err(msg) => err.set(msg),
                    }
                }
                busy.set(false);
            },
        );
    };

    // Register the robot test hook so an MCP E2E can stage a composer
    // attachment through the same `stage_attachment` validate → encode path
    // the file-picker callback above runs — without driving the native file
    // dialog (which no in-page tool can tap). Rebuilt per screen open; a
    // no-op outside robot builds.
    runtime_vocabulary::robot_only! {
        register_attach_stage_hook(pending_attachment.clone(), attach_next_key.clone(), attach_error.clone());
    };

    // Emoji popover: `switch` on `emoji_open`. Closed = a zero-height spacer
    // (so it never occupies layout); open = a dark rounded panel floating just
    // above the composer, holding a wrapped grid of clickable glyph cells.
    // Clicking a glyph appends it to the composer text and closes the popover.
    let emoji_open_sig = emoji_open;
    let composer_e = composer;
    let emoji_popover = switch(
        move || emoji_open.get(),
        move |open: &bool| {
            if !open {
                return ui! {
                    view(style = StyleRules { height: Some(px(0.0)), ..Default::default() }) {}
                };
            }
            let c = composer_e;
            let eo = emoji_open_sig;
            let pick_cb: Rc<dyn Fn(String)> = Rc::new(move |glyph: String| {
                let mut t = c.get();
                // A custom emoji goes into the draft as `:name:`.
                t.push_str(&crate::custom_emoji::plain(&glyph));
                c.set(t);
                eo.set(false);
            });
            ui! {
                view(style = StyleRules {
                    position: Some(Position::Absolute),
                    right: Some(px(16.0)),
                    bottom: Some(px(76.0)),
                    z_index: Some(super::popups::POPUP_Z),
                    ..Default::default()
                }) {
                    EmojiPicker(on_pick = Some(pick_cb))
                }
            }
        },
    );

    // GIF popover: the same float as the emoji popover. Picking a GIF sends
    // it at once as its own message (the draft stays in the composer), as a
    // reply when one is active. Live channels only; the mock path has no
    // gateway to send through.
    let gif_popover = switch(
        move || gif_open.get(),
        move |open: &bool| {
            if !open {
                return ui! {
                    view(style = StyleRules { height: Some(px(0.0)), ..Default::default() }) {}
                };
            }
            let pick_cb: Rc<dyn Fn(discord_server::gifs::Gif)> = Rc::new(move |gif: discord_server::gifs::Gif| {
                gif_open.set(false);
                let Some(live_cid) = active_live_channel.get() else { return };
                crate::app::request_scroll_to_latest();
                let text = discord_server::gifs::gif_message(&gif);
                outbox::send(live_cid, drafts::Draft { text, reply: take_reply(), ..Default::default() }, None);
            });
            ui! {
                view(style = StyleRules {
                    position: Some(Position::Absolute),
                    right: Some(px(16.0)),
                    bottom: Some(px(76.0)),
                    z_index: Some(super::popups::POPUP_Z),
                    ..Default::default()
                }) {
                    GifPicker(on_pick = Some(pick_cb))
                }
            }
        },
    );

    // Sticker popover: the same float. Picking a sticker sends it at once as
    // its own message (the draft stays), as a reply when one is active.
    let sticker_open = signal(false);
    let sticker_popover = switch(
        move || sticker_open.get(),
        move |open: &bool| {
            if !open {
                return ui! {
                    view(style = StyleRules { height: Some(px(0.0)), ..Default::default() }) {}
                };
            }
            let pick_cb: Rc<dyn Fn(crate::backend::Sticker)> = Rc::new(move |s: crate::backend::Sticker| {
                sticker_open.set(false);
                let Some(live_cid) = active_live_channel.get() else { return };
                crate::app::request_scroll_to_latest();
                outbox::send(live_cid, drafts::Draft { reply: take_reply(), ..Default::default() }, Some(&s));
            });
            ui! {
                view(style = StyleRules {
                    position: Some(Position::Absolute),
                    right: Some(px(16.0)),
                    bottom: Some(px(76.0)),
                    z_index: Some(super::popups::POPUP_Z),
                    ..Default::default()
                }) {
                    StickerPicker(on_pick = Some(pick_cb))
                }
            }
        },
    );

    // While something is offered, the list has the first say about a key.
    let composer_key = move |ev: &KeyEvent| match completions.key(ev) {
        KeyOutcome::Default => on_enter(ev),
        taken => taken,
    };

    // The composer input is a real multi-line text area: a modified Enter
    // falls through to the platform default, which inserts a newline, and a
    // pasted block keeps its newlines. It grows with the content up to
    // `COMPOSER_MAX_ROWS` lines, then scrolls inside itself. `text_area`
    // takes its placeholder at create time and the placeholder names the
    // active channel, so a keyed switch rebuilds the input whenever that
    // name changes. It also rebuilds when a phone shows or hides the chat: a
    // text area measures its text when it is built, and in a hidden pane it
    // has no width to measure with. The handlers and the value signal are
    // shared handles: the switch's render closure runs once per rebuild, and
    // closures are not `Clone`.
    let composer_key_rc: Rc<dyn Fn(&KeyEvent) -> KeyOutcome> = Rc::new(composer_key);
    let update_on_type_rc: Rc<dyn Fn(String)> = Rc::new(update_on_type);
    let composer_input = move || {
        let (update, key) = (update_on_type_rc.clone(), composer_key_rc.clone());
        let placeholder = composer_placeholder.read_only();
        switch(move || (placeholder.get(), mobile::hidden(mobile::Pane::Chat)), move |(ph, _): &(Option<String>, bool)| {
            let (update, key) = (update.clone(), key.clone());
            let mut builder = runtime_vocabulary::builders::text_area()
                .value(composer)
                .on_change(move |v: String| (update)(v))
                .on_key_down(move |ev: &KeyEvent| (key)(ev))
                .max_rows(COMPOSER_MAX_ROWS)
                .style(move || StyleRules {
                    // Starts at the bar's 40px field height and grows with
                    // the content; the borderless-field recipe comes from
                    // `borderless_input`, carrying over only the padding,
                    // transparent fill, flex grow and text style.
                    flex_grow: Some(grow(1.0)),
                    min_height: Some(px(COMPOSER_MIN_HEIGHT)),
                    padding_top: Some(px(COMPOSER_PAD_Y)),
                    padding_bottom: Some(px(COMPOSER_PAD_Y)),
                    padding_left: Some(px(12.0)),
                    padding_right: Some(px(12.0)),
                    // The size of a message. Safari on a phone zooms the page
                    // into a field whose text is smaller than 16px.
                    font_size: Some(px(if mobile::is_phone() { 16.0 } else { 15.0 })),
                    line_height: Some(runtime_core::Tokenized::Literal(COMPOSER_LINE)),
                    background: Some(col("transparent")),
                    color: Some(col(TEXT)),
                    ..borderless_input()
                });
            if let Some(placeholder) = ph {
                builder = builder.placeholder(placeholder.clone());
            }
            builder.test_id("composer").on_handle(move |handle| field.fill(handle)).build()
        })
    };

    // The composer column: built from the send handlers (enter/stop/close)
    // defined in the closures above.
    let composer_area = ui! {
        view(style = StyleRules {
            position: Some(Position::Relative),
            flex_direction: Some(FlexDirection::Column),
            ..Default::default()
        }) {
            CompletionList(of = completions)
            // "Replying to <author>: <snippet>" strip: shows while a
            // message's Reply action is active (the per-row action bar
            // sets `reply_ctx`), directly above the composer. Its "×"
            // clears the same signal the bar reads. Zero-size (nothing
            // rendered) while no reply is active.
            reply_preview(reply_ctx, reply_target)
            StagedFiles(files = pending_attachment)
            emoji_popover
            gif_popover
            sticker_popover
            // Slash-command autocomplete: shown only while the composer
            // text actually starts with "/" (a real slash command is
            // being typed), not on every render. `composer` is the
            // live text signal.
            if composer.get().starts_with('/') {
                SlashCommandDropdown()
            }
            // Without a channel there is nowhere to write to. Until it is
            // known which one opens, the bar keeps its place.
            if active_live_channel.get().is_some() {
                view(style = composer_bar()) {
                    // `+` = open the file picker and stage a real image
                    // attachment (up to the shared per-message cap). The
                    // strip above the composer mirrors the staged list.
                    // Left out without Attach Files (once permissions have loaded).
                    if !crate::mentions::perms_known() || crate::mentions::can_here(discord_server::permissions::Permissions::ATTACH_FILES) {
                        IconButton(
                            test_id = "composer-attach",
                            label = "Attach a File",
                            glyph = PLUS,
                            size = IconButtonSize::Large,
                            on_press = do_attach,
                        )
                    }
                    { composer_input() }
                    // GIF = open/close the GIF picker (closes the emoji one,
                    // like the reference app). Chip shared with the DM composer.
                    // Hidden when the backend has no GIF service.
                    if crate::backend::capabilities().gifs {
                        gif_button(gif_open, vec![emoji_open, sticker_open])
                    }
                    // Sticker = open/close the sticker picker (closes the others).
                    // Hidden when the backend has no stickers.
                    if crate::backend::capabilities().stickers {
                        StickerButton(on = sticker_open, close_others = vec![gif_open, emoji_open])
                    }
                    // Smile = open/close the emoji popover (closes the others).
                    IconButton(
                        test_id = "composer-emoji",
                        label = "Emoji",
                        glyph = Glyph::Drawing(crate::composer_icons::emoji_url),
                        size = IconButtonSize::Large,
                        open = emoji_open,
                        on_press = move || {
                            gif_open.set(false);
                            sticker_open.set(false);
                            emoji_open.set(!emoji_open.get());
                        },
                    )
                    // When the open channel lacks Send Messages, a muted line
                    // covers the bar (once permissions have loaded). Reactive so
                    // a denial that lands while the composer is open — and a
                    // channel switch — re-evaluates it.
                    if crate::mentions::perms_known() && !crate::mentions::can_here(discord_server::permissions::Permissions::SEND_MESSAGES) {
                        view(style = StyleRules {
                            position: Some(Position::Absolute),
                            left: Some(px(0.0)),
                            right: Some(px(0.0)),
                            top: Some(px(0.0)),
                            bottom: Some(px(0.0)),
                            padding_left: Some(px(16.0)),
                            flex_direction: Some(FlexDirection::Row),
                            align_items: Some(AlignItems::Center),
                            background: Some(col(COMPOSER)),
                            ..rounded(8.0)
                        }, test_id = "composer-no-permission") {
                            text(style = StyleRules {
                                font_size: Some(px(14.0)),
                                color: Some(col(TEXT_MUTED)),
                                ..Default::default()
                            }) { "You don't have permission to send messages in this channel.".to_string() }
                        }
                        .on_touch(|_| TouchResponse::CONSUMED)
                    }
                }
            } else if !loaded.get() {
                view(style = composer_bar()) {}
            }
            // Visible rejection line for the attach flow: a bad type
            // / oversize / over-count pick (or a picker error) shows
            // here in the app's error red; empty = nothing rendered.
            if !attach_error.get().is_empty() {
                text(style = StyleRules {
                    font_size: Some(px(12.0)),
                    color: Some(col(BADGE)),
                    margin_left: Some(px(16.0)),
                    ..Default::default()
                }) { move || attach_error.get().clone() }
            }
        }
    };
    ComposerParts { composer_area }
}

#[cfg(test)]
mod tests {
    use runtime_core::KeyEvent;

    use super::{enter_action, EnterAction};
    use crate::emoji_autocomplete::shortcode_context;

    #[test]
    fn plain_enter_still_sends() {
        // A plain Enter on the composer sends the message.
        assert_eq!(enter_action(&KeyEvent::new("Enter")), EnterAction::Send);
    }

    #[test]
    fn shift_enter_inserts_newline() {
        // Shift+Enter does not send: the platform default runs and inserts
        // a newline. The other modifiers behave the same way.
        let shift = KeyEvent { shift: true, ..KeyEvent::new("Enter") };
        assert_eq!(enter_action(&shift), EnterAction::Newline);
        let ctrl = KeyEvent { ctrl: true, ..KeyEvent::new("Enter") };
        assert_eq!(enter_action(&ctrl), EnterAction::Newline);
        let alt = KeyEvent { alt: true, ..KeyEvent::new("Enter") };
        assert_eq!(enter_action(&alt), EnterAction::Newline);
        let meta = KeyEvent { meta: true, ..KeyEvent::new("Enter") };
        assert_eq!(enter_action(&meta), EnterAction::Newline);
        // An open IME composition owns Enter: neither send nor newline.
        let composing = KeyEvent { composing: true, ..KeyEvent::new("Enter") };
        assert_eq!(enter_action(&composing), EnterAction::Other);
        // Keys that are not Enter are not this layer's business.
        assert_eq!(enter_action(&KeyEvent::new("a")), EnterAction::Other);
    }

    #[test]
    fn pasted_newlines_survive() {
        // A pasted multi-line block flows through the composer's value into
        // the send path unchanged: the only text transform on send is the
        // custom-emoji draft encoder, and it keeps every newline.
        let pasted = "first line\nsecond line\n\n- bullet\n| col a | col b |\n";
        assert_eq!(crate::custom_emoji::encode_draft(pasted), pasted);
    }

    #[test]
    fn shortcode_query_extracts_name() {
        // Two shortcode characters at the start of a word open the list.
        assert_eq!(shortcode_context(":sm"), Some("sm".to_string()));
        assert_eq!(shortcode_context("hi :smile"), Some("smile".to_string()));
        assert_eq!(shortcode_context("(y):party"), Some("party".to_string()));
        assert_eq!(shortcode_context("re::sm"), Some("sm".to_string()));
        // Too short, or closed by a space / following text.
        assert_eq!(shortcode_context(":"), None);
        assert_eq!(shortcode_context(":s"), None);
        assert_eq!(shortcode_context(":sm "), None);
        assert_eq!(shortcode_context(":smile: done"), None);
        assert_eq!(shortcode_context(""), None);
    }

    #[test]
    fn shortcode_context_ignores_time_like_colons() {
        // `10:30` and `10:30:45`: the colon sits inside a token (a word
        // character precedes it), so no list opens.
        assert_eq!(shortcode_context("10:30"), None);
        assert_eq!(shortcode_context("meet at 10:30"), None);
        assert_eq!(shortcode_context("10:30:45"), None);
        assert_eq!(shortcode_context("it is 10:30:45 now"), None);
    }

    #[test]
    fn shortcode_context_ignores_url_colon() {
        // A colon inside a URL's token never opens the list, even when the
        // word-start rule alone would allow it (`/` precedes the colon).
        assert_eq!(shortcode_context("see https://example.com/a:bc"), None);
        assert_eq!(shortcode_context("https://example.com"), None);
        assert_eq!(shortcode_context("http://x.io:8080/a:b"), None);
        // A shortcode after the URL, separated by a space, still works.
        assert_eq!(
            shortcode_context("https://example.com :sm"),
            Some("sm".to_string())
        );
    }

    #[test]
    fn shortcode_context_ignores_code_and_fence() {
        // An open inline span or an open fence makes everything after it
        // code: no suggestions.
        assert_eq!(shortcode_context("use `:sm"), None);
        assert_eq!(shortcode_context("```\n:sm"), None);
        // Closed spans before the colon do not leak into it.
        assert_eq!(shortcode_context("`done` then :sm"), Some("sm".to_string()));
    }

    #[test]
    fn shortcode_context_ignores_non_word_prefix() {
        // A word character before the colon keeps it out of shortcode
        // context: `a:b`, `hi:smile`, `x_1:ab`.
        assert_eq!(shortcode_context("a:b"), None);
        assert_eq!(shortcode_context("hi:smile"), None);
        assert_eq!(shortcode_context("x_1:ab"), None);
        // A non-word character before the colon opens the context.
        assert_eq!(shortcode_context("(:s"), None); // one character: too short
        assert_eq!(shortcode_context("(:sm"), Some("sm".to_string()));
    }
}
