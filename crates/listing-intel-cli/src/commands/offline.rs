//! `offline` — the 15-item checklist with a route for each item.

use std::fmt::Write as _;

use listing_intel_core::{Bucket, Error, OfflineReport, Result, offline_report};

/// Everything the `offline` subcommand accepts.
#[derive(Debug, Clone)]
pub struct OfflineArgs {
    pub address: String,
    pub json: bool,
}

pub fn run(args: OfflineArgs) -> Result<()> {
    let report = offline_report(&args.address)?;

    if args.json {
        println!(
            "{}",
            report
                .to_json_pretty()
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
    } else {
        print!("{}", render_human(&report));
    }
    Ok(())
}

fn render_human(report: &OfflineReport) -> String {
    let mut out = String::new();

    out.push_str("Offline checklist\n");
    let _ = writeln!(out, "Address: {}", report.address);
    let _ = writeln!(
        out,
        "Note: {} (retrieved {})",
        report.note, report.retrieved_at
    );
    out.push('\n');

    for bucket in Bucket::all() {
        let items = report.items_in(bucket);
        let _ = writeln!(out, "{} ({})", bucket.label(), items.len());
        for item in items {
            let _ = writeln!(out, "  {}. {}", item.number, item.item);
            let _ = writeln!(out, "     Where: {}", item.where_);
            let _ = writeln!(out, "     Route: {}", item.route);
        }
        out.push('\n');
    }

    out.push_str("Portals (once, the same for every property)\n");
    for portal in &report.portals {
        let _ = writeln!(
            out,
            "  {}: {} — {}",
            portal.name, portal.url, portal.purpose
        );
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> OfflineReport {
        offline_report("1 Test Road, Killington, VT 05751").unwrap()
    }

    #[test]
    fn human_output_prints_the_three_groups_in_order() {
        let text = render_human(&report());

        assert!(text.contains("Address: 1 Test Road, Killington, VT 05751"));
        assert!(text.contains("the same for every property"));
        assert!(text.contains("Automated (3)"));
        assert!(text.contains("Form or call (9)"));
        assert!(text.contains("Licensed professional (3)"));
        assert!(text.contains("Route:"));
        assert!(text.contains("Portals (once"));

        let automated = text.find("Automated (3)").unwrap();
        let form_or_call = text.find("Form or call (9)").unwrap();
        let licensed = text.find("Licensed professional (3)").unwrap();
        assert!(automated < form_or_call && form_or_call < licensed);
    }

    #[test]
    fn json_carries_15_items_and_the_three_bucket_counts() {
        let value: serde_json::Value = serde_json::to_value(report()).unwrap();

        assert_eq!(value["items"].as_array().unwrap().len(), 15);
        assert_eq!(value["buckets"]["automated"], 3);
        assert_eq!(value["buckets"]["form_or_call"], 9);
        assert_eq!(value["buckets"]["licensed"], 3);
        assert_eq!(value["portals"].as_array().unwrap().len(), 5);
    }
}
