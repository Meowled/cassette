//! Client-side wire-shape test for the password-reset flow.
//!
//! The app deserializes `ResetPasswordResult` when the reset handler returns
//! (re-exported by `backend/mod.rs`); this pins the exact JSON on the client
//! side, so a shape change on either side fails here first. The type itself
//! lives in `cassette-wire`.

use cassette_wire::password_resets::ResetPasswordResult;

#[test]
fn reset_password_result_round_trips() {
    let result = ResetPasswordResult { username: "alice".to_string() };
    let json = serde_json::to_string(&result).expect("serialize");
    assert_eq!(json, r#"{"username":"alice"}"#, "the wire shape must not change");
    let back: ResetPasswordResult = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, result);
}