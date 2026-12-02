//! `comps` — filter and summarize the agent's MLS CSV export.

use std::path::PathBuf;

use listing_intel_core::{
    ActiveReport, CompsOptions, CompsReport, CompsStats, CsvSource, Error, Result, analyze,
    load_active,
};

/// Everything the `comps` subcommand accepts.
#[derive(Debug, Clone)]
pub struct CompsArgs {
    pub csv: PathBuf,
    pub active_csv: Option<PathBuf>,
    pub subject_address: Option<String>,
    pub subject_sqft: Option<f64>,
    pub months: Option<u32>,
    pub as_of: Option<String>,
    pub json: bool,
}

pub fn run(args: CompsArgs) -> Result<()> {
    let source = CsvSource::new(args.csv);
    let options = CompsOptions {
        subject_address: args.subject_address,
        subject_sqft: args.subject_sqft,
        months: args.months,
        as_of: args.as_of,
    };
    let report = analyze(&source, &options)?;
    let active = args.active_csv.as_deref().map(load_active).transpose()?;

    if args.json {
        let json = match &active {
            Some(active) => serde_json::to_string_pretty(&serde_json::json!({
                "sold": &report,
                "active": active,
            })),
            None => serde_json::to_string_pretty(&report),
        }
        .map_err(|error| Error::BadInput(error.to_string()))?;
        println!("{json}");
    } else {
        print_human(&report, active.as_ref());
    }
    Ok(())
}

fn print_human(report: &CompsReport, active: Option<&ActiveReport>) {
    let counts = &report.counts;
    println!("Read: {}", counts.read);
    println!("Kept: {}", counts.kept);
    println!("Excluded (status): {}", counts.excluded_status);
    println!("Excluded (zero price): {}", counts.excluded_zero_price);
    println!(
        "Excluded (out of window): {}",
        counts.excluded_out_of_window
    );
    println!("Dropped (duplicate): {}", counts.dropped_duplicate);

    if let Some(subject) = &report.subject {
        println!();
        println!("Subject: {}", subject.comp.address);
        println!(
            "  Close date: {}",
            subject.comp.close_date.as_deref().unwrap_or("-")
        );
        println!("  Close price: {}", money(subject.comp.close_price));
        println!("  Living area: {}", sqft(subject.comp.sqft));
    }

    println!();
    print_stats(&report.stats);
    if let Some(range) = suggested_range(&report.stats) {
        println!("  {range}");
    }

    println!();
    if let Some(active) = active {
        print_active(active);
        println!();
    }
    print_comps(report);

    println!();
    println!("Gaps:");
    if report.gaps.is_empty() {
        println!("  none");
    } else {
        for gap in &report.gaps {
            println!("  - {}", gap.message);
        }
    }

    println!();
    match (report.window.start.as_deref(), report.window.months) {
        (Some(start), Some(months)) => println!(
            "Date window: {} to {} ({} months)",
            start, report.window.end, months
        ),
        _ => println!("Date window: all dates through {}", report.window.end),
    }
}

fn suggested_range(stats: &CompsStats) -> Option<String> {
    match (
        stats.lower_quartile_size_adjusted_price,
        stats.upper_quartile_size_adjusted_price,
        stats.median_size_adjusted_price,
    ) {
        (Some(low), Some(high), Some(median)) => Some(format!(
            "Suggested range (size-only): {} – {}; median {}. Not adjusted for condition, view, water, lot, or time; the agent must review.",
            money(low),
            money(high),
            money(median)
        )),
        _ => None,
    }
}

fn print_active(active: &ActiveReport) {
    let stats = &active.stats;
    println!("Active competition");
    println!("  Count: {}", stats.count);
    println!(
        "  Median list price: {}",
        money_option(stats.median_list_price)
    );
    println!(
        "  Median $/sqft: {}",
        dollars_option(stats.median_price_per_sqft)
    );
    println!("  Median DOM: {}", number_option(stats.median_dom));
    println!("  Median beds: {}", number_option(stats.median_beds));
    println!("  Median baths: {}", number_option(stats.median_baths));
    println!(
        "  Read: {}  Kept: {}  Excluded (status): {}  Excluded (zero price): {}  Dropped (duplicate): {}",
        active.counts.read,
        active.counts.kept,
        active.counts.excluded_status,
        active.counts.excluded_zero_price,
        active.counts.dropped_duplicate
    );
    for gap in &active.gaps {
        println!("  Gap: {}", gap.message);
    }
}

