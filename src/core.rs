//! Transport-independent pieces shared by the async and blocking clients.

use std::fmt;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde_json::Value;
use url::Url;

use crate::error::{ApiError, Error, ErrorCode, Result};
use crate::types::{Usage, VerifyResponse};

/// Header carrying the API key.
pub const API_KEY_HEADER: &str = "x-api-key";
/// Environment variable read by `from_env` for the base URL.
pub const ENV_BASE_URL: &str = "HIPPOPAY_BASE_URL";
/// Environment variable read by `from_env` for the API key.
pub const ENV_API_KEY: &str = "HIPPOPAY_API_KEY";
/// Default whole-request timeout. The server gives the verification network
/// 10 seconds, so this leaves headroom (the docs' Python example uses 15s).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(15);

pub(crate) const VERIFY_PATH: &str = "api/v1/verify";
pub(crate) const USAGE_PATH: &str = "api/v1/usage";

const USER_AGENT: &str = concat!("hippopay-rust/", env!("CARGO_PKG_VERSION"));
const MAX_BODY_IN_ERROR: usize = 512;

/// Validated settings shared by both clients.
#[derive(Clone)]
pub(crate) struct Config {
    pub verify_url: Url,
    pub usage_url: Url,
    pub api_key: String,
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("verify_url", &self.verify_url.as_str())
            .field("usage_url", &self.usage_url.as_str())
            .field("api_key", &"<redacted>")
            .finish()
    }
}

impl Config {
    pub fn new(base_url: &str, api_key: String) -> Result<Self> {
        let base = normalize_base_url(base_url)?;
        if api_key.trim().is_empty() {
            return Err(Error::Config("api key must not be empty".into()));
        }
        Ok(Self {
            verify_url: base
                .join(VERIFY_PATH)
                .map_err(|e| Error::Config(e.to_string()))?,
            usage_url: base
                .join(USAGE_PATH)
                .map_err(|e| Error::Config(e.to_string()))?,
            api_key,
        })
    }
}

/// Parses the base URL, ensures it ends with `/`, and strips a trailing
/// `/api/v1` so both `https://host` and `https://host/api/v1` work.
fn normalize_base_url(base_url: &str) -> Result<Url> {
    let mut url = Url::parse(base_url.trim())
        .map_err(|e| Error::Config(format!("invalid base url {base_url:?}: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::Config(format!(
            "base url must be http or https, got {:?}",
            url.scheme()
        )));
    }
    if url.cannot_be_a_base() {
        return Err(Error::Config(format!("invalid base url {base_url:?}")));
    }
    url.set_query(None);
    url.set_fragment(None);
    let mut path = url.path().trim_end_matches('/').to_owned();
    for suffix in ["/api/v1/verify", "/api/v1/usage", "/api/v1"] {
        if let Some(stripped) = path.strip_suffix(suffix) {
            path = stripped.to_owned();
            break;
        }
    }
    path.push('/');
    url.set_path(&path);
    Ok(url)
}

/// Builder for [`Client`](crate::Client) and, with the `blocking` feature,
/// [`blocking::Client`](crate::blocking::Client).
///
/// ```no_run
/// # fn main() -> hippopay::Result<()> {
/// let client = hippopay::Client::builder()
///     .base_url("https://api.example.com")
///     .api_key("your_api_key")
///     .timeout(std::time::Duration::from_secs(20))
///     .build()?;
/// # Ok(()) }
/// ```
#[derive(Clone, Default)]
pub struct ClientBuilder {
    pub(crate) base_url: Option<String>,
    pub(crate) api_key: Option<String>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) connect_timeout: Option<Duration>,
    pub(crate) user_agent: Option<String>,
    pub(crate) http: Option<reqwest::Client>,
}

impl fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientBuilder")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("timeout", &self.timeout)
            .field("connect_timeout", &self.connect_timeout)
            .field("user_agent", &self.user_agent)
            .field("http", &self.http.is_some())
            .finish()
    }
}

