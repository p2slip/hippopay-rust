//! Verify a slip QR code with the blocking client.
//!
//! ```bash
//! HIPPOPAY_BASE_URL=https://... HIPPOPAY_API_KEY=... \
//!   cargo run --features blocking --example blocking_verify -- '<qr payload>'
//! ```

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let qrcode = std::env::args()
        .nth(1)
        .ok_or("usage: blocking_verify <qr payload>")?;
    let client = hippopay::blocking::Client::from_env()?;
    let slip = client.verify(qrcode)?;
    println!(
        "{} {:.2} THB  {} -> {}",
        slip.data.transaction_id, slip.data.amount, slip.data.sender_name, slip.data.receiver_name
    );
    Ok(())
}
