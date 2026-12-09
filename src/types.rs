//! Request and response types for `/api/v1/verify` and `/api/v1/usage`.

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::bank::Bank;

/// Deserializes a string that may be `null` or missing as `""`.
fn nullable_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(d)?.unwrap_or_default())
}

/// Deserializes an optional string, mapping `""` to `None`.
fn non_empty_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|s| !s.is_empty()))
}

// ---------------------------------------------------------------------------
// /verify
// ---------------------------------------------------------------------------

/// Body of `POST /api/v1/verify`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyRequest {
    /// The raw QR code payload read from the bank slip.
    pub qrcode: String,
}

impl VerifyRequest {
    /// Creates a request for the given QR payload.
    pub fn new(qrcode: impl Into<String>) -> Self {
        Self {
            qrcode: qrcode.into(),
        }
    }
}

/// Successful response of `POST /api/v1/verify`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyResponse {
    /// The parsed transaction.
    pub data: SlipData,
    /// Human-readable result message, e.g. `"Bank slip QR code verified successfully"`.
    #[serde(default, deserialize_with = "nullable_string")]
    pub message: String,
    /// The QR code as returned by the API.
    #[serde(default, deserialize_with = "nullable_string")]
    pub qrcode: String,
}

/// Transaction details of a verified slip.
///
/// Account names and numbers arrive already masked by the bank network.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SlipData {
    /// Transaction amount in baht, e.g. `100.38`.
    ///
    /// For exact comparisons use [`SlipData::amount_satang`].
    pub amount: f64,
    /// ISO 8601 date and time with timezone, e.g. `"2025-10-05T22:09:59+07:00"`.
    /// See [`SlipData::date_time`].
    #[serde(default, deserialize_with = "nullable_string")]
    pub date_time: String,
    /// Unix timestamp in seconds.
    pub timestamp: i64,
    /// Unique transaction identifier (bank transaction reference).
    pub transaction_id: String,

    /// Masked sender account number, e.g. `"xxxxx1234x"`.
    #[serde(default, deserialize_with = "nullable_string")]
    pub sender_bank_account_number: String,
    /// Sender's name in Thai.
    #[serde(default, deserialize_with = "nullable_string")]
    pub sender_name: String,
    /// Sender's name in English.
    #[serde(default, deserialize_with = "nullable_string", rename = "senderNameEN")]
    pub sender_name_en: String,
    /// Sender's bank short name, e.g. `"KBANK"`.
    #[serde(default, deserialize_with = "non_empty_string")]
    pub sender_bank: Option<String>,
    /// Sender's bank code, e.g. `"004"`.
    #[serde(default, deserialize_with = "nullable_string")]
    pub sender_bank_code: String,

    /// Masked receiver account number.
    #[serde(default, deserialize_with = "nullable_string")]
    pub receiver_bank_account_number: String,
    /// Receiver's name in Thai.
    #[serde(default, deserialize_with = "nullable_string")]
    pub receiver_name: String,
    /// Receiver's name in English.
    #[serde(
        default,
        deserialize_with = "nullable_string",
        rename = "receiverNameEN"
    )]
    pub receiver_name_en: String,
    /// Receiver's bank short name, e.g. `"KTB"`. Can be `null`.
    #[serde(default, deserialize_with = "non_empty_string")]
    pub receiver_bank: Option<String>,
    /// Receiver's bank code, e.g. `"006"`. Can be empty, `"000"` or an unlisted code.
    #[serde(default, deserialize_with = "nullable_string")]
    pub receiver_bank_code: String,
    /// Receiver's PromptPay identifier (masked).
    #[serde(default, deserialize_with = "non_empty_string")]
    pub receiver_promptpay: Option<String>,
    /// Receiver proxy type, e.g. `"NATID"` (national ID), `"MSISDN"` (phone).
    #[serde(default, deserialize_with = "non_empty_string")]
    pub receiver_proxy_type: Option<String>,

    /// Unmodified response from the verification service. See [`SlipData::raw`]
    /// for a typed view.
    #[serde(default)]
    pub raw_data: Value,
}

impl SlipData {
    /// Parses [`date_time`](Self::date_time) as an RFC 3339 timestamp.
    pub fn date_time(&self) -> Result<DateTime<FixedOffset>, chrono::ParseError> {
        DateTime::parse_from_rfc3339(&self.date_time)
    }

    /// The amount in satang (1/100 baht) as an exact integer.
    ///
    /// Uses the decimal string in `rawData.amount` when present, falling back
    /// to rounding [`amount`](Self::amount).
    pub fn amount_satang(&self) -> i64 {
        self.raw_data
            .get("amount")
            .and_then(Value::as_str)
            .and_then(parse_satang)
            .unwrap_or_else(|| (self.amount * 100.0).round() as i64)
    }

