//! The agent's rental CSV export: header aliases, value cleanup, and row parsing.
//!
//! Header matching is case-insensitive and ignores spaces and underscores, so
//! `Monthly Rent`, `monthly_rent`, and `MONTHLYRENT` are the same column. A
//! missing required header is bad input and names every missing column. A
//! missing optional header is reported once by the caller as a gap.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use csv::{ReaderBuilder, StringRecord, Trim};

use crate::comps::Gap;
use crate::comps::csv_source::{normalize_header, parse_date, parse_number, parse_price};
use crate::error::{Error, Result};
use crate::types::RentalComp;

use super::RentalsSource;

/// The canonical rental columns the CLI understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RentalColumn {
    Address,
    Rent,
    Beds,
    Baths,
    Sqft,
    Date,
}

impl RentalColumn {
    pub const ALL: [RentalColumn; 6] = [
        RentalColumn::Address,
        RentalColumn::Rent,
        RentalColumn::Beds,
        RentalColumn::Baths,
        RentalColumn::Sqft,
        RentalColumn::Date,
    ];

    pub const REQUIRED: [RentalColumn; 2] = [RentalColumn::Address, RentalColumn::Rent];

    /// Canonical name used in output and error messages.
    pub fn name(self) -> &'static str {
        match self {
            RentalColumn::Address => "address",
            RentalColumn::Rent => "rent",
            RentalColumn::Beds => "beds",
            RentalColumn::Baths => "baths",
            RentalColumn::Sqft => "sqft",
            RentalColumn::Date => "date",
        }
    }

    /// Accepted header spellings besides the canonical name.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            RentalColumn::Address => &[],
            RentalColumn::Rent => &["monthly_rent", "rent_amount"],
            RentalColumn::Beds => &["bedrooms"],
            RentalColumn::Baths => &["bathrooms"],
            RentalColumn::Sqft => &["living_area"],
            RentalColumn::Date => &["lease_date", "listed_date"],
        }
    }

    pub fn is_required(self) -> bool {
        Self::REQUIRED.contains(&self)
    }

    /// One reported gap for a column the header did not carry.
    pub fn gap(self) -> Gap {
        let note = match self {
            RentalColumn::Sqft => "; rent per square foot omitted",
            _ => "; field left null",
        };
        Gap {
            column: self.name().to_string(),
            message: format!("column '{}' not found{note}", self.name()),
        }
    }
}

/// Rows plus the optional columns the header did not carry and the skipped rows.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedRentals {
    pub rows: Vec<RentalComp>,
    pub missing_optional: Vec<RentalColumn>,
    /// One gap per data row that had no positive rent.
    pub skipped: Vec<Gap>,
}

/// A rental CSV file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RentalCsvSource {
    path: PathBuf,
}

impl RentalCsvSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl RentalsSource for RentalCsvSource {
    fn load(&self) -> Result<LoadedRentals> {
        let file = std::fs::File::open(&self.path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::BadInput(format!("CSV file not found: {}", self.path.display()))
            } else {
                Error::Io(error)
            }
        })?;
        parse_reader(file)
    }
}

/// Parse any CSV reader. Kept separate from [`RentalCsvSource`] so tests stay
/// fileless.
pub fn parse_reader<R: Read>(reader: R) -> Result<LoadedRentals> {
    let mut parser = ReaderBuilder::new()
        .trim(Trim::All)
        .flexible(true)
        .from_reader(reader);

    let headers = parser.headers().map_err(csv_error)?.clone();
    if headers.is_empty() || headers.iter().all(str::is_empty) {
        return Err(Error::BadInput("CSV has no header row".to_string()));
    }
    let index = HeaderIndex::parse(&headers)?;

    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    for (offset, record) in parser.records().enumerate() {
        let record = record.map_err(csv_error)?;
        if record.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        match index.to_rental(&record, offset + 1) {
            Ok(row) => rows.push(row),
            Err(gap) => skipped.push(gap),
        }
    }

    Ok(LoadedRentals {
        rows,
        missing_optional: index.missing_optional,
        skipped,
    })
}

struct HeaderIndex {
    positions: HashMap<RentalColumn, usize>,
    missing_optional: Vec<RentalColumn>,
}

impl HeaderIndex {
    fn parse(headers: &StringRecord) -> Result<Self> {
        let mut positions = HashMap::new();
        for (index, header) in headers.iter().enumerate() {
            if let Some(column) = column_for_header(header) {
                positions.entry(column).or_insert(index);
            }
        }

        let missing_required: Vec<&str> = RentalColumn::REQUIRED
            .iter()
            .filter(|column| !positions.contains_key(column))
            .map(|column| column.name())
            .collect();
        if !missing_required.is_empty() {
            return Err(Error::BadInput(format!(
                "missing required rental CSV column(s): {}",
                missing_required.join(", ")
            )));
        }

        let missing_optional = RentalColumn::ALL
            .iter()
            .filter(|column| !column.is_required() && !positions.contains_key(column))
            .copied()
            .collect();

        Ok(Self {
            positions,
            missing_optional,
        })
    }

