//! Comps ingestion, filtering, statistics, and size adjustment.
//!
//! The agent exports sold listings from PrimeMLS to CSV. This module reads that
//! export, keeps sold rows with a positive close price, removes duplicates, and
//! reports figures with an explicit count for every row that did not reach the
//! comp set.
//!
//! Only the agent's CSV exists in v0.1. [`CompsSource`] hides the source so an
//! MLS API adapter can land later without changing the filter or the stats.

pub mod active;
pub mod adjust;
pub mod csv_source;
pub mod stats;

use std::collections::HashSet;

use chrono::{Local, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::sources::vcgi::normalize_address;
use crate::types::Comp;

pub use active::{ActiveCounts, ActiveReport, ActiveStats};
pub use csv_source::{
    Column, CsvSource, is_active_status, is_sold, parse_date, parse_price, parse_reader,
};
pub use stats::{median, quantile};

/// Rows plus the optional columns the header did not carry.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedComps {
    pub rows: Vec<Comp>,
    pub missing_optional: Vec<Column>,
}

/// One comp source. Only the agent's CSV export exists in v0.1.
pub trait CompsSource {
    fn load(&self) -> Result<LoadedComps>;
}

/// Filters and adjustments for one comp run.
#[derive(Debug, Clone, Default)]
pub struct CompsOptions {
    /// Remove this row from the comp set and report it as the subject.
    pub subject_address: Option<String>,
    /// Subject living area. Enables the size-only naive adjustment.
    pub subject_sqft: Option<f64>,
    /// Window length in months. `None` keeps every date.
    pub months: Option<u32>,
    /// `YYYY-MM-DD`. `None` means today.
    pub as_of: Option<String>,
}

/// Every read row lands in exactly one of these counters, except a row matched
/// by `--subject-address`, which is reported separately as the subject.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompsCounts {
    pub read: usize,
    pub kept: usize,
    pub excluded_status: usize,
    pub excluded_zero_price: usize,
    pub excluded_out_of_window: usize,
    pub dropped_duplicate: usize,
}

/// Figures over the kept comp set. A stat whose input column is absent is
/// `None` and is named in [`CompsReport::gaps`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompsStats {
    pub median_price: Option<f64>,
    pub mean_price: Option<f64>,
    pub min_price: Option<f64>,
    pub max_price: Option<f64>,
    pub median_price_per_sqft: Option<f64>,
    pub lower_quartile_price_per_sqft: Option<f64>,
    pub upper_quartile_price_per_sqft: Option<f64>,
    pub median_dom: Option<f64>,
    pub median_list_to_sale_ratio: Option<f64>,
    /// Set only when `--subject-sqft` is given.
    pub median_size_adjusted_price: Option<f64>,
    /// Lower quartile of the size-adjusted prices; adjusted runs only.
    pub lower_quartile_size_adjusted_price: Option<f64>,
    /// Upper quartile of the size-adjusted prices; adjusted runs only.
    pub upper_quartile_size_adjusted_price: Option<f64>,
    /// The exact label for the adjustment, or `None` when it was not applied.
    pub size_adjustment_label: Option<String>,
}

/// One comp plus its optional size-only adjustment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompResult {
    #[serde(flatten)]
    pub comp: Comp,
    /// `None` means the row was left unadjusted (no living area on the row).
    pub size_adjusted_price: Option<f64>,
}

/// A missing input, reported once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gap {
    pub column: String,
    pub message: String,
}

/// The date window applied to close dates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DateWindow {
    pub as_of: String,
    pub months: Option<u32>,
    pub start: Option<String>,
    pub end: String,
}

/// The stable JSON object for one comp run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompsReport {
    pub counts: CompsCounts,
    pub stats: CompsStats,
    pub comps: Vec<CompResult>,
    pub gaps: Vec<Gap>,
    pub window: DateWindow,
    /// Present only when `--subject-address` matched a row.
    pub subject: Option<CompResult>,
}

/// Read a source and compute the comp report.
pub fn analyze<S: CompsSource>(source: &S, options: &CompsOptions) -> Result<CompsReport> {
    let loaded = source.load()?;
    analyze_loaded(loaded, options)
}

