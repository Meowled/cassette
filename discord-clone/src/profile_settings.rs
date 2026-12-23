//! `profile_settings` — the Profile screen: a circular avatar (uploaded image
//! when set, else the colored circle + first letter of the name), the display
//! name and "about me" (loaded from the server, stored with `set_profile`),
//! and the avatar controls: "Change avatar" (opens the `file-picker` SDK's
//! native file-open UI, reads the chosen image, validates its type and size
//! against the backend's cap, base64-encodes it into a `data:image/…;base64,`
//! URL and fires the `set_avatar` server fn) and "Remove".
//!
//! The avatar on this page is the shared chip (`crate::avatar_chip`), drawn
//! from the people registry like everywhere else, so what it shows is what
//! others see. The registry follows what the server says about the account.

use crate::controls::ButtonKind;
use crate::form::Form;
use crate::icon_button::Press;
use crate::style_helpers::{col, px};
use crate::text_button::TextButton;
use crate::theme;
use runtime_core::{
    component,
    memo,
    rx,
    ui,
    Element,
    FlexDirection,
    JustifyContent,
    StyleRules,
    Tokenized,
    TouchPhase,
    TouchResponse,
    signal,
};

// The file-picker SDK: "Change avatar" presents the platform's native
// file-open UI. Imperative API only — no scene handler — so it needs NO
// `register_scene_extensions` entry (unlike the markdown SDK).
use file_picker::{FilePicker, PickRequest, PickOutcome, MediaKind};

// The same Discord dark palette as `app.rs`, kept local so the screen is
// self-contained.

/// The avatar preview's size on the Profile screen.
const AVATAR_PREVIEW: f32 = 112.0;

fn grow(v: f32) -> Tokenized<f32> {
    Tokenized::Literal(v)
}

/// A picture the user picked: on the web to be positioned first, which also
/// shrinks it under the cap, elsewhere ready to be stored.
#[cfg(target_arch = "wasm32")]
type Picture = crate::avatar_crop::Picked;
#[cfg(not(target_arch = "wasm32"))]
type Picture = String;

/// Let the user pick a picture. `None` when they closed the file dialog.
async fn pick_picture() -> Result<Option<Picture>, String> {
    let picked = FilePicker::new().pick(PickRequest::media(MediaKind::Images)).await;
    let PickOutcome::Picked(files) = picked.map_err(|e| format!("file picker: {e}"))? else { return Ok(None) };
    let Some(file) = files.first() else { return Ok(None) };
    let bytes = file.read_all().await.map_err(|e| format!("could not read the file: {e}"))?;
    #[cfg(target_arch = "wasm32")]
    let picture = {
        let mime = accepted_mime(file.mime(), &bytes).ok_or("Pick a PNG, JPEG, WebP or GIF picture")?;
        if bytes.len() > crate::avatar_crop::MAX_SOURCE_BYTES {
            return Err("That picture is over 20 MB".to_string());
        }
        crate::avatar_crop::load(bytes, mime).await?
    };
    #[cfg(not(target_arch = "wasm32"))]
    let picture = validate_and_encode(file.mime(), &bytes)?;
    Ok(Some(picture))
}

/// Make `picture`, a `data:` URL, the account's avatar, or take the avatar off.
fn save_avatar(form: Form, picture: Option<String>) {
    let done = if picture.is_some() { "Avatar changed" } else { "Avatar removed" };
    form.send(crate::auth::update_avatar(picture), done, |()| {});
}

// --- avatar upload plumbing (picker callback + robot hook share these) -----

/// The backend's avatar URL cap (`AVATAR_MAX_BYTES` in discord-server's auth
/// layer) — the whole `data:<mime>;base64,…` URL must fit it. Enforced
/// client-side so the rejection shows inline instead of a pointless RPC.
pub(crate) const AVATAR_URL_MAX_BYTES: usize = 256 * 1024;

const B64_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64-encode `data` (standard alphabet, padded). The app crate carries no
/// `base64` dependency — avatars are tiny and the encoder is fifteen lines.
pub(crate) fn b64_encode(data: &[u8]) -> String {
    let out_len = (data.len() + 2) / 3 * 4;
    let mut out: Vec<u8> = Vec::new();
    out.reserve(out_len);
    for chunk_start in 0..data.len().div_ceil(3) {
        let i = chunk_start * 3;
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        let v = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(B64_ALPHABET[((v >> 18) & 63) as usize]);
        out.push(B64_ALPHABET[((v >> 12) & 63) as usize]);
        out.push(B64_ALPHABET[((v >> 6) & 63) as usize]);
        out.push(B64_ALPHABET[(v & 63) as usize]);
    }
    match data.len() % 3 {
        1 => {
            let n = out.len();
            out[n - 2] = b'=';
            out[n - 1] = b'=';
        }
        2 => {
            let n = out.len();
            out[n - 1] = b'=';
        }
        _ => {}
    }
    String::from_utf8(out).unwrap()
}

