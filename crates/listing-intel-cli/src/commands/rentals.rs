//! `rentals` — summarize the agent's rental CSV export.

use std::path::PathBuf;

use listing_intel_core::{
    Error, RentalCsvSource, RentalsOptions, RentalsReport, Result, analyze_rentals,
};

/// Everything the `rentals` subcommand accepts.
#[derive(Debug, Clone)]
pub struct RentalsArgs {
    pub csv: PathBuf,
    pub subject_address: Option<String>,
    pub json: bool,
}

pub fn run(args: RentalsArgs) -> Result<()> {
    let report = load(&args)?;

    if args.json {
        println!("{}", to_json(&report)?);
    } else {
        print_human(&report);
    }
    Ok(())
}

fn load(args: &RentalsArgs) -> Result<RentalsReport> {
    let source = RentalCsvSource::new(args.csv.clone());
    let options = RentalsOptions {
        subject_address: args.subject_address.clone(),
    };
    analyze_rentals(&source, &options)
}

fn to_json(report: &RentalsReport) -> Result<String> {
    serde_json::to_string_pretty(report).map_err(|error| Error::BadInput(error.to_string()))
}

fn print_human(report: &RentalsReport) {
    println!("{}", report.summary_line());
    println!();

    print_rentals(report);

    println!();
    println!("Gaps:");
    if report.gaps.is_empty() {
        println!("  none");
    } else {
        for gap in &report.gaps {
            println!("  - {}", gap.message);
        }
    }
}

fn print_rentals(report: &RentalsReport) {
    println!("Rentals");
    println!(
        "  {:<22} {:>10} {:>4} {:>5} {:>7} {:>10}  Date",
        "Address", "Rent", "Beds", "Baths", "Sqft", "Rent/sqft"
    );
    if report.comps.is_empty() {
        println!("  none");
        return;
    }
    for comp in &report.comps {
        let rent_per_sqft = match comp.sqft {
            Some(sqft) if sqft > 0.0 => dollars(comp.rent / sqft),
            _ => "-".to_string(),
        };
        println!(
            "  {:<22} {:>10} {:>4} {:>5} {:>7} {:>10}  {}",
            truncate(&comp.address, 22),
            dollars(comp.rent),
            number(comp.beds),
            number(comp.baths),
            numbers(comp.sqft),
            rent_per_sqft,
            comp.date.as_deref().unwrap_or("-"),
        );
    }
}

fn truncate(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        value.to_string()
    } else {
        value
            .chars()
            .take(width.saturating_sub(1))
            .collect::<String>()
            + "…"
    }
}

fn with_commas(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    if value < 0 { format!("-{out}") } else { out }
}

fn dollars(value: f64) -> String {
    let cents = (value * 100.0).round() as i64;
    let whole = cents / 100;
    let fraction = (cents % 100).abs();
    if fraction == 0 {
        format!("${}", with_commas(whole))
    } else {
        format!("${}.{fraction:02}", with_commas(whole))
    }
}

fn number(value: Option<f64>) -> String {
    value.map(fmt_number).unwrap_or_else(|| "-".to_string())
}

fn numbers(value: Option<f64>) -> String {
    value
        .map(|value| with_commas(value.round() as i64))
        .unwrap_or_else(|| "-".to_string())
}

fn fmt_number(value: f64) -> String {
    if (value - value.round()).abs() < 0.005 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.2}")
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn sample_report() -> RentalsReport {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rentals/sample.csv");
        load(&RentalsArgs {
            csv: path,
            subject_address: Some("1 Sample Road".to_string()),
            json: false,
        })
        .expect("sample rentals")
    }

    #[test]
    fn json_matches_the_report_struct() {
        let report = sample_report();
        let value: serde_json::Value =
            serde_json::from_str(&to_json(&report).expect("json")).expect("parse");
        let expected = serde_json::to_value(&report).expect("report value");

        assert_eq!(value, expected);
        assert_eq!(value["count"], 2);
        assert_eq!(value["median_rent"], 2350.0);
        assert_eq!(value["min_rent"], 2200.0);
        assert_eq!(value["max_rent"], 2500.0);
        for key in [
            "count",
            "median_rent",
            "mean_rent",
            "rent_per_sqft",
            "min_rent",
            "max_rent",
            "comps",
            "gaps",
        ] {
            assert!(value.get(key).is_some(), "missing key {key}");
        }
    }

    #[test]
    fn the_command_summary_matches_the_sample() {
        let summary = sample_report().summary_line();

        assert!(summary.contains("Count 2"), "{summary}");
        assert!(summary.contains("$2,350"), "{summary}");
        assert!(summary.contains("$2,200 to $2,500"), "{summary}");
    }
}