fn analyze_loaded(loaded: LoadedComps, options: &CompsOptions) -> Result<CompsReport> {
    let as_of = resolve_as_of(options.as_of.as_deref())?;
    let window_start = match options.months {
        Some(months) => Some(
            as_of
                .checked_sub_months(Months::new(months))
                .ok_or_else(|| Error::BadInput(format!("--months {months} is out of range")))?,
        ),
        None => None,
    };

    let LoadedComps {
        mut rows,
        missing_optional,
    } = loaded;
    let read = rows.len();

    let subject = match options.subject_address.as_deref() {
        Some(target) => {
            let target = normalize_address(target);
            rows.iter()
                .position(|row| normalize_address(&row.address) == target)
                .map(|index| rows.remove(index))
        }
        None => None,
    };

    let mut counts = CompsCounts {
        read,
        ..CompsCounts::default()
    };

    // Status and price first. Dedupe then runs before the window so a duplicate
    // is counted once as a duplicate, not twice as out of window.
    let mut candidates = Vec::new();
    for row in rows {
        if !is_sold(&row.status) {
            counts.excluded_status += 1;
            continue;
        }
        if row.close_price <= 0.0 {
            counts.excluded_zero_price += 1;
            continue;
        }
        candidates.push(row);
    }

    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for row in candidates {
        if seen.insert(dedupe_key(&row)) {
            kept.push(row);
        } else {
            counts.dropped_duplicate += 1;
        }
    }

    if let Some(start) = window_start {
        kept.retain(|row| {
            let inside = row
                .close_date
                .as_deref()
                .and_then(parse_iso_date)
                .is_some_and(|date| date >= start && date <= as_of);
            if !inside {
                counts.excluded_out_of_window += 1;
            }
            inside
        });
    }

    counts.kept = kept.len();

    let mut gaps: Vec<Gap> = missing_optional.iter().map(|column| column.gap()).collect();
    let comps: Vec<CompResult> = kept
        .into_iter()
        .map(|row| {
            let size_adjusted_price = options
                .subject_sqft
                .and_then(|subject_sqft| adjust::size_adjusted_price(&row, subject_sqft));
            CompResult {
                comp: row,
                size_adjusted_price,
            }
        })
        .collect();

    if options.subject_sqft.is_some() {
        let unadjusted = comps
            .iter()
            .filter(|comp| comp.size_adjusted_price.is_none())
            .count();
        if unadjusted > 0 {
            gaps.push(Gap {
                column: "sqft".to_string(),
                message: format!("{unadjusted} comp(s) have no living area; left unadjusted"),
            });
        }
    }

    let stats = stats::compute(&comps, options.subject_sqft.is_some());
    let subject = subject.map(|row| {
        let size_adjusted_price = options
            .subject_sqft
            .and_then(|subject_sqft| adjust::size_adjusted_price(&row, subject_sqft));
        CompResult {
            comp: row,
            size_adjusted_price,
        }
    });

    let window = DateWindow {
        as_of: as_of.to_string(),
        months: options.months,
        start: window_start.map(|date| date.to_string()),
        end: as_of.to_string(),
    };

    Ok(CompsReport {
        counts,
        stats,
        comps,
        gaps,
        window,
        subject,
    })
}

fn resolve_as_of(raw: Option<&str>) -> Result<NaiveDate> {
    match raw {
        Some(value) => NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
            .map_err(|_| Error::BadInput(format!("--as-of must be YYYY-MM-DD, got {value}"))),
        None => Ok(Local::now().date_naive()),
    }
}

fn parse_iso_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