impl ClientBuilder {
    /// An empty builder. [`base_url`](Self::base_url) and
    /// [`api_key`](Self::api_key) must be set before building.
    pub fn new() -> Self {
        Self::default()
    }

    /// Seeds the base URL and API key from `HIPPOPAY_BASE_URL` and
    /// `HIPPOPAY_API_KEY` (if set).
    pub fn from_env(mut self) -> Self {
        if let Ok(v) = std::env::var(ENV_BASE_URL) {
            self.base_url = Some(v);
        }
        if let Ok(v) = std::env::var(ENV_API_KEY) {
            self.api_key = Some(v);
        }
        self
    }

    /// The base URL issued with your API key, e.g. `https://api.example.com`.
    /// A trailing `/api/v1` is accepted and stripped.
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = Some(base_url.into());
        self
    }

    /// Your API key, sent as the `x-api-key` header.
    pub fn api_key(mut self, api_key: impl Into<String>) -> Self {
        self.api_key = Some(api_key.into());
        self
    }

    /// Whole-request timeout (default [`DEFAULT_TIMEOUT`], 15 seconds).
    /// Ignored when a custom [`http_client`](Self::http_client) is supplied.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Connection timeout. Ignored when a custom
    /// [`http_client`](Self::http_client) is supplied.
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = Some(timeout);
        self
    }

    /// Overrides the `User-Agent` header. Ignored when a custom
    /// [`http_client`](Self::http_client) is supplied.
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = Some(user_agent.into());
        self
    }

    /// Uses a preconfigured `reqwest::Client` (async client only).
    pub fn http_client(mut self, http: reqwest::Client) -> Self {
        self.http = Some(http);
        self
    }

    pub(crate) fn config(&self) -> Result<Config> {
        let base_url = self.base_url.as_deref().ok_or_else(|| {
            Error::Config(format!("base url is required (or set {ENV_BASE_URL})"))
        })?;
        let api_key = self
            .api_key
            .clone()
            .ok_or_else(|| Error::Config(format!("api key is required (or set {ENV_API_KEY})")))?;
        Config::new(base_url, api_key)
    }

    pub(crate) fn effective_timeout(&self) -> Duration {
        self.timeout.unwrap_or(DEFAULT_TIMEOUT)
    }

    pub(crate) fn effective_user_agent(&self) -> &str {
        self.user_agent.as_deref().unwrap_or(USER_AGENT)
    }

    /// Builds the async [`Client`](crate::Client).
    pub fn build(self) -> Result<crate::Client> {
        crate::Client::from_builder(self)
    }

    /// Builds the [`blocking::Client`](crate::blocking::Client).
    #[cfg(feature = "blocking")]
    pub fn build_blocking(self) -> Result<crate::blocking::Client> {
        crate::blocking::Client::from_builder(self)
    }
}

pub(crate) fn validate_qrcode(qrcode: &str) -> Result<()> {
    if qrcode.trim().is_empty() {
        return Err(Error::Config("qrcode must not be empty".into()));
    }
    Ok(())
}

/// Interprets a `/verify` response.
pub(crate) fn parse_verify(status: u16, body: &[u8]) -> Result<VerifyResponse> {
    let value = parse_envelope(status, body)?;
    decode(status, value)
}

/// Interprets a `/usage` response.
pub(crate) fn parse_usage(status: u16, body: &[u8]) -> Result<Usage> {
    let mut value = parse_envelope(status, body)?;
    let data = value
        .get_mut("data")
        .map(Value::take)
        .unwrap_or(Value::Null);
    decode(status, data)
}

fn decode<T: DeserializeOwned>(status: u16, value: Value) -> Result<T> {
    serde_json::from_value(value).map_err(|source| Error::Decode { status, source })
}