/// Decode standard padded base64 (the robot hooks' argument; the picker path
/// never needs it).
pub fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for i in 0..s.len() {
        let byte = s.as_bytes()[i];
        if byte == b'=' {
            break;
        }
        if byte.is_ascii_whitespace() {
            continue;
        }
        let sextet = B64_ALPHABET.iter().position(|x| *x == byte).ok_or("bad base64 character")?;
        acc = (acc << 6) | sextet as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

/// Canonicalize the picker's reported `mime` (possibly empty /
/// `application/octet-stream`) against the backend's accepted set, falling
/// back to magic-byte sniffing. `Some(mime)` = one of the four accepted
/// `data:image/…` kinds, `None` = rejected.
pub(crate) fn accepted_mime(mime: &str, bytes: &[u8]) -> Option<&'static str> {
    // The accepted set is exactly the backend's (`avatar_is_valid_spec`).
    const ACCEPTED: [&'static str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
    let lowered = mime.to_ascii_lowercase();
    if lowered == "image/jpg" {
        return Some("image/jpeg");
    }
    if let Some(hit) = ACCEPTED.iter().find(|m| **m == lowered.as_str()) {
        return Some(hit);
    }
    if bytes.starts_with(b"\x89PNG") {
        return Some("image/png");
    }
    if bytes.starts_with(b"\xFF\xD8\xFF") {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes[8..12].starts_with(b"WEBP") {
        return Some("image/webp");
    }
    None
}

/// Validate picked bytes + reported MIME (type AND size against the backend's
/// cap) and encode into the data URL the backend stores. `Err` carries the
/// message shown inline on the screen.
fn validate_and_encode(mime: &str, bytes: &[u8]) -> Result<String, String> {
    validate_and_encode_small_image(mime, bytes, "avatar")
}

/// The avatar-cap validate + encode, with `what` naming the image in the
/// too-large message. Server icons share the avatar cap on the backend.
pub(crate) fn validate_and_encode_small_image(mime: &str, bytes: &[u8], what: &str) -> Result<String, String> {
    let kind = accepted_mime(mime, bytes).ok_or("Not a PNG/JPEG/WebP/GIF image — pick an image file")?;
    let url = format!("data:{};base64,{}", kind, b64_encode(bytes));
    if url.len() > AVATAR_URL_MAX_BYTES {
        return Err(format!("{what} too large (max 256 KB)"));
    }
    Ok(url)
}

// --- message-attachment upload plumbing (app.rs composer shares these) ----

/// Per-image decoded cap the backend enforces on channel-message attachments
/// (`MAX_ATTACHMENT_BYTES` in discord-server's realtime layer) — mirrored
/// client-side so an oversized pick rejects visibly, not in a dropped frame.
const ATTACHMENT_MAX_BYTES: usize = 2 * 1024 * 1024;

/// Max images one message may carry (`MAX_ATTACHMENTS_PER_MESSAGE`).
pub const ATTACHMENT_MAX_COUNT: usize = 10;

/// Largest file one message attachment may be. The server takes 50 MB; the client holds the bytes base64-encoded in memory
/// while staging and sending, so it stops at 25 MB.
pub const ATTACHMENT_FILE_MAX_BYTES: usize = 25 * 1024 * 1024;

/// The mime type for a file the person picked: a sniffed image type first, then the type the picker reported, then one guessed
/// from the extension, else `application/octet-stream`.
pub fn attachment_mime(filename: &str, declared: &str, bytes: &[u8]) -> String {
    if let Some(image) = accepted_mime(declared, bytes) {
        return image.to_string();
    }
    let declared = declared.trim().to_ascii_lowercase();
    if declared.len() <= 100 && declared.contains('/') && declared != "application/octet-stream" {
        return declared;
    }
    let ext = filename.rsplit('.').next().filter(|e| *e != filename).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "7z" => "application/x-7z-compressed",
        "tar" => "application/x-tar",
        "gz" => "application/gzip",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "rs" => "text/x-rust",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// Validate one picked file for a message and encode it as a `data:<mime>;base64,` URL (the form the send path uploads from).
/// Any type is accepted; the only rules are not empty and at most [`ATTACHMENT_FILE_MAX_BYTES`].
pub fn validate_and_encode_file(filename: &str, declared_mime: &str, bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("That file is empty".to_string());
    }
    if bytes.len() > ATTACHMENT_FILE_MAX_BYTES {
        return Err(format!("File too large (max {} MB)", ATTACHMENT_FILE_MAX_BYTES / 1024 / 1024));
    }
    let mime = attachment_mime(filename, declared_mime, bytes);
    Ok(format!("data:{};base64,{}", mime, b64_encode(bytes)))
}

/// A short size for a file card: "850 B", "12 KB", "3.4 MB".
pub fn human_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    }
}

