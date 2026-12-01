//! `build` — planning cost stack for one living area and tier.

use std::fmt::Write as _;

use listing_intel_core::{BuildStack, Error, Result, build_stack};

/// Everything the `build` subcommand accepts.
#[derive(Debug, Clone)]
pub struct BuildArgs {
    pub sqft: u32,
    pub tier: String,
    pub well: bool,
    pub power: bool,
    pub json: bool,
}

pub fn run(args: BuildArgs) -> Result<()> {
    let stack = build_stack(args.sqft, &args.tier, args.well, args.power)?;

    if args.json {
        println!(
            "{}",
            stack
                .to_json_pretty()
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
    } else {
        print!("{}", render_human(&stack));
    }
    Ok(())
}

fn render_human(stack: &BuildStack) -> String {
    let mut out = String::new();

    out.push_str("Build cost stack\n");
    let _ = writeln!(
        out,
        "Reference size: {} sqft; requested size: {} sqft",
        with_commas(i64::from(stack.reference_sqft)),
        with_commas(i64::from(stack.sqft))
    );
    let _ = writeln!(
        out,
        "Basis: modest 2BR, local contractor. Published planning ranges, not bids."
    );
    out.push('\n');

    out.push_str("Tier table ($/sqft, at the requested size)\n");
    let _ = writeln!(
        out,
        "  {:<18} {:>12} {:>13} {:>13} {:>13}",
        "Tier", "$/sqft low", "$/sqft high", "Low", "High"
    );
    for tier in &stack.tiers {
        let _ = writeln!(
            out,
            "  {:<18} {:>12} {:>13} {:>13} {:>13}{}",
            tier.name,
            tier.low_per_sqft,
            tier.high_per_sqft,
            money(tier.low),
            money(tier.high),
            if tier.in_turnkey_range {
                ""
            } else {
                "  (shown separately)"
            }
        );
    }
    let _ = writeln!(
        out,
        "  Turnkey range: {} to {}",
        money(stack.tier_table.min),
        money(stack.tier_table.max)
    );
    let _ = writeln!(out, "  {}", stack.tier_table.note);
    out.push('\n');

    out.push_str("Chosen tier\n");
    let _ = writeln!(out, "  Tier: {}", stack.chosen_tier.name);
    let _ = writeln!(
        out,
        "  At {} sqft: {} to {} (${}-{}/sqft)",
        with_commas(i64::from(stack.sqft)),
        money(stack.chosen_tier.low),
        money(stack.chosen_tier.high),
        stack.chosen_tier.low_per_sqft,
        stack.chosen_tier.high_per_sqft
    );
    let _ = writeln!(out, "  Basis: {}", stack.chosen_tier.basis);
    let _ = writeln!(out, "  Retrieved: {}", stack.chosen_tier.retrieved_at);
    out.push('\n');

    let _ = writeln!(
        out,
        "Components (scaled from {} sqft)",
        with_commas(i64::from(stack.reference_sqft))
    );
    let _ = writeln!(out, "  {:<44} {:>10} {:>10}  Basis", "Item", "Low", "High");
    for line in &stack.components {
        let _ = writeln!(
            out,
            "  {:<44} {:>10} {:>10}  {}",
            line.item,
            money(line.low),
            money(line.high),
            line.basis
        );
    }
    let _ = writeln!(
        out,
        "  {:<44} {:>10} {:>10}",
        "Component sum",
        money(stack.component_sum.low),
        money(stack.component_sum.high)
    );
    out.push('\n');

    out.push_str("Site items (not scaled)\n");
    for line in &stack.site_items {
        let _ = writeln!(
            out,
            "  {}: {} to {} — {}",
            line.item,
            money(line.low),
            money(line.high),
            line.basis
        );
    }
    out.push('\n');

    out.push_str("Optional adders\n");
    for line in &stack.optional_site {
        let _ = writeln!(
            out,
            "  {} [{}]: {} to {} — {}",
            line.item,
            if line.selected {
                "selected"
            } else {
                "not selected"
            },
            money(line.low),
            money(line.high),
            line.basis
        );
    }
    let _ = writeln!(
        out,
        "  Site sum: {} to {}",
        money(stack.site_sum.low),
        money(stack.site_sum.high)
    );
    out.push('\n');

    out.push_str("Roll-ups\n");
    let _ = writeln!(
        out,
        "  Owner-managed (component sum + site): {} to {}",
        money(stack.owner_managed.low),
        money(stack.owner_managed.high)
    );
    let _ = writeln!(
        out,
        "  Full contract ({} + site): {} to {}",
        stack.chosen_tier.name,
        money(stack.full_contract.low),
        money(stack.full_contract.high)
    );
    out.push('\n');

    let _ = writeln!(
        out,
        "Labor anchors (BLS OEWS, {}, {}, {})",
        stack.wages.area, stack.wages.statistic, stack.wages.period
    );
    for (trade, rate) in &stack.wages.rates {
        let _ = writeln!(out, "  {trade}: ${rate:.2}/hr");
    }
    let _ = writeln!(out, "  Source: {}", stack.wages.source_url);
    let _ = writeln!(out, "  {}", stack.wages.note);
    out.push('\n');

    let _ = writeln!(
        out,
        "Contingency: add {} to {} percent to any all-in figure. Shown but not applied.",
        stack.contingency.low_pct, stack.contingency.high_pct
    );
    out.push('\n');

    out.push_str("Sources:\n");
    for source in &stack.sources {
        match &source.url {
            Some(url) => {
                let _ = writeln!(out, "  - {} ({}) {url}", source.name, source.retrieved_at);
            }
            None => {
                let _ = writeln!(out, "  - {} ({})", source.name, source.retrieved_at);
            }
        }
    }

    out
}

fn money(value: i64) -> String {
    format!("${}", with_commas(value))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> BuildStack {
        build_stack(1100, "custom", false, false).unwrap()
    }

    #[test]
    fn human_output_has_every_required_section() {
        let text = render_human(&custom());

        for section in [
            "Reference size",
            "Tier table",
            "Chosen tier",
            "Components",
            "Site items",
            "Optional adders",
            "Roll-ups",
            "Owner-managed",
            "Full contract",
            "Labor anchors",
            "Contingency",
            "Sources",
        ] {
            assert!(text.contains(section), "missing section {section}");
        }
        assert!(text.contains("$203,491 to $435,606"));
        assert!(text.contains("$305,491 to $485,606"));
        assert!(text.contains("$29.81/hr"));
        assert!(text.contains("Shown but not applied"));
    }

    #[test]
    fn json_rollups_match_the_acceptance_numbers() {
        let value: serde_json::Value = serde_json::to_value(custom()).unwrap();

        assert_eq!(value["component_sum"]["low"], 173_000);
        assert_eq!(value["component_sum"]["high"], 390_000);
        assert_eq!(value["site_sum"]["low"], 30_491);
        assert_eq!(value["site_sum"]["high"], 45_606);
        assert_eq!(value["owner_managed"]["low"], 203_491);
        assert_eq!(value["full_contract"]["high"], 485_606);
        assert_eq!(value["tier_table"]["min"], 247_500);
        assert_eq!(value["tier_table"]["max"], 550_000);
    }
}
