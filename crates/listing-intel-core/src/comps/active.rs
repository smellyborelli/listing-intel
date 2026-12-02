//! Active and pending competition from the agent's MLS export.
//!
//! The sold layer answers what closed. This layer answers what a buyer is
//! competing with today: active, pending, coming-soon, backup, and
//! under-contract listings. Sold, closed, expired, and withdrawn rows are
//! dropped and counted. A listing without a positive list price is excluded,
//! duplicates are collapsed, and every optional column the header omitted is
//! named as a gap.

use std::collections::HashSet;
use std::io::Read;

use csv::{ReaderBuilder, StringRecord, Trim};
use serde::{Deserialize, Serialize};

use super::Gap;
use super::csv_source::{
    Column, HeaderIndex, is_active_status, non_empty, parse_date, parse_i32, parse_number,
    parse_price, parse_u32,
};
use super::stats::median;
use crate::error::{Error, Result};
use crate::sources::vcgi::normalize_address;
use crate::types::Comp;

/// Every read row lands in exactly one of these counters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCounts {
    pub read: usize,
    pub kept: usize,
    pub excluded_status: usize,
    pub excluded_zero_price: usize,
    pub dropped_duplicate: usize,
}

/// Figures over the kept active set. A stat whose input column is absent is
/// `None` and is named in [`ActiveReport::gaps`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveStats {
    pub count: usize,
    pub median_list_price: Option<f64>,
    pub min_list_price: Option<f64>,
    pub max_list_price: Option<f64>,
    pub median_price_per_sqft: Option<f64>,
    pub median_dom: Option<f64>,
    pub median_beds: Option<f64>,
    pub median_baths: Option<f64>,
}

/// The stable JSON object for one active/pending run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveReport {
    pub counts: ActiveCounts,
    pub stats: ActiveStats,
    pub comps: Vec<Comp>,
    pub gaps: Vec<Gap>,
}

/// Read an active/pending CSV file and compute its report.
pub fn load(path: &std::path::Path) -> Result<ActiveReport> {
    let file = std::fs::File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            Error::BadInput(format!("CSV file not found: {}", path.display()))
        } else {
            Error::Io(error)
        }
    })?;
    parse_reader(file)
}

/// Parse any CSV reader. Kept separate from [`load`] so tests stay fileless.
pub fn parse_reader<R: Read>(reader: R) -> Result<ActiveReport> {
    let mut parser = ReaderBuilder::new()
        .trim(Trim::All)
        .flexible(true)
        .from_reader(reader);

    let headers = parser
        .headers()
        .map_err(|error| Error::BadInput(format!("CSV parse error: {error}")))?
        .clone();
    if headers.is_empty() || headers.iter().all(str::is_empty) {
        return Err(Error::BadInput("CSV has no header row".to_string()));
    }
    let index = HeaderIndex::parse(&headers, &Column::ACTIVE_REQUIRED, &Column::ACTIVE_OPTIONAL)?;

    let mut rows = Vec::new();
    for record in parser.records() {
        let record =
            record.map_err(|error| Error::BadInput(format!("CSV parse error: {error}")))?;
        if record.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        rows.push(to_comp(&index, &record));
    }

    Ok(compute(rows, index.missing_optional))
}

fn to_comp(index: &HeaderIndex, record: &StringRecord) -> Comp {
    Comp {
        address: index.field(record, Column::Address).to_string(),
        status: index.field(record, Column::Status).to_ascii_lowercase(),
        close_date: None,
        close_price: 0.0,
        list_price: parse_price(index.field(record, Column::ListPrice)),
        dom: parse_u32(index.field(record, Column::Dom)),
        beds: parse_number(index.field(record, Column::Beds)),
        baths: parse_number(index.field(record, Column::Baths)),
        sqft: parse_number(index.field(record, Column::Sqft)),
        year_built: parse_i32(index.field(record, Column::YearBuilt)),
        lot_acres: parse_number(index.field(record, Column::LotAcres)),
        listing_date: parse_date(index.field(record, Column::ListingDate)),
        property_type: non_empty(index.field(record, Column::PropertyType)),
        mls_id: non_empty(index.field(record, Column::MlsId)),
        source: "csv".to_string(),
    }
}

