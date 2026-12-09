//! Print request counts for a date range, with a per-day breakdown.
//!
//! ```bash
//! HIPPOPAY_BASE_URL=https://... HIPPOPAY_API_KEY=... cargo run --example usage -- 2026-11-01 2026-11-24
//! ```

use hippopay::chrono::NaiveDate;
use hippopay::{Client, UsageRequest};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut req = UsageRequest::new().daily();
    if let Some(from) = args.next() {
        req = req.from_date(NaiveDate::parse_from_str(&from, "%Y-%m-%d")?);
    }
    if let Some(to) = args.next() {
        req = req.to_date(NaiveDate::parse_from_str(&to, "%Y-%m-%d")?);
    }
    req.validate()?;

    let client = Client::from_env()?;
    let usage = client.usage(&req).await?;

    println!("{} .. {} ({})", usage.from, usage.to, usage.timezone);
    println!(
        "{:<12} {:>7} {:>7} {:>7} {:>7} {:>7}",
        "date", "total", "success", "dup", "failed", "credits"
    );
    for day in &usage.daily {
        let c = day.counts;
        println!(
            "{:<12} {:>7} {:>7} {:>7} {:>7} {:>7}",
            day.date, c.total, c.success, c.duplicated, c.failed, c.usage
        );
    }
    let c = usage.counts;
    println!(
        "{:<12} {:>7} {:>7} {:>7} {:>7} {:>7}",
        "TOTAL", c.total, c.success, c.duplicated, c.failed, c.usage
    );
    Ok(())
}