/// The same validate + encode as [`validate_and_encode`] but against the
/// message-attachment cap (avatars are capped far tighter). Reuses the
/// shared `b64_encode` and `accepted_mime` rather than duplicating them.
pub fn validate_and_encode_attachment(mime: &str, bytes: &[u8]) -> Result<String, String> {
    let kind = accepted_mime(mime, bytes).ok_or("Not a PNG/JPEG/WebP/GIF image — pick an image file")?;
    let url = format!("data:{};base64,{}", kind, b64_encode(bytes));
    if bytes.len() > ATTACHMENT_MAX_BYTES {
        return Err("image too large (max 2 MB)".to_string());
    }
    Ok(url)
}

// The imports of the robot test hook (`avatar.upload`), compiled only into
// robot builds.
runtime_vocabulary::robot_only! {
    use runtime_vocabulary::robot_fn::{RobotArg, RobotCall, RobotFunction, RobotReply, register as robot_register};
    use runtime_shared::__serde_json as robot_json;
    use std::rc::Rc;
}

#[component]
pub fn ProfileSettings() -> Element {
    // The display name and "about me", loaded from the server; Save stores
    // them with `set_profile`. An empty display name shows the username.
    let username = crate::auth::current_username();
    let display_name = signal(String::new());
    let about = signal(String::new());
    let profile_note = signal(String::new());
    let profile_busy = signal(false);
    let has_avatar = memo(|| {
        crate::mentions::people_revision();
        crate::auth::avatar_for(&crate::mentions::my_username()).is_some()
    });
    // Replies land in this page's signals, so they are anchored to it.
    let alive = runtime_core::ScopeAlive::current();
    {
        let me = crate::auth::CURRENT_USER_ID.load(std::sync::atomic::Ordering::SeqCst);
        runtime_core::spawn_then_in(&alive, crate::backend::get_user_profile(me, None), move |result| {
            if let Ok(p) = result {
                display_name.set(p.display_name.unwrap_or_default());
                about.set(p.about);
            }
        });
    }
    let do_save = move || {
        if profile_busy.get() {
            return;
        }
        profile_busy.set(true);
        profile_note.set(String::new());
        let dn = display_name.get();
        let ab = about.get();
        runtime_core::spawn_then_in(&alive, crate::backend::set_profile(dn, ab), move |result| {
            match result {
                Ok(_) => profile_note.set("Saved.".to_string()),
                Err(e) => profile_note.set(e),
            }
            profile_busy.set(false);
        });
    };
    let input_style = StyleRules {
        // Full width, like the labels above the fields.
        align_self: Some(runtime_core::AlignSelf::Stretch),
        flex_grow: Some(grow(1.0)),
        ..crate::style_helpers::text_field_style()
    };

    let avatar = Form::new();
    let Form { busy: av_busy, error: av_error } = avatar;

    // Register the robot test hook so an MCP E2E can call `avatar.upload
    // {mime, data_b64}`, which stores a picture without the native file dialog.
    // Rebuilt per screen open: `robot_fn::register` replaces by name, and the
    // hook is a no-op outside robot builds.
    runtime_vocabulary::robot_only! {
        register_avatar_upload_hook(avatar);
    };

    let page = runtime_core::ScopeAlive::current();
    let do_change = Press::from(move || {
        if av_busy.get() {
            return;
        }
        av_error.set(String::new());
        // Nothing comes of the picture when the page was closed meanwhile.
        runtime_core::spawn_then_in(&page, pick_picture(), move |picked| match picked {
            #[cfg(target_arch = "wasm32")]
            Ok(Some(picture)) => crate::avatar_crop::open(picture, move |url| save_avatar(avatar, Some(url))),
            #[cfg(not(target_arch = "wasm32"))]
            Ok(Some(url)) => save_avatar(avatar, Some(url)),
            Ok(None) => {}
            Err(why) => av_error.set(why),
        });
    });
    let tap = do_change.clone();
    let do_remove = move || save_avatar(avatar, None);

    ui! {
        view(style = StyleRules {
            flex_direction: Some(FlexDirection::Column),
            gap: Some(px(16.0)),
            background: Some(col(theme::BG_PRIMARY)),
            padding_top: Some(px(24.0)),
            padding_left: Some(px(20.0)),
            padding_right: Some(px(20.0)),
            ..Default::default()
        }) {
            view(style = StyleRules { justify_content: Some(JustifyContent::Center), ..Default::default() }) {
            view(style = StyleRules { cursor: Some(runtime_core::Cursor::Pointer), ..Default::default() }) {
                { crate::avatar_chip::avatar_chip(&username, theme::ACCENT, AVATAR_PREVIEW) }
            }
            .on_touch(move |ev| {
                if ev.phase == TouchPhase::Ended {
                    tap.run();
                }
                TouchResponse::CONSUMED
            })
            }
            view(style = StyleRules {
                flex_direction: Some(FlexDirection::Row),
                gap: Some(px(12.0)),
                ..Default::default()
            }) {
                TextButton(
                    test_id = "profile-change-avatar",
                    label = rx!(if av_busy.get() { "Saving…" } else { "Change avatar" }.to_string()),
                    disabled = av_busy,
                    on_press = do_change,
                )
                if has_avatar.get() {
                    TextButton(
                        test_id = "profile-remove-avatar",
                        label = "Remove",
                        kind = ButtonKind::Destructive,
                        disabled = av_busy,
                        on_press = do_remove,
                    )
                }
            }
            text(style = StyleRules {
                font_size: Some(px(12.0)),
                color: Some(col(theme::TEXT_MUTED)),
                ..Default::default()
            }) { "PNG, JPEG, WebP or GIF, up to 20 MB. You can position it in the circle after picking.".to_string() }
            if !av_error.get().is_empty() {
                text(style = StyleRules {
                    font_size: Some(px(12.0)),
                    color: Some(col(theme::DANGER)),
                    ..Default::default()
                }) { move || av_error.get().clone() }
            }
            { crate::settings_suite::settings_card("Display name".to_string(), vec![
                ui! {
                    text_input(
                        value = display_name,
                        on_change = move |v: String| display_name.set(v),
                        placeholder = username.to_string(),
                        style = input_style.clone(),
                        test_id = "profile-display-name",
                    )
                }
            ]) }
            { crate::settings_suite::settings_card("About me".to_string(), vec![
                ui! {
                    text_input(
                        value = about,
                        on_change = move |v: String| about.set(v),
                        placeholder = "A line about yourself",
                        style = input_style.clone(),
                        test_id = "profile-about",
                    )
                }
            ]) }
            { let save_profile_btn = crate::controls::button_view_live("profile-save", ButtonKind::Primary, {
                let profile_busy = profile_busy.clone();
                move || if profile_busy.get() { "Saving…".to_string() } else { "Save Profile".to_string() }
            }, do_save);
                save_profile_btn }
            if !profile_note.get().is_empty() {
                text(style = StyleRules {
                    font_size: Some(px(12.0)),
                    color: Some(col(theme::TEXT_MUTED)),
                    ..Default::default()
                }) { move || profile_note.get().clone() }
            }
        }
    }
}

