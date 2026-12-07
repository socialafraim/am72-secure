//! One error type for the whole product, with a stable internal code and a
//! user-facing key that the UI translates.

use std::fmt;

/// Stable internal codes. These appear in logs and support reports; they are
/// never shown to a recipient as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// A token failed to parse or exceeded its size bounds.
    TokenSize,
    /// Unknown token version or cryptographic suite.
    TokenVersion,
    /// Token signature did not verify.
    TokenSignature,
    /// Token was issued for another device.
    TokenDevice,
    /// Token was issued for another package.
    TokenContent,
    /// Token is outside its validity window.
    TokenExpired,
    /// Play allowance is exhausted.
    TokenPlays,
    /// The wrapped content key could not be opened.
    TokenUnwrap,
    /// The package container is malformed or corrupted.
    PackageDamaged,
    /// A feature is scaffolded but not implemented yet.
    NotImplemented,
    /// The player could not prepare a runtime piece it needs (a bundled DLL).
    RuntimeUnavailable,
}

impl Code {
    /// The i18n key the UI uses for this code.
    pub fn user_key(self) -> &'static str {
        match self {
            Code::TokenSize => "token.incomplete",
            Code::TokenVersion => "token.newer_version",
            Code::TokenSignature => "token.invalid",
            Code::TokenDevice => "token.wrong_device",
            Code::TokenContent => "token.wrong_package",
            Code::TokenExpired => "token.expired",
            Code::TokenPlays => "token.plays_used",
            Code::TokenUnwrap => "token.device_unusable",
            Code::PackageDamaged => "package.damaged",
            Code::NotImplemented => "internal.not_implemented",
            Code::RuntimeUnavailable => "runtime.unavailable",
        }
    }

    /// The log token, e.g. `E_TOKEN_SIG`.
    pub fn log_token(self) -> &'static str {
        match self {
            Code::TokenSize => "E_TOKEN_SIZE",
            Code::TokenVersion => "E_TOKEN_VERSION",
            Code::TokenSignature => "E_TOKEN_SIG",
            Code::TokenDevice => "E_TOKEN_DEVICE",
            Code::TokenContent => "E_TOKEN_CONTENT",
            Code::TokenExpired => "E_TOKEN_EXPIRED",
            Code::TokenPlays => "E_TOKEN_PLAYS",
            Code::TokenUnwrap => "E_TOKEN_UNWRAP",
            Code::PackageDamaged => "E_PACKAGE_DAMAGED",
            Code::NotImplemented => "E_NOT_IMPLEMENTED",
            Code::RuntimeUnavailable => "E_RUNTIME_UNAVAILABLE",
        }
    }
}

/// How loudly the UI should present the failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

/// The product's error type.
#[derive(Debug, Clone)]
pub struct Am72Error {
    code: Code,
    severity: Severity,
    /// Technical detail for the log only. Never rendered to a user, never
    /// containing key material, tokens or content.
    detail: Option<String>,
}

impl Am72Error {
    pub fn new(code: Code, severity: Severity) -> Self {
        Self { code, severity, detail: None }
    }

    pub fn error(code: Code) -> Self {
        Self::new(code, Severity::Error)
    }

    /// Attach log-only context.
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn code(&self) -> Code {
        self.code
    }

    pub fn severity(&self) -> Severity {
        self.severity
    }

    pub fn detail(&self) -> Option<&str> {
        self.detail.as_deref()
    }

    pub fn user_key(&self) -> &'static str {
        self.code.user_key()
    }
}

impl fmt::Display for Am72Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.code.log_token())
    }
}

impl std::error::Error for Am72Error {}

pub type Result<T> = std::result::Result<T, Am72Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_a_user_key_and_a_log_token() {
        let codes = [
            Code::TokenSize,
            Code::TokenVersion,
            Code::TokenSignature,
            Code::TokenDevice,
            Code::TokenContent,
            Code::TokenExpired,
            Code::TokenPlays,
            Code::TokenUnwrap,
            Code::PackageDamaged,
            Code::NotImplemented,
        ];
        for c in codes {
            assert!(!c.user_key().is_empty());
            assert!(c.log_token().starts_with("E_"));
        }
    }

    #[test]
    fn display_never_includes_the_detail() {
        let e = Am72Error::error(Code::TokenDevice).with_detail("device tag mismatch 3f2a");
        assert_eq!(e.to_string(), "E_TOKEN_DEVICE");
        assert!(!e.to_string().contains("3f2a"));
    }
}
