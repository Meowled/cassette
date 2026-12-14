//! Password-reset wire types: how long a reset token lives, the query
//! parameter a reset link carries it in, and the input and result of the
//! reset handler. Issuing, redeeming and the `#[server]` handler itself stay
//! server-side in `discord-server::password_resets`; only these shapes live
//! here so the wasm client can name them without depending on the server
//! crate.

use serde::{Deserialize, Serialize};

/// How long a reset link stays valid: a day, since the operator hands it
/// over by hand.
pub const TOKEN_TTL_MS: i64 = 24 * 60 * 60 * 1000;

/// The query parameter a reset link carries its token in (`/?reset=<token>`).
pub const URL_PARAM: &str = "reset";

/// The wire input for the server's `reset_password` handler.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ResetPasswordInput {
    pub token: String,
    pub new_password: String,
}

/// What the `reset_password` handler returns: the account's username, so the
/// login form can be filled in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResetPasswordResult {
    pub username: String,
}

#[test]
fn reset_password_result_round_trips() {
    let result = ResetPasswordResult { username: "alice".to_string() };
    let json = serde_json::to_string(&result).expect("serialize");
    assert_eq!(json, r#"{"username":"alice"}"#, "the wire shape must not change");
    let back: ResetPasswordResult = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(back, result);
}