    fn field<'a>(&self, record: &'a StringRecord, column: RentalColumn) -> &'a str {
        self.positions
            .get(&column)
            .and_then(|index| record.get(*index))
            .unwrap_or("")
            .trim()
    }

    fn to_rental(
        &self,
        record: &StringRecord,
        row_number: usize,
    ) -> std::result::Result<RentalComp, Gap> {
        let address = self.field(record, RentalColumn::Address).to_string();
        let raw_rent = self.field(record, RentalColumn::Rent);
        let Some(rent) = parse_price(raw_rent).filter(|value| *value > 0.0) else {
            let label = if address.is_empty() {
                format!("rental row {row_number}")
            } else {
                format!("rental row \"{address}\"")
            };
            let reason = if raw_rent.is_empty() {
                "rent is missing".to_string()
            } else {
                format!("rent \"{raw_rent}\" is not a positive number")
            };
            return Err(Gap {
                column: RentalColumn::Rent.name().to_string(),
                message: format!("{label} skipped: {reason}"),
            });
        };

        Ok(RentalComp {
            address,
            rent,
            beds: parse_number(self.field(record, RentalColumn::Beds)),
            baths: parse_number(self.field(record, RentalColumn::Baths)),
            sqft: parse_number(self.field(record, RentalColumn::Sqft)),
            date: parse_date(self.field(record, RentalColumn::Date)),
        })
    }
}

fn column_for_header(header: &str) -> Option<RentalColumn> {
    let key = normalize_header(header);
    if key.is_empty() {
        return None;
    }
    RentalColumn::ALL.into_iter().find(|column| {
        normalize_header(column.name()) == key
            || column
                .aliases()
                .iter()
                .any(|alias| normalize_header(alias) == key)
    })
}

fn csv_error(error: csv::Error) -> Error {
    Error::BadInput(format!("CSV parse error: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(csv: &'static str) -> LoadedRentals {
        parse_reader(csv.as_bytes()).expect("parse")
    }

    #[test]
    fn header_aliases_match_ignoring_case_spaces_and_underscores() {
        let csv = concat!(
            "ADDRESS,Monthly Rent,Bedrooms,Bathrooms,Living Area,Lease Date\n",
            "1 Alias Road,\"$2,400\",3,2,\"1,200\",02/01/2026\n",
        );
        let loaded = load(csv);

        assert!(loaded.missing_optional.is_empty());
        let comp = &loaded.rows[0];
        assert_eq!(comp.address, "1 Alias Road");
        assert_eq!(comp.rent, 2400.0);
        assert_eq!(comp.beds, Some(3.0));
        assert_eq!(comp.baths, Some(2.0));
        assert_eq!(comp.sqft, Some(1200.0));
        assert_eq!(comp.date.as_deref(), Some("2026-02-01"));
    }

    #[test]
    fn rent_amount_and_listed_date_aliases_are_accepted() {
        let csv = "address,rent amount,listed date\n1 Alias Road,\"2,500.00\",2026-03-01\n";
        let loaded = load(csv);

        assert_eq!(loaded.rows[0].rent, 2500.0);
        assert_eq!(loaded.rows[0].date.as_deref(), Some("2026-03-01"));
    }

    #[test]
    fn rent_and_sqft_cleanup_strips_symbols_and_commas() {
        let csv = concat!(
            "address,rent,sqft\n",
            "1 Clean Road,\"$2,400\",\"1,200\"\n",
            "2 Clean Road,2500,900\n",
        );
        let loaded = load(csv);

        assert_eq!(loaded.rows[0].rent, 2400.0);
        assert_eq!(loaded.rows[0].sqft, Some(1200.0));
        assert_eq!(loaded.rows[1].rent, 2500.0);
        assert_eq!(loaded.rows[1].sqft, Some(900.0));
    }

    #[test]
    fn dates_normalize_to_iso() {
        let csv = concat!(
            "address,rent,date\n",
            "1 Date Road,2000,2026-01-15\n",
            "2 Date Road,2000,02/01/2026\n",
            "3 Date Road,2000,\n",
        );
        let loaded = load(csv);

        assert_eq!(loaded.rows[0].date.as_deref(), Some("2026-01-15"));
        assert_eq!(loaded.rows[1].date.as_deref(), Some("2026-02-01"));
        assert_eq!(loaded.rows[2].date, None);
    }

    #[test]
    fn missing_required_header_errors_and_names_the_column() {
        let csv = "address,beds\n1 Broken Road,3\n";
        let error = parse_reader(csv.as_bytes()).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("rent"), "{message}");
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn missing_optional_columns_are_one_gap_each() {
        let csv = "address,rent\n1 Gap Road,2000\n";
        let loaded = load(csv);

        for column in [
            RentalColumn::Beds,
            RentalColumn::Baths,
            RentalColumn::Sqft,
            RentalColumn::Date,
        ] {
            assert!(loaded.missing_optional.contains(&column));
        }
    }

    #[test]
    fn a_bad_rent_row_is_skipped_with_a_named_gap() {
        let csv = concat!(
            "address,rent\n",
            "1 Good Road,2000\n",
            "2 Bad Road,not a rent\n",
        );
        let loaded = load(csv);

        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(loaded.skipped.len(), 1);
        assert!(loaded.skipped[0].message.contains("2 Bad Road"));
    }

    #[test]
    fn blank_cells_stay_missing() {
        let csv = "address,rent,beds,baths,sqft,date\n1 Blank Road,2000,,,,\n";
        let comp = &load(csv).rows[0];

        assert_eq!(comp.beds, None);
        assert_eq!(comp.baths, None);
        assert_eq!(comp.sqft, None);
        assert_eq!(comp.date, None);
    }
}