    /// The sender's bank, resolved from the code first and then the name.
    pub fn sender_bank(&self) -> Option<Bank> {
        Bank::resolve(Some(&self.sender_bank_code), self.sender_bank.as_deref())
    }

    /// The receiver's bank, resolved from the code first and then the name.
    ///
    /// `None` when the code is empty, `000` or unknown and the name is missing.
    pub fn receiver_bank(&self) -> Option<Bank> {
        Bank::resolve(
            Some(&self.receiver_bank_code),
            self.receiver_bank.as_deref(),
        )
    }

    /// A typed, lenient view of [`raw_data`](Self::raw_data). Returns `None`
    /// only if `rawData` is not a JSON object.
    pub fn raw(&self) -> Option<RawData> {
        RawData::from_value(&self.raw_data)
    }
}

/// Parses a non-negative decimal string like `"100.38"` or `"1,250.5"` into satang.
fn parse_satang(s: &str) -> Option<i64> {
    let s: String = s.trim().chars().filter(|c| *c != ',').collect();
    let (whole, frac) = match s.split_once('.') {
        Some((w, f)) => (w, f),
        None => (s.as_str(), ""),
    };
    if whole.is_empty() && frac.is_empty() {
        return None;
    }
    if !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if frac.len() > 2 && frac[2..].bytes().any(|b| b != b'0') {
        return None; // sub-satang precision: let the caller fall back
    }
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let mut cents = frac
        .bytes()
        .take(2)
        .fold(0i64, |acc, b| acc * 10 + i64::from(b - b'0'));
    if frac.len() == 1 {
        cents *= 10;
    }
    whole.checked_mul(100)?.checked_add(cents)
}

/// Typed view of `rawData`, the verbatim payload from the verification service.
///
/// Every field is optional because the API forwards this object unchanged and
/// its shape is not guaranteed. Fields not listed here are kept in
/// [`extra`](Self::extra).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawData {
    /// Amount as a decimal string, e.g. `"100.38"`.
    pub amount: Option<String>,
    /// Transaction date as `YYYYMMDD`.
    pub trans_date: Option<String>,
    /// Transaction time as `HH:mm:ss`.
    pub trans_time: Option<String>,
    /// Transaction reference.
    pub trans_ref: Option<String>,
    /// Country code, e.g. `"TH"`.
    pub country_code: Option<String>,
    /// Sending bank code.
    pub sending_bank: Option<String>,
    /// Receiving bank code.
    pub receiving_bank: Option<String>,
    /// Sender details.
    pub sender: Option<RawParty>,
    /// Receiver details.
    pub receiver: Option<RawParty>,
    /// All other fields.
    pub extra: serde_json::Map<String, Value>,
}

impl RawData {
    /// Builds a [`RawData`] from a JSON value. Returns `None` if it is not an object.
    pub fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let mut extra = obj.clone();
        let mut take_str = |k: &str| extra.remove(k).and_then(|v| value_to_string(&v));
        let amount = take_str("amount");
        let trans_date = take_str("transDate");
        let trans_time = take_str("transTime");
        let trans_ref = take_str("transRef");
        let country_code = take_str("countryCode");
        let sending_bank = take_str("sendingBank");
        let receiving_bank = take_str("receivingBank");
        let sender = extra
            .remove("sender")
            .as_ref()
            .and_then(RawParty::from_value);
        let receiver = extra
            .remove("receiver")
            .as_ref()
            .and_then(RawParty::from_value);
        Some(Self {
            amount,
            trans_date,
            trans_time,
            trans_ref,
            country_code,
            sending_bank,
            receiving_bank,
            sender,
            receiver,
            extra,
        })
    }

    /// `transDate` parsed as a date.
    pub fn date(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(self.trans_date.as_deref()?, "%Y%m%d").ok()
    }

    /// `transTime` parsed as a time.
    pub fn time(&self) -> Option<NaiveTime> {
        NaiveTime::parse_from_str(self.trans_time.as_deref()?, "%H:%M:%S").ok()
    }

    /// `amount` parsed into satang.
    pub fn amount_satang(&self) -> Option<i64> {
        parse_satang(self.amount.as_deref()?)
    }
}

/// Sender or receiver inside [`RawData`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RawParty {
    /// Display name.
    pub display_name: Option<String>,
    /// Name.
    pub name: Option<String>,
    /// PromptPay proxy, if any.
    pub proxy: Option<RawAccount>,
    /// Bank account, if any.
    pub account: Option<RawAccount>,
    /// All other fields.
    pub extra: serde_json::Map<String, Value>,
}

