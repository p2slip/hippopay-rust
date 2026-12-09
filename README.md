# hippopay-rust

Unofficial Rust client for the [HippoPay Slip API](https://docs.slip.hippopay.io/#overview): verify Thai bank transfer slips via QR code, with typed responses and error codes.

It covers everything in the public docs:

| Endpoint | Rust | Notes |
| --- | --- | --- |
| `POST /api/v1/verify` | `Client::verify` | 1 credit per successful verification; failed ones are free |
| `POST /api/v1/usage` | `Client::usage` | Free; 30 requests/min; Asia/Bangkok days, max 92-day range |
| Bank code table (18 entries) | `Bank`, `BANKS` | `011` and `074` both map to `Bank::Ttb` |
| Error codes 1020–1023, 1030–1036 | `ErrorCode`, `ApiError` | plus the HTTP-200 verification-network error with no code |

There are async (`hippopay::Client`) and blocking (`hippopay::blocking::Client`, feature `blocking`) clients.

## Install

```toml
[dependencies]
hippopay = { git = "https://github.com/p2slip/hippopay-rust" }
# or, for the synchronous client:
# hippopay = { git = "https://github.com/p2slip/hippopay-rust", features = ["blocking"] }
```

| Feature | Default | Description |
| --- | --- | --- |
| `rustls` | yes | TLS via rustls |
| `native-tls` | no | TLS via the platform stack (needs OpenSSL headers on Linux) |
| `blocking` | no | `hippopay::blocking::Client` |

## Usage

The base URL is issued together with your API key. `Client::from_env()` reads `HIPPOPAY_BASE_URL` and `HIPPOPAY_API_KEY`.

```rust
use hippopay::{Bank, Client, Error};

#[tokio::main]
async fn main() -> hippopay::Result<()> {
    let client = Client::new("https://api.example.com", "your_api_key")?;

    match client.verify("0041000600000101030040220015278220959BPP134195102TH9104B31B").await {
        Ok(slip) => {
            let d = &slip.data;
            println!("ref {} amount {} satang", d.transaction_id, d.amount_satang());
            println!("{} -> {}", d.sender_name, d.receiver_name);
            if d.receiver_bank() == Some(Bank::Ktb) {
                // ...
            }
        }
        // Bank network down, timeout or malformed QR: HTTP 200, no code, no credit used.
        Err(Error::Api(e)) if e.is_verification_failure() => eprintln!("not verified: {}", e.message),
        Err(Error::Api(e)) if e.is_insufficient_funds() => eprintln!("out of credits"),
        Err(e) => return Err(e),
    }
    Ok(())
}
```

Usage report:

```rust
use hippopay::{chrono::NaiveDate, UsageRequest};

let req = UsageRequest::range(
    NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
    NaiveDate::from_ymd_opt(2026, 11, 24).unwrap(),
)
.daily(); // groupBy: "day"

let usage = client.usage(&req).await?;
println!("credits used: {}", usage.counts.usage);
for day in &usage.daily {
    println!("{} {}", day.date, day.counts.total);
}
```

`UsageRequest::new()` sends `{}`, which the server reads as "first of this month to today".

## Behaviour worth knowing

- **Branch on `status`, not HTTP status.** `/verify` reports failures inside the verification network with HTTP 200 and `{"status":"error","message":...}` (no `code`). The client handles this and returns `Error::Api` with `code == None`.
- **No automatic retries.** The docs say `/verify` has no idempotency: sending the same QR twice performs two verifications and may use two credits. (The `/usage` docs mention "duplicated" slips answered from cache for free; the two sections disagree, so the client stays conservative.) `Error::is_retryable()` tells you when a retry is reasonable (429/1035, 503/1036, 5xx, timeouts, connection errors).
- **Money.** `SlipData::amount` is an `f64` as the API sends it. Use `SlipData::amount_satang()` for exact integer comparisons; it reads the decimal string in `rawData.amount` when present.
- **Banks.** Map on the code: `receiverBankCode` can be empty, `000` or unlisted, and `receiverBank` can be `null`. `SlipData::sender_bank()` / `receiver_bank()` return `Option<Bank>`.
- **`rawData`** is the unmodified upstream payload and is kept as `serde_json::Value`. `SlipData::raw()` gives a lenient typed view (`RawData`), handling `proxy` / `account` arriving as either an object or a string.
- **Timeouts.** The server gives the bank network 10 seconds; the client's default total timeout is 15 seconds (`ClientBuilder::timeout`).
- **Error code 1024** is listed by the docs as an auth error but not defined. It is surfaced as `ErrorCode::Unknown(1024)` and counted by `ApiError::is_auth_error()`.
- The API key is redacted from `Debug` output.

## Examples

```bash
HIPPOPAY_BASE_URL=https://... HIPPOPAY_API_KEY=... cargo run --example verify -- '<qr payload>'
```

```bash
HIPPOPAY_BASE_URL=https://... HIPPOPAY_API_KEY=... cargo run --example usage -- 2026-11-01 2026-11-24
```

```bash
HIPPOPAY_BASE_URL=https://... HIPPOPAY_API_KEY=... cargo run --features blocking --example blocking_verify -- '<qr payload>'
```

## Tests

```bash
cargo test --features blocking
```

The integration tests run against a mock server using the example bodies from the docs and the official Postman collection, including every documented error.

## License

MIT