runtime_vocabulary::robot_only! {
/// Register `avatar.upload {mime, data_b64}` with the robot: a picked picture's
/// way to the server minus the native file-open dialog (which an in-page test
/// cannot tap). `data_b64` is the raw image bytes base64-encoded.
fn register_avatar_upload_hook(form: Form) {
    let hook: RobotCall = Rc::new(
        move |args: &robot_json::Value| -> Result<RobotReply, String> {
            let mime = args.get("mime").and_then(|v| v.as_str()).ok_or("avatar.upload: 'mime' must be a string")?;
            let data_b64 = args.get("data_b64").and_then(|v| v.as_str()).ok_or("avatar.upload: 'data_b64' must be a string")?;
            let url = validate_and_encode(mime, &b64_decode(data_b64)?)?;
            if form.busy.is_alive() && form.busy.get() {
                return Err("an avatar upload is already in flight".to_string());
            }
            save_avatar(form, Some(url));
            Ok(RobotReply::Ready(robot_json::Value::Null))
        },
    );
    robot_register(
        RobotFunction {
            name: "avatar.upload",
            doc: "Upload an avatar for the signed-in account from base64 image bytes ({mime, data_b64}), for tests that cannot drive the native file dialog. The Profile page has to be open.",
            args: &[
                RobotArg { name: "mime", ty: "String" },
                RobotArg { name: "data_b64", ty: "String" },
            ],
            returns: "()",
            is_async: false,
            call: Some(hook),
        },
    );
}
}