impl RawParty {
    fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let mut extra = obj.clone();
        let display_name = extra
            .remove("displayName")
            .and_then(|v| value_to_string(&v));
        let name = extra.remove("name").and_then(|v| value_to_string(&v));
        let proxy = extra
            .remove("proxy")
            .and_then(|v| RawAccount::from_value(&v));
        let account = extra
            .remove("account")
            .and_then(|v| RawAccount::from_value(&v));
        Some(Self {
            display_name,
            name,
            proxy,
            account,
            extra,
        })
    }
}

/// An account or proxy reference inside [`RawParty`].
///
/// The service sends either `{"type": "...", "value": "..."}` or a plain
/// string; empty strings and `null` become `None` on the parent.
#[derive(Debug, Clone, PartialEq)]
pub enum RawAccount {
    /// `{"type": ..., "value": ...}`.
    Typed {
        /// Type, e.g. `"NATID"`, `"MSISDN"`, `"BANKAC"`.
        kind: String,
        /// Value (usually masked).
        value: String,
    },
    /// A plain string.
    Text(String),
    /// Any other JSON shape.
    Other(Value),
}

impl RawAccount {
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Null => None,
            Value::String(s) if s.is_empty() => None,
            Value::String(s) => Some(Self::Text(s.clone())),
            Value::Object(o) => {
                let kind = o.get("type").and_then(value_to_string);
                let val = o.get("value").and_then(value_to_string);
                match (kind, val) {
                    (Some(kind), Some(value)) => Some(Self::Typed { kind, value }),
                    _ => Some(Self::Other(value.clone())),
                }
            }
            other => Some(Self::Other(other.clone())),
        }
    }

    /// The account/proxy value, regardless of shape.
    pub fn value(&self) -> Option<&str> {
        match self {
            Self::Typed { value, .. } | Self::Text(value) => Some(value),
            Self::Other(_) => None,
        }
    }

    /// The type, if the reference was typed.
    pub fn kind(&self) -> Option<&str> {
        match self {
            Self::Typed { kind, .. } => Some(kind),
            _ => None,
        }
    }
}

fn value_to_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// /usage
// ---------------------------------------------------------------------------

/// Maximum date range accepted by `/usage`, in days.
pub const MAX_USAGE_RANGE_DAYS: i64 = 92;

/// Breakdown granularity for `/usage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum GroupBy {
    /// Add a per-day breakdown in [`Usage::daily`].
    Day,
}

/// Body of `POST /api/v1/usage`. All fields are optional.
///
/// Dates are Asia/Bangkok calendar days and both ends are inclusive.
///
/// ```
/// use chrono::NaiveDate;
/// use hippopay::UsageRequest;
///
/// let req = UsageRequest::new()
///     .from_date(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap())
///     .to_date(NaiveDate::from_ymd_opt(2026, 11, 24).unwrap())
///     .daily();
/// assert_eq!(
///     serde_json::to_string(&req).unwrap(),
///     r#"{"from":"2026-11-01","to":"2026-11-24","groupBy":"day"}"#
/// );
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRequest {
    /// First day (inclusive). Default on the server: first day of the current month.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<NaiveDate>,
    /// Last day (inclusive). Default on the server: today. Cannot be in the future.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<NaiveDate>,
    /// Set to [`GroupBy::Day`] to get [`Usage::daily`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_by: Option<GroupBy>,
}

impl UsageRequest {
    /// An empty request: current month to date, no breakdown.
    pub fn new() -> Self {
        Self::default()
    }

    /// A request for an inclusive date range.
    pub fn range(from: NaiveDate, to: NaiveDate) -> Self {
        Self {
            from: Some(from),
            to: Some(to),
            group_by: None,
        }
    }

    /// Sets the first day (inclusive).
    pub fn from_date(mut self, date: NaiveDate) -> Self {
        self.from = Some(date);
        self
    }

    /// Sets the last day (inclusive).
    pub fn to_date(mut self, date: NaiveDate) -> Self {
        self.to = Some(date);
        self
    }

    /// Requests a per-day breakdown (`groupBy: "day"`).
    pub fn daily(mut self) -> Self {
        self.group_by = Some(GroupBy::Day);
        self
    }

    /// Checks the constraints the server enforces that can be checked without
    /// knowing today's date in Bangkok: `from <= to` (error 1031) and a range of
    /// at most [`MAX_USAGE_RANGE_DAYS`] days (error 1032).
    ///
    /// The client does not call this automatically; the server is the
    /// authority.
    pub fn validate(&self) -> Result<(), String> {
        if let (Some(from), Some(to)) = (self.from, self.to) {
            if from > to {
                return Err(format!("from ({from}) is after to ({to})"));
            }
            let days = (to - from).num_days() + 1;
            if days > MAX_USAGE_RANGE_DAYS {
                return Err(format!(
                    "range of {days} days exceeds {MAX_USAGE_RANGE_DAYS} days"
                ));
            }
        }
        Ok(())
    }
}

