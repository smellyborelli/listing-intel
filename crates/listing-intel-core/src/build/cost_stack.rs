//! Build cost stack.
//!
//! The planning ranges live in `data/build-costs.toml`, embedded in the binary
//! with [`include_str!`]. Structure costs scale with living area; site items do
//! not. Every figure carries its basis and retrieval date.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// The embedded planning ranges. No runtime file path.
pub const BUILD_COSTS_TOML: &str = include_str!("../../data/build-costs.toml");

/// Display order for the tier table.
const TIER_DISPLAY_ORDER: [&str; 5] = [
    "builder_grade",
    "production",
    "custom",
    "central_vt_timber",
    "modular",
];

/// Tiers that form the turnkey roll-up. Modular is shown separately because its
/// price excludes site and foundation extras.
const TURNKEY_TIERS: [&str; 4] = ["builder_grade", "production", "custom", "central_vt_timber"];

/// The values `--tier` accepts.
pub const VALID_TIERS: [&str; 5] = ["builder_grade", "production", "custom", "timber", "modular"];

/// One published turnkey band, dollars per square foot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tier {
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
}

/// One structure cost line, dollars at the reference size before scaling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub item: String,
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
}

/// One site item, dollars at any size. Site items do not scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiteItem {
    pub item: String,
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
}

/// One optional site adder, switched on by a CLI flag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionalSite {
    pub item: String,
    pub flag: String,
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
}

/// Bundled labor anchors. These are not payroll.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wages {
    pub area: String,
    pub period: String,
    pub statistic: String,
    pub source: String,
    pub source_url: String,
    pub retrieved_at: String,
    pub note: String,
    pub rates: BTreeMap<String, f64>,
}

/// The parsed build cost data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildCosts {
    pub reference_sqft: u32,
    pub retrieved_at: String,
    pub reference_note: String,
    pub tiers: BTreeMap<String, Tier>,
    pub components: Vec<Component>,
    pub site_items: Vec<SiteItem>,
    pub optional_site: Vec<OptionalSite>,
    pub wages: Wages,
}

/// A low/high dollar pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostRange {
    pub low: i64,
    pub high: i64,
}

/// A component or site line at the requested size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostLine {
    pub item: String,
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
}

/// One tier at the requested size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TierLine {
    pub name: String,
    pub low_per_sqft: i64,
    pub high_per_sqft: i64,
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
    /// False for modular, which is priced before site and foundation extras.
    pub in_turnkey_range: bool,
}

/// The turnkey range across the four conventional tiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierTable {
    pub min: i64,
    pub max: i64,
    pub note: String,
}

/// One optional site adder with its selection state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionalLine {
    pub item: String,
    pub flag: String,
    pub selected: bool,
    pub low: i64,
    pub high: i64,
    pub basis: String,
    pub retrieved_at: String,
}

/// The contingency is stated, never added to a roll-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contingency {
    pub low_pct: u32,
    pub high_pct: u32,
    pub applied: bool,
    pub note: String,
}

/// Where a build figure came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildSource {
    pub name: String,
    pub url: Option<String>,
    pub retrieved_at: String,
}

/// The stable JSON object for one `build` run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildStack {
    pub sqft: u32,
    pub reference_sqft: u32,
    /// Canonical tier key from the data file.
    pub tier: String,
    pub tiers: Vec<TierLine>,
    pub tier_table: TierTable,
    pub chosen_tier: TierLine,
    pub components: Vec<CostLine>,
    pub component_sum: CostRange,
    pub site_items: Vec<CostLine>,
    pub optional_site: Vec<OptionalLine>,
    /// Site items plus every selected optional adder.
    pub site_sum: CostRange,
    pub owner_managed: CostRange,
    pub full_contract: CostRange,
    pub wages: Wages,
    pub contingency: Contingency,
    pub sources: Vec<BuildSource>,
}

