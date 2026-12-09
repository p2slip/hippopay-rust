//! Error types.

use std::fmt;

/// Result alias used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Anything that can go wrong when calling the API.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The API answered with `"status": "error"`.
    #[error(transparent)]
    Api(#[from] ApiError),

    /// The request could not be sent or the response could not be read
    /// (DNS, TLS, connection reset, client-side timeout, ...).
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    /// The response body was not the JSON envelope the API documents
    /// (for example an HTML error page from a proxy).
    #[error("unexpected response (HTTP {status}): {body}")]
    UnexpectedResponse {
        /// HTTP status code.
        status: u16,
        /// Response body, truncated to a few hundred bytes.
        body: String,
    },

    /// A `"status": "success"` body did not match the documented schema.
    #[error("failed to decode response (HTTP {status}): {source}")]
    Decode {
        /// HTTP status code.
        status: u16,
        /// The underlying JSON error.
        #[source]
        source: serde_json::Error,
    },

    /// The client was misconfigured or a request was rejected before being sent.
    #[error("invalid configuration or request: {0}")]
    Config(String),
}

impl Error {
    /// The API error, if this is one.
    pub fn as_api(&self) -> Option<&ApiError> {
        match self {
            Error::Api(e) => Some(e),
            _ => None,
        }
    }

    /// The documented API error code, if any.
    pub fn code(&self) -> Option<ErrorCode> {
        self.as_api().and_then(|e| e.code)
    }

    /// Whether retrying the same request later may succeed.
    ///
    /// True for rate limiting (1035), usage temporarily unavailable (1036),
    /// HTTP 5xx, client-side timeouts and connection errors.
    ///
    /// Verification-network failures ([`ApiError::is_verification_failure`])
    /// are *not* included because a malformed QR code produces the same shape;
    /// check that predicate separately if you want to retry them (they are
    /// free: failed verifications do not consume a credit).
    pub fn is_retryable(&self) -> bool {
        match self {
            Error::Api(e) => e.is_retryable(),
            Error::Http(e) => e.is_timeout() || e.is_connect(),
            Error::UnexpectedResponse { status, .. } => *status >= 500,
            Error::Decode { .. } | Error::Config(_) => false,
        }
    }
}

/// An error reported by the API in its JSON envelope:
///
/// ```json
/// { "status": "error", "code": 1023, "message": "insufficient fund" }
/// ```
///
/// Failures inside the external verification network (service down, timeout,
/// malformed QR string) are returned by `/verify` with **HTTP 200** and no
/// `code`; for those, [`code`](Self::code) is `None` and
/// [`is_verification_failure`](Self::is_verification_failure) is `true`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// HTTP status code of the response.
    pub http_status: u16,
    /// Error code from the body, if present.
    pub code: Option<ErrorCode>,
    /// Human-readable message from the body.
    pub message: String,
}

impl ApiError {
    /// `true` when the error came from the external verification network
    /// (HTTP 200 with `"status": "error"` and no `code`). Failed verifications
    /// do not consume a credit.
    pub fn is_verification_failure(&self) -> bool {
        self.code.is_none() && self.http_status == 200
    }

    /// `true` for API key problems: 1020, 1021, 1024 or HTTP 401.
    pub fn is_auth_error(&self) -> bool {
        matches!(
            self.code,
            Some(ErrorCode::ApiKeyMissing | ErrorCode::InvalidApiKey | ErrorCode::Unknown(1024))
        ) || self.http_status == 401
    }

    /// `true` for 1023 `insufficient fund`.
    pub fn is_insufficient_funds(&self) -> bool {
        self.code == Some(ErrorCode::InsufficientFund)
    }

    /// `true` for 1035 or HTTP 429.
    pub fn is_rate_limited(&self) -> bool {
        self.code == Some(ErrorCode::RateLimited) || self.http_status == 429
    }

    /// See [`Error::is_retryable`].
    pub fn is_retryable(&self) -> bool {
        self.is_rate_limited()
            || self.code == Some(ErrorCode::UsageUnavailable)
            || self.http_status >= 500
    }
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(
                f,
                "api error {} (HTTP {}): {}",
                code.as_i64(),
                self.http_status,
                self.message
            ),
            None => write!(f, "api error (HTTP {}): {}", self.http_status, self.message),
        }
    }
}

impl std::error::Error for ApiError {}

/// Error codes documented by the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorCode {
    /// 1020 (HTTP 401) `api key is missing`: no `x-api-key` header was sent.
    ApiKeyMissing,
    /// 1021 (HTTP 401) `invalid api key`: the key does not match any account.
    InvalidApiKey,
    /// 1022 (HTTP 400) `user not found`: the key resolved to no account.
    UserNotFound,
    /// 1023 (HTTP 400) `insufficient fund`: the account has no credits left.
    InsufficientFund,
    /// 1030 (HTTP 400) `invalid date format, expected YYYY-MM-DD` (`/usage`).
    InvalidDateFormat,
    /// 1031 (HTTP 400) `from is after to` (`/usage`).
    FromAfterTo,
    /// 1032 (HTTP 400) `range exceeds 92 days` (`/usage`).
    RangeTooLarge,
    /// 1033 (HTTP 400) `date is in the future` (`/usage`).
    DateInFuture,
    /// 1034 (HTTP 400) `invalid groupBy, expected "day"` (`/usage`).
    InvalidGroupBy,
    /// 1035 (HTTP 429) `too many requests`: `/usage` allows 30 requests per minute per key.
    RateLimited,
    /// 1036 (HTTP 503) `usage temporarily unavailable`: retry later.
    UsageUnavailable,
    /// A code not in the documentation (for example 1024, which the docs
    /// list as an auth error without defining it).
    Unknown(i64),
}

impl ErrorCode {
    /// Maps a numeric code to an [`ErrorCode`].
    pub fn from_i64(code: i64) -> Self {
        match code {
            1020 => Self::ApiKeyMissing,
            1021 => Self::InvalidApiKey,
            1022 => Self::UserNotFound,
            1023 => Self::InsufficientFund,
            1030 => Self::InvalidDateFormat,
            1031 => Self::FromAfterTo,
            1032 => Self::RangeTooLarge,
            1033 => Self::DateInFuture,
            1034 => Self::InvalidGroupBy,
            1035 => Self::RateLimited,
            1036 => Self::UsageUnavailable,
            other => Self::Unknown(other),
        }
    }

    /// The numeric code.
    pub fn as_i64(self) -> i64 {
        match self {
            Self::ApiKeyMissing => 1020,
            Self::InvalidApiKey => 1021,
            Self::UserNotFound => 1022,
            Self::InsufficientFund => 1023,
            Self::InvalidDateFormat => 1030,
            Self::FromAfterTo => 1031,
            Self::RangeTooLarge => 1032,
            Self::DateInFuture => 1033,
            Self::InvalidGroupBy => 1034,
            Self::RateLimited => 1035,
            Self::UsageUnavailable => 1036,
            Self::Unknown(c) => c,
        }
    }
}

impl From<i64> for ErrorCode {
    fn from(code: i64) -> Self {
        Self::from_i64(code)
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_i64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_roundtrip() {
        for c in [
            1020, 1021, 1022, 1023, 1024, 1030, 1031, 1032, 1033, 1034, 1035, 1036, 9999,
        ] {
            assert_eq!(ErrorCode::from_i64(c).as_i64(), c);
        }
        assert_eq!(ErrorCode::from_i64(1024), ErrorCode::Unknown(1024));
    }
}