/// Dedupe identity: normalized address, normalized close date, price to cents.
fn dedupe_key(comp: &Comp) -> String {
    format!(
        "{}|{}|{}",
        normalize_address(&comp.address),
        comp.close_date.as_deref().unwrap_or_default(),
        (comp.close_price * 100.0).round() as i64
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::Value;

    use super::*;

    struct InMemory(&'static str);

    impl CompsSource for InMemory {
        fn load(&self) -> Result<LoadedComps> {
            parse_reader(self.0.as_bytes())
        }
    }

    fn options(months: Option<u32>, as_of: &str) -> CompsOptions {
        CompsOptions {
            months,
            as_of: Some(as_of.to_string()),
            ..CompsOptions::default()
        }
    }

    fn report(csv: &'static str, options: &CompsOptions) -> CompsReport {
        analyze(&InMemory(csv), options).expect("comp report")
    }

    fn sample_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/comps/sample.csv")
    }

    #[test]
    fn sample_fixture_counts_and_stats() {
        let source = CsvSource::new(sample_path());
        let report = analyze(&source, &options(Some(12), "2026-11-30")).unwrap();

        assert_eq!(report.counts.read, 6);
        assert_eq!(report.counts.kept, 3);
        assert_eq!(report.counts.excluded_status, 1);
        assert_eq!(report.counts.excluded_zero_price, 1);
        assert_eq!(report.counts.excluded_out_of_window, 0);
        assert_eq!(report.counts.dropped_duplicate, 1);

        assert_eq!(report.stats.median_price, Some(300_000.0));
        assert_eq!(report.stats.min_price, Some(250_000.0));
        assert_eq!(report.stats.max_price, Some(450_000.0));
        assert_eq!(report.stats.median_price_per_sqft, Some(225.0));
        assert_eq!(report.stats.lower_quartile_price_per_sqft, Some(212.5));
        assert_eq!(report.stats.upper_quartile_price_per_sqft, Some(237.5));
        assert_eq!(report.stats.median_dom, Some(40.0));
    }

    #[test]
    fn months_window_excludes_every_sold_row() {
        let source = CsvSource::new(sample_path());
        let report = analyze(&source, &options(Some(1), "2025-01-01")).unwrap();

        assert_eq!(report.counts.kept, 0);
        assert_eq!(report.counts.excluded_out_of_window, 3);
        assert!(report.comps.is_empty());
        assert_eq!(report.stats.median_price, None);
        assert_eq!(report.window.start.as_deref(), Some("2024-12-01"));
    }

    #[test]
    fn subject_address_is_removed_and_reported() {
        let csv = concat!(
            "address,status,close_date,close_price,sqft\n",
            "1 Subject Way,sold,2026-01-01,300000,1500\n",
            "2 Comp Way,sold,2026-02-01,400000,2000\n",
        );
        let mut opts = options(None, "2026-11-30");
        opts.subject_address = Some("1 subject way".to_string());
        let report = report(csv, &opts);

        assert_eq!(report.counts.read, 2);
        assert_eq!(report.counts.kept, 1);
        assert_eq!(report.comps[0].comp.address, "2 Comp Way");
        let subject = report.subject.expect("subject");
        assert_eq!(subject.comp.address, "1 Subject Way");
    }

    #[test]
    fn duplicate_row_is_dropped_once() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 Dupe Way,sold,2026-01-10,300000\n",
            "1 dupe way.,SOLD,01/10/2026,\"$300,000\"\n",
            "2 Unique Way,sold,2026-01-11,200000\n",
        );
        let report = report(csv, &options(None, "2026-11-30"));

        assert_eq!(report.counts.kept, 2);
        assert_eq!(report.counts.dropped_duplicate, 1);
    }

    #[test]
    fn json_shape_has_the_stable_keys() {
        let source = CsvSource::new(sample_path());
        let report = analyze(&source, &options(Some(12), "2026-11-30")).unwrap();
        let value: Value = serde_json::to_value(&report).unwrap();

        for key in ["counts", "stats", "comps", "gaps", "window", "subject"] {
            assert!(value.get(key).is_some(), "missing key {key}");
        }
        for key in [
            "read",
            "kept",
            "excluded_status",
            "excluded_zero_price",
            "excluded_out_of_window",
            "dropped_duplicate",
        ] {
            assert!(value["counts"].get(key).is_some(), "missing count {key}");
        }
        assert_eq!(value["counts"]["kept"], 3);
        assert_eq!(value["stats"]["median_price"], 300_000.0);
    }

    #[test]
    fn missing_optional_column_is_reported_as_one_gap() {
        let csv = concat!(
            "address,status,close_date,close_price,beds\n",
            "1 Gap Way,sold,2026-01-01,300000,3\n",
            "2 Gap Way,sold,2026-02-01,400000,4\n",
        );
        let report = report(csv, &options(None, "2026-11-30"));

        assert_eq!(report.counts.kept, 2);
        assert!(report.gaps.iter().any(|gap| gap.column == "sqft"));
        assert!(report.gaps.iter().any(|gap| gap.column == "dom"));
        assert_eq!(report.stats.median_price_per_sqft, None);
        assert_eq!(report.stats.median_dom, None);
        assert!(report.comps.iter().all(|comp| comp.comp.sqft.is_none()));
    }

    #[test]
    fn size_adjustment_leaves_a_blank_sqft_row_unadjusted() {
        let csv = concat!(
            "address,status,close_date,close_price,sqft\n",
            "1 Sized Way,sold,2026-01-01,300000,1500\n",
            "2 Blank Way,sold,2026-02-01,400000,\n",
        );
        let mut opts = options(None, "2026-11-30");
        opts.subject_sqft = Some(1800.0);
        let report = report(csv, &opts);

        let sized = report
            .comps
            .iter()
            .find(|comp| comp.comp.address == "1 Sized Way")
            .unwrap();
        let blank = report
            .comps
            .iter()
            .find(|comp| comp.comp.address == "2 Blank Way")
            .unwrap();
        assert_eq!(sized.size_adjusted_price, Some(360_000.0));
        assert_eq!(blank.size_adjusted_price, None);
        assert_eq!(report.stats.median_size_adjusted_price, Some(360_000.0));
        assert_eq!(
            report.stats.size_adjustment_label.as_deref(),
            Some("size-only naive adjustment")
        );
        assert!(
            report
                .gaps
                .iter()
                .any(|gap| gap.message.contains("left unadjusted"))
        );
    }

    #[test]
    fn status_filter_keeps_the_four_sold_spellings() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 A Way,sold,2026-01-01,100000\n",
            "2 B Way,Closed,2026-01-02,100000\n",
            "3 C Way,sld,2026-01-03,100000\n",
            "4 D Way, c ,2026-01-04,100000\n",
            "5 E Way,active,2026-01-05,100000\n",
            "6 F Way,withdrawn,2026-01-06,100000\n",
        );
        let report = report(csv, &options(None, "2026-11-30"));

        assert_eq!(report.counts.kept, 4);
        assert_eq!(report.counts.excluded_status, 2);
    }

    #[test]
    fn zero_and_negative_prices_are_excluded_and_counted() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 A Way,sold,2026-01-01,0\n",
            "2 B Way,sold,2026-01-02,-50000\n",
            "3 C Way,sold,2026-01-03,250000\n",
        );
        let report = report(csv, &options(None, "2026-11-30"));

        assert_eq!(report.counts.kept, 1);
        assert_eq!(report.counts.excluded_zero_price, 2);
    }

    #[test]
    fn rows_without_a_date_are_counted_out_of_window() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 A Way,sold,,250000\n",
        );
        let report = report(csv, &options(Some(12), "2026-11-30"));

        assert_eq!(report.counts.kept, 0);
        assert_eq!(report.counts.excluded_out_of_window, 1);
    }

    #[test]
    fn no_months_keeps_every_date() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 A Way,sold,2019-05-01,250000\n",
        );
        let report = report(csv, &options(None, "2026-11-30"));

        assert_eq!(report.counts.kept, 1);
        assert_eq!(report.window.start, None);
    }

    #[test]
    fn bad_as_of_is_bad_input() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 A Way,sold,2026-05-01,250000\n",
        );
        let error = analyze(&InMemory(csv), &options(None, "11/30/2026")).unwrap_err();

        assert!(matches!(error, Error::BadInput(_)));
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn empty_csv_still_reports_zero_counts() {
        let csv = "address,status,close_date,close_price\n";
        let report = report(csv, &options(None, "2026-11-30"));

        assert_eq!(report.counts.read, 0);
        assert_eq!(report.counts.kept, 0);
        assert_eq!(report.stats.median_price, None);
    }
}