impl BuildStack {
    /// Render the stack as stable, pretty JSON.
    pub fn to_json_pretty(&self) -> std::result::Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Parse the embedded build cost data.
pub fn load_build_costs() -> Result<BuildCosts> {
    toml::from_str(BUILD_COSTS_TOML).map_err(|error| Error::Toml(error.to_string()))
}

/// Build the stack for one size, tier, and set of adders.
pub fn build_stack(sqft: u32, tier: &str, well: bool, power: bool) -> Result<BuildStack> {
    let costs = load_build_costs()?;
    build_stack_with(&costs, sqft, tier, well, power)
}

/// Build the stack against parsed data. The public entry point is
/// [`build_stack`]; this shape lets tests pin the data without re-reading it.
pub fn build_stack_with(
    costs: &BuildCosts,
    sqft: u32,
    tier: &str,
    well: bool,
    power: bool,
) -> Result<BuildStack> {
    if !(1..=6000).contains(&sqft) {
        return Err(Error::BadInput(format!(
            "--sqft must be greater than 0 and at most 6000, got {sqft}"
        )));
    }

    let tier_key = resolve_tier(tier)?;
    let chosen = costs.tiers.get(tier_key).ok_or_else(|| {
        Error::BadInput(format!("tier {tier_key} is missing from build-costs.toml"))
    })?;

    let mut tiers = Vec::with_capacity(TIER_DISPLAY_ORDER.len());
    for name in TIER_DISPLAY_ORDER {
        let entry = costs.tiers.get(name).ok_or_else(|| {
            Error::BadInput(format!("tier {name} is missing from build-costs.toml"))
        })?;
        tiers.push(TierLine {
            name: name.to_string(),
            low_per_sqft: entry.low,
            high_per_sqft: entry.high,
            low: entry.low * i64::from(sqft),
            high: entry.high * i64::from(sqft),
            basis: entry.basis.clone(),
            retrieved_at: entry.retrieved_at.clone(),
            in_turnkey_range: TURNKEY_TIERS.contains(&name),
        });
    }

    let turnkey: Vec<&TierLine> = tiers.iter().filter(|line| line.in_turnkey_range).collect();
    let tier_min = turnkey.iter().map(|line| line.low).min().unwrap_or(0);
    let tier_max = turnkey.iter().map(|line| line.high).max().unwrap_or(0);

    let chosen_tier = tiers
        .iter()
        .find(|line| line.name == tier_key)
        .cloned()
        .unwrap_or_else(|| TierLine {
            name: tier_key.to_string(),
            low_per_sqft: chosen.low,
            high_per_sqft: chosen.high,
            low: chosen.low * i64::from(sqft),
            high: chosen.high * i64::from(sqft),
            basis: chosen.basis.clone(),
            retrieved_at: chosen.retrieved_at.clone(),
            in_turnkey_range: TURNKEY_TIERS.contains(&tier_key),
        });

    let components: Vec<CostLine> = costs
        .components
        .iter()
        .map(|line| CostLine {
            item: line.item.clone(),
            low: scale_dollars(line.low, sqft, costs.reference_sqft),
            high: scale_dollars(line.high, sqft, costs.reference_sqft),
            basis: line.basis.clone(),
            retrieved_at: line.retrieved_at.clone(),
        })
        .collect();
    let component_sum = sum_lines(&components);

    let site_items: Vec<CostLine> = costs
        .site_items
        .iter()
        .map(|line| CostLine {
            item: line.item.clone(),
            low: line.low,
            high: line.high,
            basis: line.basis.clone(),
            retrieved_at: line.retrieved_at.clone(),
        })
        .collect();
    let site_base = sum_lines(&site_items);

    let optional_site: Vec<OptionalLine> = costs
        .optional_site
        .iter()
        .map(|line| OptionalLine {
            item: line.item.clone(),
            flag: line.flag.clone(),
            selected: adder_selected(&line.flag, well, power),
            low: line.low,
            high: line.high,
            basis: line.basis.clone(),
            retrieved_at: line.retrieved_at.clone(),
        })
        .collect();

    let mut site_low = site_base.low;
    let mut site_high = site_base.high;
    for line in &optional_site {
        if line.selected {
            site_low += line.low;
            site_high += line.high;
        }
    }
    let site_sum = CostRange {
        low: site_low,
        high: site_high,
    };

    let owner_managed = CostRange {
        low: component_sum.low + site_sum.low,
        high: component_sum.high + site_sum.high,
    };
    let full_contract = CostRange {
        low: chosen.low * i64::from(sqft) + site_sum.low,
        high: chosen.high * i64::from(sqft) + site_sum.high,
    };

    let sources = vec![
        BuildSource {
            name: "build-cost breakdown (planning ranges, not bids)".to_string(),
            url: None,
            retrieved_at: costs.retrieved_at.clone(),
        },
        BuildSource {
            name: costs.wages.source.clone(),
            url: Some(costs.wages.source_url.clone()),
            retrieved_at: costs.wages.retrieved_at.clone(),
        },
    ];

    Ok(BuildStack {
        sqft,
        reference_sqft: costs.reference_sqft,
        tier: tier_key.to_string(),
        tiers,
        tier_table: TierTable {
            min: tier_min,
            max: tier_max,
            note: "Builder-grade through central Vermont timber at this size. Modular is shown separately: its price excludes site and foundation extras and would otherwise set the floor.".to_string(),
        },
        chosen_tier,
        components,
        component_sum,
        site_items,
        optional_site,
        site_sum,
        owner_managed,
        full_contract,
        wages: costs.wages.clone(),
        contingency: Contingency {
            low_pct: 10,
            high_pct: 15,
            applied: false,
            note: "Add 10 to 15 percent to any all-in figure. Shown but not applied.".to_string(),
        },
        sources,
    })
}

fn resolve_tier(name: &str) -> Result<&'static str> {
    match name.trim() {
        "builder_grade" => Ok("builder_grade"),
        "production" => Ok("production"),
        "custom" => Ok("custom"),
        "timber" => Ok("central_vt_timber"),
        "modular" => Ok("modular"),
        other => Err(Error::BadInput(format!(
            "unknown tier {other:?}; valid values: {}",
            VALID_TIERS.join(", ")
        ))),
    }
}