fn compute(rows: Vec<Comp>, missing_optional: Vec<Column>) -> ActiveReport {
    let mut counts = ActiveCounts {
        read: rows.len(),
        ..ActiveCounts::default()
    };

    let mut candidates = Vec::new();
    for row in rows {
        if !is_active_status(&row.status) {
            counts.excluded_status += 1;
            continue;
        }
        if row.list_price.is_none_or(|price| price <= 0.0) {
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

    counts.kept = kept.len();
    let stats = stats(&kept);
    let gaps: Vec<Gap> = missing_optional.iter().map(|column| column.gap()).collect();

    ActiveReport {
        counts,
        stats,
        comps: kept,
        gaps,
    }
}

/// Dedupe identity: normalized address, list price to cents, listing date.
fn dedupe_key(comp: &Comp) -> String {
    format!(
        "{}|{}|{}",
        normalize_address(&comp.address),
        comp.list_price
            .map(|price| (price * 100.0).round() as i64)
            .unwrap_or_default(),
        comp.listing_date.as_deref().unwrap_or_default()
    )
}

fn stats(comps: &[Comp]) -> ActiveStats {
    let list_prices: Vec<f64> = comps.iter().filter_map(|comp| comp.list_price).collect();
    let price_per_sqft: Vec<f64> = comps
        .iter()
        .filter_map(|comp| match (comp.list_price, comp.sqft) {
            (Some(list), Some(sqft)) if sqft > 0.0 => Some(list / sqft),
            _ => None,
        })
        .collect();
    let dom: Vec<f64> = comps
        .iter()
        .filter_map(|comp| comp.dom.map(f64::from))
        .collect();
    let beds: Vec<f64> = comps.iter().filter_map(|comp| comp.beds).collect();
    let baths: Vec<f64> = comps.iter().filter_map(|comp| comp.baths).collect();

    ActiveStats {
        count: comps.len(),
        median_list_price: median(&list_prices),
        min_list_price: list_prices.iter().copied().reduce(f64::min),
        max_list_price: list_prices.iter().copied().reduce(f64::max),
        median_price_per_sqft: median(&price_per_sqft),
        median_dom: median(&dom),
        median_beds: median(&beds),
        median_baths: median(&baths),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> ActiveReport {
        let csv = concat!(
            "MLS #,Street Address,Property Type,List Price,Listing Date,Days on Market,Bdrms,Bath,Living Sq Ft,Year Built,Lot Size Acres,Listing Status\n",
            "A100,100 Test Road,Single Family,\"$400,000\",2026-01-05,20,3,2,\"1,800\",1998,1.2,Active\n",
            "A101,200 Test Road,Single Family,\"$500,000\",2026-01-06,30,4,3,\"2,200\",2005,0.8,Pending\n",
            "A102,300 Test Road,Condo,\"$300,000\",2026-01-07,10,2,1,\"1,100\",1985,,Coming Soon\n",
            "A103,400 Test Road,Single Family,$0,2026-01-08,5,3,2,1500,1990,2.0,Active\n",
            "A104,500 Test Road,Single Family,\"$600,000\",2026-01-09,15,4,3,2400,2010,1.0,Sold\n",
            "A105,600 Test Road,Single Family,\"$350,000\",2026-01-10,25,2,1,1200,1970,0.5,Expired\n",
            "A100,100 Test Road,Single Family,\"$400,000\",2026-01-05,20,3,2,\"1,800\",1998,1.2,Active\n",
        );
        parse_reader(csv.as_bytes()).expect("active report")
    }

    #[test]
    fn counts_and_stats_match_the_synthetic_export() {
        let report = fixture();

        assert_eq!(report.counts.read, 7);
        assert_eq!(report.counts.kept, 3);
        assert_eq!(report.counts.excluded_status, 2);
        assert_eq!(report.counts.excluded_zero_price, 1);
        assert_eq!(report.counts.dropped_duplicate, 1);

        let stats = &report.stats;
        assert_eq!(stats.count, 3);
        assert_eq!(stats.median_list_price, Some(400_000.0));
        assert_eq!(stats.min_list_price, Some(300_000.0));
        assert_eq!(stats.max_list_price, Some(500_000.0));
        assert_eq!(stats.median_dom, Some(20.0));
        assert_eq!(stats.median_beds, Some(3.0));
        assert_eq!(stats.median_baths, Some(2.0));
        let psf = stats.median_price_per_sqft.expect("median $/sqft");
        assert!((psf - 500_000.0 / 2200.0).abs() < 1e-9);
    }

    #[test]
    fn active_rows_carry_listing_date_type_and_mls_id() {
        let report = fixture();
        let comp = report
            .comps
            .iter()
            .find(|comp| comp.address == "100 Test Road")
            .expect("100 Test Road");

        assert_eq!(comp.listing_date.as_deref(), Some("2026-01-05"));
        assert_eq!(comp.property_type.as_deref(), Some("Single Family"));
        assert_eq!(comp.mls_id.as_deref(), Some("A100"));
        assert_eq!(comp.status, "active");
        assert_eq!(comp.close_date, None);
        assert_eq!(comp.close_price, 0.0);
        assert_eq!(comp.list_price, Some(400_000.0));
    }

    #[test]
    fn status_filter_keeps_live_competition_only() {
        for status in [
            "Active",
            "PENDING",
            "Coming Soon",
            "backup",
            "Under Contract",
        ] {
            assert!(is_active_status(status), "{status} should be kept");
        }
        for status in ["Sold", "Closed", "Expired", "Withdrawn"] {
            assert!(!is_active_status(status), "{status} should be dropped");
        }
    }

    #[test]
    fn duplicates_collapse_on_address_price_and_listing_date() {
        let csv = concat!(
            "address,status,list_price,listing_date\n",
            "100 Test Road,Active,400000,2026-01-05\n",
            "100 test road.,Active,\"$400,000\",01/05/2026\n",
            "100 Test Road,Active,410000,2026-01-05\n",
        );
        let report = parse_reader(csv.as_bytes()).expect("report");

        assert_eq!(report.counts.kept, 2);
        assert_eq!(report.counts.dropped_duplicate, 1);
    }

    #[test]
    fn a_missing_optional_column_is_one_gap() {
        let csv = concat!(
            "address,status,list_price\n",
            "100 Test Road,Active,400000\n",
        );
        let report = parse_reader(csv.as_bytes()).expect("report");

        assert_eq!(report.counts.kept, 1);
        assert!(report.gaps.iter().any(|gap| gap.column == "listing_date"));
        assert!(report.gaps.iter().any(|gap| gap.column == "sqft"));
        assert!(report.gaps.iter().any(|gap| gap.column == "dom"));
        assert_eq!(report.stats.median_price_per_sqft, None);
    }

    #[test]
    fn missing_required_columns_are_all_named() {
        let csv = "address\n100 Test Road\n";
        let error = parse_reader(csv.as_bytes()).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("status"), "{message}");
        assert!(message.contains("list_price"), "{message}");
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn empty_csv_reports_zero_counts() {
        let csv = "address,status,list_price\n";
        let report = parse_reader(csv.as_bytes()).expect("report");

        assert_eq!(report.counts.read, 0);
        assert_eq!(report.counts.kept, 0);
        assert_eq!(report.stats.median_list_price, None);
    }
}
