//! A synchronous client (requires the `blocking` feature).
//!
//! Like `reqwest::blocking`, this client must not be created or used from
//! inside an async runtime; use [`crate::Client`] there instead.

use crate::core::{self, API_KEY_HEADER, ClientBuilder, Config};
use crate::error::Result;
use crate::types::{Usage, UsageRequest, VerifyRequest, VerifyResponse};

/// Blocking client for the HippoPay Slip API. Same API as [`crate::Client`].
///
/// ```no_run
/// # fn main() -> hippopay::Result<()> {
/// let client = hippopay::blocking::Client::new("https://api.example.com", "your_api_key")?;
/// let slip = client.verify("0041000600000101030040220015278220959BPP134195102TH9104B31B")?;
/// println!("{} THB", slip.data.amount);
/// # Ok(()) }
/// ```
#[derive(Debug, Clone)]
pub struct Client {
    http: reqwest::blocking::Client,
    config: Config,
}

impl Client {
    /// Creates a client with default settings.
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Result<Self> {
        ClientBuilder::new()
            .base_url(base_url)
            .api_key(api_key)
            .build_blocking()
    }

    /// Creates a client from `HIPPOPAY_BASE_URL` and `HIPPOPAY_API_KEY`.
    pub fn from_env() -> Result<Self> {
        ClientBuilder::new().from_env().build_blocking()
    }

    /// Returns a [`ClientBuilder`]; finish it with
    /// [`build_blocking`](ClientBuilder::build_blocking).
    pub fn builder() -> ClientBuilder {
        ClientBuilder::new()
    }

    pub(crate) fn from_builder(builder: ClientBuilder) -> Result<Self> {
        let config = builder.config()?;
        let mut b = reqwest::blocking::Client::builder()
            .timeout(builder.effective_timeout())
            .user_agent(builder.effective_user_agent());
        if let Some(t) = builder.connect_timeout {
            b = b.connect_timeout(t);
        }
        Ok(Self {
            http: b.build()?,
            config,
        })
    }

    /// Verifies a slip QR code. See [`crate::Client::verify`].
    pub fn verify(&self, qrcode: impl Into<String>) -> Result<VerifyResponse> {
        self.verify_request(&VerifyRequest::new(qrcode))
    }

    /// Like [`verify`](Self::verify) but takes a prepared [`VerifyRequest`].
    pub fn verify_request(&self, request: &VerifyRequest) -> Result<VerifyResponse> {
        core::validate_qrcode(&request.qrcode)?;
        let (status, body) = self.post(&self.config.verify_url, request)?;
        core::parse_verify(status, &body)
    }

    /// Reports request counts for a date range. See [`crate::Client::usage`].
    pub fn usage(&self, request: &UsageRequest) -> Result<Usage> {
        let (status, body) = self.post(&self.config.usage_url, request)?;
        core::parse_usage(status, &body)
    }

    fn post<B: serde::Serialize + ?Sized>(
        &self,
        url: &url::Url,
        body: &B,
    ) -> Result<(u16, bytes::Bytes)> {
        let resp = self
            .http
            .post(url.clone())
            .header(API_KEY_HEADER, &self.config.api_key)
            .json(body)
            .send()?;
        let status = resp.status().as_u16();
        let body = resp.bytes()?;
        Ok((status, body))
    }
}