/// Parses the body and branches on its `status` field (not on the HTTP status,
/// since `/verify` reports verification-network failures with HTTP 200).
/// Returns the whole JSON body on `"success"`.
fn parse_envelope(status: u16, body: &[u8]) -> Result<Value> {
    let unexpected = || Error::UnexpectedResponse {
        status,
        body: truncate(body),
    };
    let value: Value = serde_json::from_slice(body).map_err(|_| unexpected())?;
    match value.get("status").and_then(Value::as_str) {
        Some(s) if s.eq_ignore_ascii_case("success") => Ok(value),
        Some(s) if s.eq_ignore_ascii_case("error") => Err(api_error(status, &value).into()),
        _ if value.get("code").is_some() && !(200..300).contains(&status) => {
            Err(api_error(status, &value).into())
        }
        _ => Err(unexpected()),
    }
}

fn api_error(status: u16, value: &Value) -> ApiError {
    let code = value.get("code").and_then(|c| match c {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    });
    let message = value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    ApiError {
        http_status: status,
        code: code.map(ErrorCode::from_i64),
        message,
    }
}

fn truncate(body: &[u8]) -> String {
    let s = String::from_utf8_lossy(body);
    if s.len() <= MAX_BODY_IN_ERROR {
        return s.into_owned();
    }
    let mut end = MAX_BODY_IN_ERROR;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_variants() {
        for (input, verify) in [
            (
                "https://api.example.com",
                "https://api.example.com/api/v1/verify",
            ),
            (
                "https://api.example.com/",
                "https://api.example.com/api/v1/verify",
            ),
            (
                "https://api.example.com/api/v1",
                "https://api.example.com/api/v1/verify",
            ),
            (
                "https://api.example.com/api/v1/",
                "https://api.example.com/api/v1/verify",
            ),
            (
                "https://api.example.com/api/v1/verify",
                "https://api.example.com/api/v1/verify",
            ),
            ("https://x.io/prefix", "https://x.io/prefix/api/v1/verify"),
            (
                "http://localhost:8080?a=b",
                "http://localhost:8080/api/v1/verify",
            ),
        ] {
            let c = Config::new(input, "k".into()).unwrap();
            assert_eq!(c.verify_url.as_str(), verify, "{input}");
            assert!(c.usage_url.as_str().ends_with("/api/v1/usage"));
        }
        assert!(Config::new("ftp://x", "k".into()).is_err());
        assert!(Config::new("not a url", "k".into()).is_err());
        assert!(Config::new("https://x", " ".into()).is_err());
    }

    #[test]
    fn config_debug_redacts_key() {
        let c = Config::new("https://x", "secret-key".into()).unwrap();
        assert!(!format!("{c:?}").contains("secret-key"));
        let b = ClientBuilder::new().api_key("secret-key");
        assert!(!format!("{b:?}").contains("secret-key"));
    }

    #[test]
    fn envelope_non_json() {
        let e = parse_verify(502, b"<html>bad gateway</html>").unwrap_err();
        assert!(matches!(e, Error::UnexpectedResponse { status: 502, .. }));
        assert!(e.is_retryable());
    }

    #[test]
    fn envelope_error_without_code_on_200() {
        let e = parse_verify(
            200,
            br#"{"status":"error","message":"verification service timed out"}"#,
        )
        .unwrap_err();
        let api = e.as_api().unwrap();
        assert!(api.is_verification_failure());
        assert_eq!(api.code, None);
        assert_eq!(api.message, "verification service timed out");
    }

    #[test]
    fn envelope_string_code() {
        let e = parse_usage(
            429,
            br#"{"status":"error","code":"1035","message":"too many requests"}"#,
        )
        .unwrap_err();
        assert_eq!(e.code(), Some(ErrorCode::RateLimited));
        assert!(e.is_retryable());
    }

    #[test]
    fn truncate_respects_char_boundary() {
        let body = "ก".repeat(400);
        let t = truncate(body.as_bytes());
        assert!(t.ends_with('…'));
    }
}
