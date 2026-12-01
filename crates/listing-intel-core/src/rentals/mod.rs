//! Rental comps ingestion and statistics.
//!
//! The agent exports rental listings from its own records to CSV. This module
//! reads that export, removes the subject row, and reports figures with an
//! explicit count. A row without a positive rent is skipped and named. A
//! missing optional column is a named gap, never a zero.

pub mod csv_source;
pub mod stats;

use serde::{Deserialize, Serialize};

use crate::comps::Gap;
use crate::error::Result;
use crate::report::money_float;
use crate::sources::vcgi::normalize_address;
use crate::types::RentalComp;

pub use csv_source::{LoadedRentals, RentalColumn, RentalCsvSource, parse_reader};
pub use stats::RentalStats;

/// One rental source. The agent's CSV export is the only source.
pub trait RentalsSource {
    fn load(&self) -> Result<LoadedRentals>;
}

/// Filters for one rental run.
#[derive(Debug, Clone, Default)]
pub struct RentalsOptions {
    /// Remove this row from the rental set.
    pub subject_address: Option<String>,
}

/// Figures over the kept rental set.
///
/// A figure whose input column is absent is `None` and is named in `gaps`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RentalsReport {
    pub count: usize,
    pub median_rent: Option<f64>,
    pub mean_rent: Option<f64>,
    /// Median of rent divided by living area for rows that carry `sqft`.
    pub rent_per_sqft: Option<f64>,
    pub min_rent: Option<f64>,
    pub max_rent: Option<f64>,
    pub comps: Vec<RentalComp>,
    /// Missing columns and skipped rows, named once each.
    pub gaps: Vec<Gap>,
}

impl RentalsReport {
    /// One line: count, median, range, and median rent per square foot.
    pub fn summary_line(&self) -> String {
        if self.count == 0 {
            return "Count 0; no rental comps reached the rental set.".to_string();
        }
        let range = match (self.min_rent, self.max_rent) {
            (Some(min), Some(max)) => {
                format!("{} to {}", money_float(Some(min)), money_float(Some(max)))
            }
            _ => "not reported".to_string(),
        };
        format!(
            "Count {}; median rent {}; range {range}; median rent/sqft {}.",
            self.count,
            money_float(self.median_rent),
            money_float(self.rent_per_sqft)
        )
    }
}

/// Read a source and compute the rental report.
pub fn analyze<S: RentalsSource>(source: &S, options: &RentalsOptions) -> Result<RentalsReport> {
    let loaded = source.load()?;
    Ok(analyze_loaded(loaded, options))
}

fn analyze_loaded(loaded: LoadedRentals, options: &RentalsOptions) -> RentalsReport {
    let LoadedRentals {
        mut rows,
        missing_optional,
        skipped,
    } = loaded;

    if let Some(target) = options.subject_address.as_deref() {
        let target = normalize_address(target);
        if let Some(index) = rows
            .iter()
            .position(|row| normalize_address(&row.address) == target)
        {
            rows.remove(index);
        }
    }

    let mut gaps: Vec<Gap> = missing_optional.iter().map(|column| column.gap()).collect();
    gaps.extend(skipped);

    let stats = stats::compute(&rows);
    RentalsReport {
        count: rows.len(),
        median_rent: stats.median_rent,
        mean_rent: stats.mean_rent,
        rent_per_sqft: stats.rent_per_sqft,
        min_rent: stats.min_rent,
        max_rent: stats.max_rent,
        comps: rows,
        gaps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct InMemory(&'static str);

    impl RentalsSource for InMemory {
        fn load(&self) -> Result<LoadedRentals> {
            parse_reader(self.0.as_bytes())
        }
    }

    fn report(csv: &'static str, subject: Option<&str>) -> RentalsReport {
        analyze(
            &InMemory(csv),
            &RentalsOptions {
                subject_address: subject.map(str::to_string),
            },
        )
        .expect("rental report")
    }

    const SAMPLE: &str = concat!(
        "address,rent,beds,baths,sqft,date\n",
        "1 Sample Road,\"$2,400\",3,2,1200,2026-01-15\n",
        "2 Sample Road,2500,2,1,900,02/01/2026\n",
        "3 Sample Road,\"$2,200\",3,2,1100,\n",
        "4 Sample Road,not a rent,2,1,800,2026-03-01\n",
    );

    #[test]
    fn sample_counts_median_mean_and_range() {
        let report = report(SAMPLE, Some("1 Sample Road"));

        assert_eq!(report.count, 2);
        assert_eq!(report.median_rent, Some(2350.0));
        assert_eq!(report.mean_rent, Some(2350.0));
        assert_eq!(report.min_rent, Some(2200.0));
        assert_eq!(report.max_rent, Some(2500.0));
        assert_eq!(report.rent_per_sqft, Some((2500.0 / 900.0 + 2.0) / 2.0));
    }

    #[test]
    fn subject_row_is_excluded_from_the_set() {
        let report = report(SAMPLE, Some("1 sample road"));

        assert_eq!(report.count, 2);
        assert!(
            report
                .comps
                .iter()
                .all(|comp| comp.address != "1 Sample Road")
        );
    }

    #[test]
    fn a_row_without_a_rent_is_skipped_and_named() {
        let report = report(SAMPLE, None);

        assert_eq!(report.count, 3);
        let gap = report
            .gaps
            .iter()
            .find(|gap| gap.column == "rent")
            .expect("rent gap");
        assert!(gap.message.contains("4 Sample Road"), "{}", gap.message);
        assert!(gap.message.contains("not a rent"), "{}", gap.message);
        assert!(
            report
                .comps
                .iter()
                .all(|comp| comp.address != "4 Sample Road")
        );
    }

    #[test]
    fn missing_optional_columns_are_named_gaps_not_zeros() {
        let csv = concat!("address,rent\n", "1 Gap Road,2000\n", "2 Gap Road,2500\n",);
        let report = report(csv, None);

        assert_eq!(report.count, 2);
        for column in ["beds", "baths", "sqft", "date"] {
            assert!(
                report.gaps.iter().any(|gap| gap.column == column),
                "missing gap for {column}"
            );
        }
        assert_eq!(report.rent_per_sqft, None);
    }

    #[test]
    fn summary_line_names_count_median_range_and_rent_per_sqft() {
        let report = report(SAMPLE, Some("1 Sample Road"));
        let summary = report.summary_line();

        assert!(summary.contains("Count 2"), "{summary}");
        assert!(summary.contains("$2,350"), "{summary}");
        assert!(summary.contains("$2,200 to $2,500"), "{summary}");
        assert!(summary.contains("rent/sqft $2.39"), "{summary}");
    }

    #[test]
    fn empty_rental_set_has_no_figures() {
        let csv = "address,rent\n";
        let report = report(csv, None);

        assert_eq!(report.count, 0);
        assert_eq!(report.median_rent, None);
        assert_eq!(report.mean_rent, None);
        assert_eq!(report.min_rent, None);
        assert_eq!(report.max_rent, None);
        assert!(report.comps.is_empty());
    }

    #[test]
    fn json_shape_has_the_stable_keys() {
        let report = report(SAMPLE, Some("1 Sample Road"));
        let value = serde_json::to_value(&report).unwrap();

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
        assert_eq!(value["count"], 2);
        assert_eq!(value["median_rent"], 2350.0);
    }
}