fn adder_selected(flag: &str, well: bool, power: bool) -> bool {
    match flag {
        "well" => well,
        "power" => power,
        _ => false,
    }
}

/// Scale a dollar line by `sqft / reference_sqft`, rounding half up.
fn scale_dollars(value: i64, sqft: u32, reference_sqft: u32) -> i64 {
    let numerator = i128::from(value) * i128::from(sqft) + i128::from(reference_sqft) / 2;
    (numerator / i128::from(reference_sqft)) as i64
}

fn sum_lines(lines: &[CostLine]) -> CostRange {
    CostRange {
        low: lines.iter().map(|line| line.low).sum(),
        high: lines.iter().map(|line| line.high).sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn costs() -> BuildCosts {
        load_build_costs().expect("embedded build costs parse")
    }

    fn stack(sqft: u32, tier: &str, well: bool, power: bool) -> BuildStack {
        build_stack_with(&costs(), sqft, tier, well, power).expect("stack builds")
    }

    #[test]
    fn embedded_toml_loads_with_the_expected_shape() {
        let costs = costs();

        assert_eq!(costs.reference_sqft, 1100);
        assert_eq!(costs.tiers.len(), 5);
        assert_eq!(costs.components.len(), 13);
        assert_eq!(costs.site_items.len(), 3);
        assert_eq!(costs.optional_site.len(), 2);
        assert_eq!(costs.wages.rates.len(), 3);
        assert_eq!(costs.wages.area, "Vermont");
        assert_eq!(costs.wages.period, "May 2025");
    }

    #[test]
    fn every_figure_carries_a_basis_and_a_date() {
        let costs = costs();
        for tier in costs.tiers.values() {
            assert!(!tier.basis.is_empty());
            assert_eq!(tier.retrieved_at, "2026-10-02");
        }
        for line in &costs.components {
            assert!(!line.basis.is_empty(), "{} has no basis", line.item);
            assert_eq!(line.retrieved_at, "2026-10-02");
        }
        for line in &costs.site_items {
            assert!(!line.basis.is_empty(), "{} has no basis", line.item);
            assert_eq!(line.retrieved_at, "2026-10-02");
        }
        for line in &costs.optional_site {
            assert!(!line.basis.is_empty(), "{} has no basis", line.item);
            assert_eq!(line.retrieved_at, "2026-10-02");
        }
        assert_eq!(
            costs.wages.source_url,
            "https://www.bls.gov/oes/current/oes_vt.htm"
        );
    }

    #[test]
    fn component_sum_at_reference_size_is_173000_to_390000() {
        let stack = stack(1100, "custom", false, false);

        assert_eq!(stack.component_sum.low, 173_000);
        assert_eq!(stack.component_sum.high, 390_000);
    }

    #[test]
    fn component_sum_doubles_at_2200_sqft() {
        let stack = stack(2200, "custom", false, false);

        assert_eq!(stack.component_sum.low, 346_000);
        assert_eq!(stack.component_sum.high, 780_000);
    }

    #[test]
    fn tier_table_range_is_247500_to_550000_and_excludes_modular() {
        let stack = stack(1100, "custom", false, false);

        assert_eq!(stack.tier_table.min, 247_500);
        assert_eq!(stack.tier_table.max, 550_000);
        let modular = stack
            .tiers
            .iter()
            .find(|tier| tier.name == "modular")
            .expect("modular tier");
        assert!(!modular.in_turnkey_range);
        assert_eq!(modular.low, 110_000);
    }

    #[test]
    fn site_sum_is_30491_to_45606_and_does_not_scale() {
        let one = stack(1100, "custom", false, false);
        let two = stack(2200, "custom", false, false);

        assert_eq!(one.site_sum.low, 30_491);
        assert_eq!(one.site_sum.high, 45_606);
        assert_eq!(two.site_sum, one.site_sum);
    }

    #[test]
    fn well_and_power_are_optional_adders() {
        let none = stack(1100, "custom", false, false);
        let well = stack(1100, "custom", true, false);
        let power = stack(1100, "custom", false, true);
        let both = stack(1100, "custom", true, true);

        assert_eq!(well.site_sum.low, none.site_sum.low + 12_000);
        assert_eq!(well.site_sum.high, none.site_sum.high + 25_000);
        assert_eq!(power.site_sum.low, none.site_sum.low);
        assert_eq!(power.site_sum.high, none.site_sum.high + 5_000);
        assert_eq!(both.site_sum.low, 42_491);
        assert_eq!(both.site_sum.high, 75_606);
    }

    #[test]
    fn custom_rollups_match_the_acceptance_numbers() {
        let stack = stack(1100, "custom", false, false);

        assert_eq!(stack.chosen_tier.low, 275_000);
        assert_eq!(stack.chosen_tier.high, 440_000);
        assert_eq!(stack.owner_managed.low, 203_491);
        assert_eq!(stack.owner_managed.high, 435_606);
        assert_eq!(stack.full_contract.low, 305_491);
        assert_eq!(stack.full_contract.high, 485_606);
        assert!(!stack.contingency.applied);
        assert_eq!(stack.contingency.low_pct, 10);
        assert_eq!(stack.contingency.high_pct, 15);
    }

    #[test]
    fn timber_alias_maps_to_central_vt_timber() {
        let stack = stack(1100, "timber", false, false);

        assert_eq!(stack.tier, "central_vt_timber");
        assert_eq!(stack.chosen_tier.low, 412_500);
        assert_eq!(stack.chosen_tier.high, 550_000);
    }

    #[test]
    fn unknown_tier_is_bad_input_and_lists_valid_values() {
        let error = build_stack_with(&costs(), 1100, "dome", false, false).unwrap_err();

        assert!(matches!(error, Error::BadInput(_)));
        assert_eq!(error.exit_code(), 2);
        let text = error.to_string();
        for tier in VALID_TIERS {
            assert!(text.contains(tier), "message omits {tier}: {text}");
        }
    }

    #[test]
    fn sqft_must_be_positive_and_at_most_6000() {
        for sqft in [0, 6001] {
            let error = build_stack_with(&costs(), sqft, "custom", false, false).unwrap_err();
            assert!(matches!(error, Error::BadInput(_)));
            assert_eq!(error.exit_code(), 2);
        }
    }

    #[test]
    fn json_shape_has_the_acceptance_keys() {
        let value: serde_json::Value =
            serde_json::to_value(stack(1100, "custom", false, false)).unwrap();

        assert_eq!(value["component_sum"]["low"], 173_000);
        assert_eq!(value["component_sum"]["high"], 390_000);
        assert_eq!(value["site_sum"]["low"], 30_491);
        assert_eq!(value["site_sum"]["high"], 45_606);
        assert_eq!(value["owner_managed"]["low"], 203_491);
        assert_eq!(value["full_contract"]["high"], 485_606);
        assert_eq!(value["chosen_tier"]["low"], 275_000);
        assert_eq!(value["chosen_tier"]["high"], 440_000);
        assert_eq!(value["tier_table"]["min"], 247_500);
        assert_eq!(value["tier_table"]["max"], 550_000);
        assert_eq!(value["components"].as_array().unwrap().len(), 13);
    }
}