/// Successful response data of `POST /api/v1/usage`.
///
/// Results can be up to 60 seconds old.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// First day of the range.
    pub from: NaiveDate,
    /// Last day of the range.
    pub to: NaiveDate,
    /// Timezone the days are counted in (`"Asia/Bangkok"`).
    #[serde(default, deserialize_with = "nullable_string")]
    pub timezone: String,
    #[serde(flatten)]
    /// Totals for the whole range.
    pub counts: UsageCounts,
    /// One entry per day (including zero days) when [`GroupBy::Day`] was requested;
    /// empty otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub daily: Vec<DailyUsage>,
}

/// Request counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageCounts {
    /// All verify requests: `success + duplicated + failed`.
    #[serde(default)]
    pub total: u64,
    /// New slips verified successfully. Each used 1 credit.
    #[serde(default)]
    pub success: u64,
    /// Slips verified before, answered from cache. Free.
    #[serde(default)]
    pub duplicated: u64,
    /// Slips that could not be verified. No credit used.
    #[serde(default)]
    pub failed: u64,
    /// Credits used (same as `success`).
    #[serde(default)]
    pub usage: u64,
}

/// One day of a [`Usage`] breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyUsage {
    /// The day (Asia/Bangkok).
    pub date: NaiveDate,
    /// Counters for this day.
    #[serde(flatten)]
    pub counts: UsageCounts,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn satang() {
        assert_eq!(parse_satang("100.38"), Some(10038));
        assert_eq!(parse_satang("100.3"), Some(10030));
        assert_eq!(parse_satang("100"), Some(10000));
        assert_eq!(parse_satang("1,250.50"), Some(125050));
        assert_eq!(parse_satang(".5"), Some(50));
        assert_eq!(parse_satang("100.380"), Some(10038));
        assert_eq!(parse_satang("100.385"), None);
        assert_eq!(parse_satang("-1"), None);
        assert_eq!(parse_satang(""), None);
        assert_eq!(parse_satang("abc"), None);
    }

    #[test]
    fn usage_request_validate() {
        let d = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert!(UsageRequest::range(d(11, 1), d(11, 24)).validate().is_ok());
        assert!(UsageRequest::range(d(11, 2), d(11, 1)).validate().is_err());
        // 92 days inclusive is fine, 93 is not.
        assert!(UsageRequest::range(d(1, 1), d(4, 2)).validate().is_ok());
        assert!(UsageRequest::range(d(1, 1), d(4, 3)).validate().is_err());
        assert!(UsageRequest::new().validate().is_ok());
        assert_eq!(serde_json::to_string(&UsageRequest::new()).unwrap(), "{}");
    }

    #[test]
    fn raw_data_mixed_shapes() {
        let v: Value = serde_json::json!({
            "amount": "100.38",
            "transTime": "22:09:59",
            "transDate": "20251005",
            "transRef": "015278220959BPP13419",
            "countryCode": "TH",
            "sendingBank": "004",
            "receivingBank": "006",
            "receiver": {
                "proxy": { "type": "NATID", "value": "xxxxxxxxx5678" },
                "displayName": "บริษัท ร้านค้าตัวอย่าง จำกัด",
                "name": "SAMPLE STORE COMPANY LTD",
                "account": ""
            },
            "sender": {
                "proxy": "",
                "displayName": "นาย สมชาย ใจดี",
                "name": "MR. Somchai Jaidee",
                "account": { "type": "BANKAC", "value": "xxxxx1234x" }
            },
            "somethingNew": 1
        });
        let raw = RawData::from_value(&v).unwrap();
        assert_eq!(raw.amount_satang(), Some(10038));
        assert_eq!(raw.date(), NaiveDate::from_ymd_opt(2025, 10, 5));
        assert_eq!(raw.time(), NaiveTime::from_hms_opt(22, 9, 59));
        let recv = raw.receiver.unwrap();
        assert_eq!(recv.proxy.as_ref().unwrap().kind(), Some("NATID"));
        assert_eq!(recv.account, None);
        let send = raw.sender.unwrap();
        assert_eq!(send.proxy, None);
        assert_eq!(send.account.unwrap().value(), Some("xxxxx1234x"));
        assert_eq!(raw.extra.get("somethingNew"), Some(&Value::from(1)));
    }
}
