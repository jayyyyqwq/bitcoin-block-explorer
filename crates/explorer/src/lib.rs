//! Shared by the command line and the web server.

pub mod explorer;
pub mod input;
pub mod web;

use std::fmt;

/// An error with a stable code, printed as JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

impl Failure {
    pub fn new(code: &'static str, message: impl fmt::Display) -> Self {
        Self {
            code,
            message: message.to_string(),
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "ok": false, "error": { "code": self.code, "message": self.message } })
    }
}

macro_rules! failure_from {
    ($($error:ty),*) => {$(
        impl From<$error> for Failure {
            fn from(error: $error) -> Self {
                Self::new(error.code(), error)
            }
        }
    )*};
}
failure_from!(
    txdecode::DecodeError,
    txdecode::report::ReportError,
    blockfile::BlockError,
    blockfile::StoreError
);
