//! Verify a slip QR code.
//!
//! ```bash
//! HIPPOPAY_BASE_URL=https://... HIPPOPAY_API_KEY=... cargo run --example verify -- '<qr payload>'
//! ```

use hippopay::{Client, Error};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let qrcode = std::env::args()
        .nth(1)
        .ok_or("usage: verify <qr payload>")?;
    let client = Client::from_env()?;

    match client.verify(qrcode).await {
        Ok(slip) => {
            let d = &slip.data;
            println!("{}", slip.message);
            println!("transaction : {}", d.transaction_id);
            println!(
                "amount      : {:.2} THB ({} satang)",
                d.amount,
                d.amount_satang()
            );
            println!("date/time   : {}", d.date_time);
            println!(
                "sender      : {} / {} [{}]",
                d.sender_name,
                d.sender_name_en,
                d.sender_bank()
                    .map_or("unknown bank".into(), |b| b.name_en().to_string()),
            );
            println!(
                "receiver    : {} / {} [{}]",
                d.receiver_name,
                d.receiver_name_en,
                d.receiver_bank()
                    .map_or("unknown bank".into(), |b| b.name_en().to_string()),
            );
            if let Some(pp) = &d.receiver_promptpay {
                println!(
                    "promptpay   : {pp} ({})",
                    d.receiver_proxy_type.as_deref().unwrap_or("?")
                );
            }
        }
        Err(Error::Api(e)) if e.is_verification_failure() => {
            eprintln!("slip not verified (no credit used): {}", e.message);
            std::process::exit(2);
        }
        Err(Error::Api(e)) if e.is_insufficient_funds() => {
            eprintln!("out of credits");
            std::process::exit(3);
        }
        Err(e) => return Err(e.into()),
    }
    Ok(())
}