#[cfg(test)]
mod tests {
    // Encode/validate half of the upload path — the functions the picker
    // callback (and the robot hook) run. The picker dialog itself is OS UI,
    // exercised per the file-picker SDK tests.
    use super::{b64_encode, b64_decode, validate_and_encode, accepted_mime, AVATAR_URL_MAX_BYTES, validate_and_encode_file, ATTACHMENT_FILE_MAX_BYTES, human_size};

    #[test]
    fn b64_encode_matches_reference_vectors() {
        assert!(b64_encode("".as_bytes()) == "");
        assert!(b64_encode("f".as_bytes()) == "Zg==");
        assert!(b64_encode("fo".as_bytes()) == "Zm8=");
        assert!(b64_encode("foo".as_bytes()) == "Zm9v");
        assert!(b64_encode("foob".as_bytes()) == "Zm9vYg==");
        assert!(b64_encode("fooba".as_bytes()) == "Zm9vYmE=");
    }

    #[test]
    fn b64_roundtrips_through_decode() {
        for len in [0, 1, 2, 3, 4, 5, 255, 256] {
            let data: Vec<u8> = (0..len).map(|i| (((i * 31 + 7) % 256) as u32) as u8).collect();
            let enc = b64_encode(data.as_slice());
            assert!(b64_decode(&enc) == Ok(data));
        }
    }

    #[test]
    fn accepted_mime_covers_backend_set_with_sniffing() {
        assert!(accepted_mime("image/png", "".as_bytes()) == Some("image/png"));
        assert!(accepted_mime("IMAGE/JPG", "".as_bytes()) == Some("image/jpeg"));
        assert!(accepted_mime("application/octet-stream", &[0x89, 0x50, 0x4E, 0x47]) == Some("image/png"));
        assert!(accepted_mime("text/plain", "hello".as_bytes()) == None);
    }

    #[test]
    fn regression_size_cap_enforced_before_rpc() {
        // Just under the cap: accepted; over: rejected with the backend message.
        let room = AVATAR_URL_MAX_BYTES - "data:image/png;base64,".len();
        let fits = "A".repeat(room / 4 * 3);
        assert!(validate_and_encode("image/png", fits.as_bytes()).is_ok());
        let big = fits + "AAAA";
        let res = validate_and_encode("image/png", big.as_bytes());
        assert!(res.unwrap_err() == "avatar too large (max 256 KB)");
    }

    #[test]
    fn any_file_type_can_be_attached_up_to_the_size_cap() {
        let url = validate_and_encode_file("report.pdf", "application/pdf", b"%PDF-1.4 hi").unwrap();
        assert!(url.starts_with("data:application/pdf;base64,"));
        // The picker reported nothing useful: the extension decides.
        assert!(validate_and_encode_file("notes.txt", "", b"hello").unwrap().starts_with("data:text/plain;base64,"));
        assert!(validate_and_encode_file("blob.xyz", "application/octet-stream", b"x").unwrap().starts_with("data:application/octet-stream;base64,"));
        // An image is still recognised by its bytes even when it is named oddly.
        assert!(validate_and_encode_file("pic", "application/octet-stream", &[0x89, 0x50, 0x4E, 0x47]).unwrap().starts_with("data:image/png;base64,"));
        assert!(validate_and_encode_file("empty.txt", "text/plain", b"").is_err());
        let big = vec![0u8; ATTACHMENT_FILE_MAX_BYTES + 1];
        assert!(validate_and_encode_file("big.bin", "", &big).unwrap_err().contains("25 MB"));
    }

    #[test]
    fn file_sizes_read_short() {
        assert_eq!(human_size(850), "850 B");
        assert_eq!(human_size(12 * 1024), "12 KB");
        assert_eq!(human_size(3_500_000), "3.3 MB");
    }
}
