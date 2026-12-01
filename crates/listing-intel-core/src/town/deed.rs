//! Saved RECORDhub deed-index rows: instrument date, type, parties, book/page.
//!
//! RECORDhub has no guest search and its terms forbid automated access, so this
//! module never fetches. A human copies the results table; the report parses the
//! paste. The index is free, images are paid, and the portal's published
//! coverage lags the recording date. The report says so.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

use super::normalize_date;

/// The two states a deed lookup can be in. Silence is not an empty result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeedStatus {
    NotQueried,
    Queried,
}

impl DeedStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotQueried => "not_queried",
            Self::Queried => "queried",
        }
    }
}

/// One instrument row copied from the RECORDhub results grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeedRow {
    /// Normalized to `YYYY-MM-DD`.
    pub date: String,
    /// The instrument type. Serialized as `type`; `instrument` is the Rust name.
    #[serde(rename = "type")]
    pub instrument: String,
    pub party_one: Option<String>,
    pub party_two: Option<String>,
    pub description: Option<String>,
    pub book_page: String,
    pub scan_pages: Option<i64>,
}

/// The parsed index for one parcel, plus the portal's published coverage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeedReport {
    pub status: DeedStatus,
    pub coverage_from: String,
    pub coverage_thru: String,
    pub rows: Vec<DeedRow>,
    pub source: String,
    pub retrieved_at: String,
}

impl DeedReport {
    /// No paste was supplied. The rows are unknown, not zero.
    pub fn not_queried(
        coverage_from: impl Into<String>,
        coverage_thru: impl Into<String>,
        source: impl Into<String>,
        retrieved_at: impl Into<String>,
    ) -> Self {
        Self {
            status: DeedStatus::NotQueried,
            coverage_from: coverage_from.into(),
            coverage_thru: coverage_thru.into(),
            rows: Vec::new(),
            source: source.into(),
            retrieved_at: retrieved_at.into(),
        }
    }

    /// A paste parsed into at least one row.
    pub fn queried(
        rows: Vec<DeedRow>,
        coverage_from: impl Into<String>,
        coverage_thru: impl Into<String>,
        source: impl Into<String>,
        retrieved_at: impl Into<String>,
    ) -> Self {
        Self {
            status: DeedStatus::Queried,
            coverage_from: coverage_from.into(),
            coverage_thru: coverage_thru.into(),
            rows,
            source: source.into(),
            retrieved_at: retrieved_at.into(),
        }
    }

    pub fn status_label(&self) -> &'static str {
        self.status.as_str()
    }
}

/// Parse a tab-separated or comma-separated RECORDhub results table.
///
/// Header names are case-insensitive and spacing-insensitive. Required columns
/// are Date, Type, and Book/Page; the parties, description, and scan pages are
/// optional. Every row that carries the three required values is kept — a
/// mortgage or lien with its own book/page is related evidence, not noise.
pub fn parse_deed_paste(text: &str) -> Result<Vec<DeedRow>> {
    let delimiter = if text
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.contains('\t'))
    {
        b'\t'
    } else {
        b','
    };

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers = reader
        .headers()
        .map_err(|error| Error::BadInput(error.to_string()))?
        .clone();

    let mut columns: HashMap<String, usize> = HashMap::new();
    for (index, header) in headers.iter().enumerate() {
        columns.insert(normalize_header(header), index);
    }

    let date = required_column(&columns, &["date"])?;
    let instrument = required_column(&columns, &["type"])?;
    let book_page = required_column(&columns, &["bookpage", "book"])?;
    let party_one = columns.get("partyone").copied();
    let party_two = columns.get("partytwo").copied();
    let description = columns.get("description").copied();
    let scan_pages = columns
        .get("scanpages")
        .or_else(|| columns.get("scanpage"))
        .copied();

    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|error| Error::BadInput(error.to_string()))?;
        let cell = |index: Option<usize>| {
            index
                .and_then(|index| record.get(index))
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };

        let Some(raw_date) = cell(Some(date)) else {
            continue;
        };
        let Some(row_type) = cell(Some(instrument)) else {
            continue;
        };
        let Some(page) = cell(Some(book_page)) else {
            continue;
        };

        rows.push(DeedRow {
            date: normalize_date(&raw_date).unwrap_or(raw_date),
            instrument: row_type,
            party_one: cell(party_one),
            party_two: cell(party_two),
            description: cell(description),
            book_page: normalize_book_page(&page),
            scan_pages: cell(scan_pages).and_then(|value| first_digits(&value)),
        });
    }

    Ok(rows)
}