fn print_stats(stats: &CompsStats) {
    println!("Stats");
    println!("  Median price: {}", money_option(stats.median_price));
    println!("  Mean price: {}", money_option(stats.mean_price));
    println!("  Min price: {}", money_option(stats.min_price));
    println!("  Max price: {}", money_option(stats.max_price));
    println!(
        "  Median $/sqft: {}",
        dollars_option(stats.median_price_per_sqft)
    );
    println!(
        "  Lower quartile $/sqft: {}",
        dollars_option(stats.lower_quartile_price_per_sqft)
    );
    println!(
        "  Upper quartile $/sqft: {}",
        dollars_option(stats.upper_quartile_price_per_sqft)
    );
    println!("  Median DOM: {}", number_option(stats.median_dom));
    println!(
        "  Median list-to-sale: {}",
        ratio_option(stats.median_list_to_sale_ratio)
    );
    if let Some(label) = &stats.size_adjustment_label {
        println!(
            "  {label}: adjusted median {}",
            money_option(stats.median_size_adjusted_price)
        );
    }
}

fn print_comps(report: &CompsReport) {
    println!("Comps");
    println!(
        "  {:<22} {:<10} {:>11} {:>8} {:>4} {:>5} {:>7} {:>4}  Status",
        "Address", "Close date", "Price", "$/sqft", "Beds", "Baths", "Sqft", "DOM"
    );
    if report.comps.is_empty() {
        println!("  none");
        return;
    }
    for comp in &report.comps {
        let price_per_sqft = match comp.comp.sqft {
            Some(sqft) if sqft > 0.0 => dollars(comp.comp.close_price / sqft),
            _ => "-".to_string(),
        };
        println!(
            "  {:<22} {:<10} {:>11} {:>8} {:>4} {:>5} {:>7} {:>4}  {}",
            truncate(&comp.comp.address, 22),
            comp.comp.close_date.as_deref().unwrap_or("-"),
            money(comp.comp.close_price),
            price_per_sqft,
            number(comp.comp.beds),
            number(comp.comp.baths),
            sqft(comp.comp.sqft),
            comp.comp
                .dom
                .map(|dom| dom.to_string())
                .unwrap_or_else(|| "-".to_string()),
            comp.comp.status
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

fn money(value: f64) -> String {
    format!("${}", with_commas(value.round() as i64))
}

fn dollars(value: f64) -> String {
    if (value - value.round()).abs() < 0.005 {
        money(value)
    } else {
        format!("${value:.2}")
    }
}

fn money_option(value: Option<f64>) -> String {
    value.map(money).unwrap_or_else(|| "n/a".to_string())
}

fn dollars_option(value: Option<f64>) -> String {
    value.map(dollars).unwrap_or_else(|| "n/a".to_string())
}

fn number(value: Option<f64>) -> String {
    value.map(fmt_number).unwrap_or_else(|| "-".to_string())
}

fn number_option(value: Option<f64>) -> String {
    value.map(fmt_number).unwrap_or_else(|| "n/a".to_string())
}

fn ratio_option(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:.2}"))
        .unwrap_or_else(|| "n/a".to_string())
}

fn fmt_number(value: f64) -> String {
    if (value - value.round()).abs() < 0.005 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.2}")
    }
}

fn sqft(value: Option<f64>) -> String {
    value
        .map(|value| with_commas(value.round() as i64))
        .unwrap_or_else(|| "-".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_list_to_sale_ratio_has_two_decimals() {
        assert_eq!(ratio_option(Some(1.01)), "1.01");
        assert_eq!(ratio_option(Some(0.98)), "0.98");
        assert_eq!(ratio_option(None), "n/a");
    }
}