fn required_column(columns: &HashMap<String, usize>, names: &[&str]) -> Result<usize> {
    names
        .iter()
        .find_map(|name| columns.get(*name).copied())
        .ok_or_else(|| {
            Error::BadInput(format!(
                "deed paste is missing the {} column",
                names.join(" or ")
            ))
        })
}

/// Lowercase and drop everything that is not a letter or digit. `Party One`,
/// `party_one`, and `Party  One` all become `partyone`.
fn normalize_header(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

/// `100 / 1` becomes `100/1`; anything without a slash passes through.
fn normalize_book_page(value: &str) -> String {
    match value.split_once('/') {
        Some((book, page)) => format!("{}/{}", book.trim(), page.trim()),
        None => value.trim().to_string(),
    }
}

fn first_digits(value: &str) -> Option<i64> {
    let digits: String = value
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(|character| character.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/town")
            .join(name);
        std::fs::read_to_string(path).expect("fixture")
    }

    #[test]
    fn parses_the_tsv_header_and_keeps_both_instruments() {
        let rows = parse_deed_paste(&fixture("deed.tsv")).expect("rows");

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].instrument, "DEED");
        assert_eq!(rows[0].book_page, "100/1");
        assert_eq!(rows[0].party_one.as_deref(), Some("TEST SELLER"));
        assert_eq!(rows[0].party_two.as_deref(), Some("TEST BUYER"));
        assert_eq!(rows[0].scan_pages, Some(2));
        assert_eq!(rows[1].instrument, "MORTGAGE");
        assert_eq!(rows[1].book_page, "100/2");
        assert_eq!(rows[1].party_one.as_deref(), Some("TEST BUYER"));
        assert_eq!(rows[1].party_two.as_deref(), Some("TEST BANK"));
        assert_eq!(rows[1].scan_pages, Some(2));
    }

    #[test]
    fn parses_comma_rows_and_header_aliases() {
        let text = "date,type,Party One,Party Two,Description,Book/Page,Scan Pages\n\
                    11/01/2019,DEED,SELLER ONE,BUYER ONE,Amount: $1.00,100/1,4\n";
        let rows = parse_deed_paste(text).expect("rows");

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].party_one.as_deref(), Some("SELLER ONE"));
        assert_eq!(rows[0].party_two.as_deref(), Some("BUYER ONE"));
        assert_eq!(rows[0].description.as_deref(), Some("Amount: $1.00"));
        assert_eq!(rows[0].book_page, "100/1");
    }

    #[test]
    fn normalizes_slash_dates_and_passes_iso_through() {
        let text = "Date\tType\tBook/Page\n\
                    11/01/2019\tDEED\t100/1\n\
                    2021-03-15\tMORTGAGE\t100/2\n";
        let rows = parse_deed_paste(text).expect("rows");

        assert_eq!(rows[0].date, "2019-11-01");
        assert_eq!(rows[1].date, "2021-03-15");
    }

    #[test]
    fn a_missing_required_column_is_a_named_error() {
        let error = parse_deed_paste("Date\tParty One\n11/01/2019\tSELLER\n").unwrap_err();

        assert!(matches!(error, Error::BadInput(_)));
        assert!(error.to_string().contains("type"));
    }
}
