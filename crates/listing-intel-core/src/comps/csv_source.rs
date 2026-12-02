//! The agent's CSV export: header aliases, value cleanup, and row parsing.
//!
//! Header matching is case-insensitive and ignores spaces and underscores, so
//! `Close Price`, `close_price`, and `CLOSEPRICE` are the same column. A
//! missing required header is bad input and names every missing column. A
//! missing optional header is reported once by the caller as a gap.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use csv::{ReaderBuilder, StringRecord, Trim};

use super::{CompsSource, Gap, LoadedComps};
use crate::error::{Error, Result};
use crate::types::Comp;

/// The canonical columns the CLI understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Column {
    Address,
    Status,
    CloseDate,
    ClosePrice,
    ListPrice,
    ListingDate,
    Dom,
    Beds,
    Baths,
    Sqft,
    YearBuilt,
    LotAcres,
    PropertyType,
    MlsId,
}

impl Column {
    pub const ALL: [Column; 14] = [
        Column::Address,
        Column::Status,
        Column::CloseDate,
        Column::ClosePrice,
        Column::ListPrice,
        Column::ListingDate,
        Column::Dom,
        Column::Beds,
        Column::Baths,
        Column::Sqft,
        Column::YearBuilt,
        Column::LotAcres,
        Column::PropertyType,
        Column::MlsId,
    ];

    pub const REQUIRED: [Column; 4] = [
        Column::Address,
        Column::Status,
        Column::CloseDate,
        Column::ClosePrice,
    ];

    /// Required for an active/pending export.
    pub const ACTIVE_REQUIRED: [Column; 3] = [Column::Address, Column::Status, Column::ListPrice];

    /// Optional fields an active/pending export may carry.
    pub const ACTIVE_OPTIONAL: [Column; 9] = [
        Column::ListingDate,
        Column::Dom,
        Column::Beds,
        Column::Baths,
        Column::Sqft,
        Column::YearBuilt,
        Column::LotAcres,
        Column::PropertyType,
        Column::MlsId,
    ];

    /// Canonical name used in output and error messages.
    pub fn name(self) -> &'static str {
        match self {
            Column::Address => "address",
            Column::Status => "status",
            Column::CloseDate => "close_date",
            Column::ClosePrice => "close_price",
            Column::ListPrice => "list_price",
            Column::ListingDate => "listing_date",
            Column::Dom => "dom",
            Column::Beds => "beds",
            Column::Baths => "baths",
            Column::Sqft => "sqft",
            Column::YearBuilt => "year_built",
            Column::LotAcres => "lot_acres",
            Column::PropertyType => "property_type",
            Column::MlsId => "mls_id",
        }
    }

    /// Accepted header spellings besides the canonical name.
    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Column::Address => &[
                "property_address",
                "street_address",
                "street address",
                "property address",
            ],
            Column::Status => &["listing_status", "sale_status"],
            Column::CloseDate => &[
                "sold_date",
                "sale_date",
                "close date",
                "sold date",
                "closing date",
            ],
            Column::ClosePrice => &["sold_price", "sale_price", "close price", "sold price"],
            Column::ListPrice => &["asking_price", "list price"],
            Column::ListingDate => &["listing date", "list_date", "date listed"],
            Column::Dom => &["days_on_market", "days on market", "dom"],
            Column::Beds => &["bedrooms", "bd", "bdrms", "br"],
            Column::Baths => &["bathrooms", "ba", "bath", "baths"],
            Column::Sqft => &[
                "living_area",
                "living area",
                "square_feet",
                "sq ft",
                "sq. ft.",
                "living sq ft",
                "living sqft",
            ],
            Column::YearBuilt => &["year built", "yr_built"],
            Column::LotAcres => &[
                "acres",
                "lot_size",
                "lot size",
                "lot acres",
                "lot size acres",
            ],
            Column::PropertyType => &["type", "prop_type", "prop type", "property class"],
            Column::MlsId => &["listing_id", "mls_number", "mls #", "mls#", "mls number"],
        }
    }

    pub fn is_required(self) -> bool {
        Self::REQUIRED.contains(&self)
    }

    /// One reported gap for a column the header did not carry.
    pub fn gap(self) -> Gap {
        let dependent = match self {
            Column::ListPrice => Some("median list-to-sale ratio omitted"),
            Column::Dom => Some("median days on market omitted"),
            Column::Sqft => Some("median price per square foot and quartiles omitted"),
            _ => None,
        };
        let message = match dependent {
            Some(note) => format!("column '{}' not found; {note}", self.name()),
            None => format!("column '{}' not found; field left null", self.name()),
        };
        Gap {
            column: self.name().to_string(),
            message,
        }
    }
}

/// A CSV file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvSource {
    path: PathBuf,
}

impl CsvSource {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl CompsSource for CsvSource {
    fn load(&self) -> Result<LoadedComps> {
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

/// Parse any CSV reader. Kept separate from [`CsvSource`] so tests stay fileless.
pub fn parse_reader<R: Read>(reader: R) -> Result<LoadedComps> {
    let mut parser = ReaderBuilder::new()
        .trim(Trim::All)
        .flexible(true)
        .from_reader(reader);

    let headers = parser.headers().map_err(csv_error)?.clone();
    if headers.is_empty() || headers.iter().all(str::is_empty) {
        return Err(Error::BadInput("CSV has no header row".to_string()));
    }
    let optional: Vec<Column> = Column::ALL
        .iter()
        .copied()
        .filter(|column| !column.is_required() && *column != Column::ListingDate)
        .collect();
    let index = HeaderIndex::parse(&headers, &Column::REQUIRED, &optional)?;

    let mut rows = Vec::new();
    for record in parser.records() {
        let record = record.map_err(csv_error)?;
        if record.iter().all(|field| field.trim().is_empty()) {
            continue;
        }
        rows.push(index.to_comp(&record));
    }

    Ok(LoadedComps {
        rows,
        missing_optional: index.missing_optional,
    })
}

pub(crate) struct HeaderIndex {
    positions: HashMap<Column, usize>,
    pub(crate) missing_optional: Vec<Column>,
}

impl HeaderIndex {
    pub(crate) fn parse(
        headers: &StringRecord,
        required: &[Column],
        optional: &[Column],
    ) -> Result<Self> {
        let mut positions = HashMap::new();
        for (index, header) in headers.iter().enumerate() {
            if let Some(column) = column_for_header(header) {
                positions.entry(column).or_insert(index);
            }
        }

        let missing_required: Vec<&str> = required
            .iter()
            .filter(|column| !positions.contains_key(column))
            .map(|column| column.name())
            .collect();
        if !missing_required.is_empty() {
            return Err(Error::BadInput(format!(
                "missing required CSV column(s): {}",
                missing_required.join(", ")
            )));
        }

        let missing_optional = optional
            .iter()
            .filter(|column| !positions.contains_key(column))
            .copied()
            .collect();

        Ok(Self {
            positions,
            missing_optional,
        })
    }

    pub(crate) fn field<'a>(&self, record: &'a StringRecord, column: Column) -> &'a str {
        self.positions
            .get(&column)
            .and_then(|index| record.get(*index))
            .unwrap_or("")
            .trim()
    }

    fn to_comp(&self, record: &StringRecord) -> Comp {
        Comp {
            address: self.field(record, Column::Address).to_string(),
            status: self.field(record, Column::Status).to_ascii_lowercase(),
            close_date: parse_date(self.field(record, Column::CloseDate)),
            close_price: parse_price(self.field(record, Column::ClosePrice)).unwrap_or(0.0),
            list_price: parse_price(self.field(record, Column::ListPrice)),
            dom: parse_u32(self.field(record, Column::Dom)),
            beds: parse_number(self.field(record, Column::Beds)),
            baths: parse_number(self.field(record, Column::Baths)),
            sqft: parse_number(self.field(record, Column::Sqft)),
            year_built: parse_i32(self.field(record, Column::YearBuilt)),
            lot_acres: parse_number(self.field(record, Column::LotAcres)),
            listing_date: None,
            property_type: non_empty(self.field(record, Column::PropertyType)),
            mls_id: non_empty(self.field(record, Column::MlsId)),
            source: "csv".to_string(),
        }
    }
}

/// A non-empty trimmed cell, or `None`.
pub(crate) fn non_empty(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

/// Header identity: lowercase, no spaces, no underscores, no byte-order mark.
pub(crate) fn normalize_header(value: &str) -> String {
    value
        .trim_start_matches('\u{feff}')
        .to_ascii_lowercase()
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '_')
        .collect()
}

fn column_for_header(header: &str) -> Option<Column> {
    let key = normalize_header(header);
    if key.is_empty() {
        return None;
    }
    Column::ALL.into_iter().find(|column| {
        normalize_header(column.name()) == key
            || column
                .aliases()
                .iter()
                .any(|alias| normalize_header(alias) == key)
    })
}

/// A sold row. Status is expected to be trimmed and lowercased already.
pub fn is_sold(status: &str) -> bool {
    let status = status.trim().to_ascii_lowercase();
    status.contains("sold") || status.contains("closed") || status == "sld" || status == "c"
}

/// An active/pending row is one whose status names live competition.
pub fn is_active_status(status: &str) -> bool {
    let status = status.trim().to_ascii_lowercase();
    [
        "active",
        "pending",
        "coming soon",
        "backup",
        "under contract",
    ]
    .iter()
    .any(|token| status.contains(token))
}

/// Strip `$`, commas, and whitespace, then parse.
pub fn parse_price(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .chars()
        .filter(|character| !matches!(character, '$' | ',') && !character.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse().ok()
}

pub(crate) fn parse_number(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .chars()
        .filter(|character| !matches!(character, ',') && !character.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    cleaned.parse().ok()
}

pub(crate) fn parse_u32(raw: &str) -> Option<u32> {
    parse_number(raw).and_then(|value| {
        if value >= 0.0 && value.fract() == 0.0 && value <= u32::MAX as f64 {
            Some(value as u32)
        } else {
            None
        }
    })
}

pub(crate) fn parse_i32(raw: &str) -> Option<i32> {
    parse_number(raw).and_then(|value| {
        if value.fract() == 0.0 && value >= i32::MIN as f64 && value <= i32::MAX as f64 {
            Some(value as i32)
        } else {
            None
        }
    })
}

/// Accept `YYYY-MM-DD`, `MM/DD/YYYY`, and `MM/DD/YY`; return `YYYY-MM-DD`.
///
/// The slash form is routed by the year token's length so `03/01/26` cannot be
/// read as year 26 by the four-digit format.
pub fn parse_date(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let two_digit_year = raw.split('/').nth(2).is_some_and(|year| year.len() == 2);
    let formats: &[&str] = if two_digit_year {
        &["%m/%d/%y"]
    } else {
        &["%Y-%m-%d", "%m/%d/%Y"]
    };
    for format in formats {
        if let Ok(date) = NaiveDate::parse_from_str(raw, format) {
            return Some(date.format("%Y-%m-%d").to_string());
        }
    }
    None
}

fn csv_error(error: csv::Error) -> Error {
    Error::BadInput(format!("CSV parse error: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(csv: &'static str) -> LoadedComps {
        parse_reader(csv.as_bytes()).expect("parse")
    }

    #[test]
    fn header_aliases_match_ignoring_case_spaces_and_underscores() {
        let csv = concat!(
            "PROPERTY ADDRESS,listing_status,Sold Date,Sold Price,Asking Price,",
            "Days on Market,Bedrooms,Bathrooms,Living Area,Year Built,Lot Size,Type,MLS Number\n",
            "1 Alias Way,sold,2026-01-10,\"$300,000\",\"$310,000\",40,3,2,\"1,500\",1995,0.5,SFH,ABC1\n",
        );
        let loaded = load(csv);
        assert!(loaded.missing_optional.is_empty());

        let comp = &loaded.rows[0];
        assert_eq!(comp.address, "1 Alias Way");
        assert_eq!(comp.status, "sold");
        assert_eq!(comp.close_date.as_deref(), Some("2026-01-10"));
        assert_eq!(comp.close_price, 300_000.0);
        assert_eq!(comp.list_price, Some(310_000.0));
        assert_eq!(comp.dom, Some(40));
        assert_eq!(comp.beds, Some(3.0));
        assert_eq!(comp.baths, Some(2.0));
        assert_eq!(comp.sqft, Some(1500.0));
        assert_eq!(comp.year_built, Some(1995));
        assert_eq!(comp.lot_acres, Some(0.5));
        assert_eq!(comp.source, "csv");
    }

    #[test]
    fn primemls_headers_parse_and_leave_listing_date_none_for_sold_rows() {
        let csv = concat!(
            "MLS #,Street Address,Property Class,Sold Price,Sold Date,List Price,",
            "Days on Market,Bdrms,Bath,Living Sq Ft,Year Built,Lot Size Acres,Listing Status\n",
            "P001,100 Test Road,Single Family,\"$295,000\",2026-01-10,\"$300,000\",30,3,2.5,\"1,500\",1995,1.10,Sold\n",
        );
        let comp = &load(csv).rows[0];

        assert_eq!(comp.address, "100 Test Road");
        assert_eq!(comp.close_date.as_deref(), Some("2026-01-10"));
        assert_eq!(comp.close_price, 295_000.0);
        assert_eq!(comp.list_price, Some(300_000.0));
        assert_eq!(comp.beds, Some(3.0));
        assert_eq!(comp.baths, Some(2.5));
        assert_eq!(comp.sqft, Some(1500.0));
        assert_eq!(comp.lot_acres, Some(1.1));
        assert_eq!(comp.property_type.as_deref(), Some("Single Family"));
        assert_eq!(comp.mls_id.as_deref(), Some("P001"));
        assert_eq!(comp.listing_date, None);
    }

    #[test]
    fn primemls_square_foot_spellings_match() {
        for header in ["Sq Ft", "Sq. Ft.", "Living Sq Ft", "Living Sqft", "SQFT"] {
            let csv = format!(
                "address,status,close_date,close_price,{header}\n1 A Way,sold,2026-01-01,100000,1500\n"
            );
            let loaded = parse_reader(csv.as_bytes()).expect("parse");
            assert_eq!(loaded.rows[0].sqft, Some(1500.0), "header {header}");
        }
    }

    #[test]
    fn missing_required_column_errors_and_names_every_missing_one() {
        let csv = "address,status\n1 Broken Way,sold\n";
        let error = parse_reader(csv.as_bytes()).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("close_date"), "{message}");
        assert!(message.contains("close_price"), "{message}");
        assert_eq!(error.exit_code(), 2);
    }

    #[test]
    fn missing_optional_column_is_one_gap_per_column() {
        let csv = "address,status,close_date,close_price\n1 Gap Way,sold,2026-01-01,1\n";
        let loaded = load(csv);

        assert!(loaded.missing_optional.contains(&Column::Sqft));
        assert!(loaded.missing_optional.contains(&Column::ListPrice));
        assert!(!loaded.missing_optional.contains(&Column::Address));
    }

    #[test]
    fn price_cleanup_strips_dollar_commas_and_spaces() {
        assert_eq!(parse_price(" $1,234,567 "), Some(1_234_567.0));
        assert_eq!(parse_price("300000"), Some(300_000.0));
        assert_eq!(parse_price(""), None);
        assert_eq!(parse_price("n/a"), None);
    }

    #[test]
    fn date_formats_normalize_to_iso() {
        assert_eq!(parse_date("2026-01-10").as_deref(), Some("2026-01-10"));
        assert_eq!(parse_date("01/10/2026").as_deref(), Some("2026-01-10"));
        assert_eq!(parse_date("01/10/26").as_deref(), Some("2026-01-10"));
        assert_eq!(parse_date("2026-13-01"), None);
        assert_eq!(parse_date(""), None);
    }

    #[test]
    fn status_is_trimmed_and_lowercased() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 Status Way,  CLOSED  ,2026-01-01,100000\n",
        );
        let loaded = load(csv);
        assert_eq!(loaded.rows[0].status, "closed");
        assert!(is_sold(&loaded.rows[0].status));
    }

    #[test]
    fn sold_spellings_are_exact_to_the_contract() {
        assert!(is_sold("sold"));
        assert!(is_sold("SOLD"));
        assert!(is_sold("closed"));
        assert!(is_sold(" sld "));
        assert!(is_sold("C"));
        assert!(!is_sold("active"));
        assert!(!is_sold("pending"));
        assert!(!is_sold("expired"));
    }

    #[test]
    fn blank_optional_cells_become_none() {
        let csv = concat!(
            "address,status,close_date,close_price,list_price,dom,beds,baths,sqft,year_built,lot_acres\n",
            "1 Blank Way,sold,2026-01-01,300000,,,,,,\n",
        );
        let comp = &load(csv).rows[0];
        assert_eq!(comp.list_price, None);
        assert_eq!(comp.dom, None);
        assert_eq!(comp.beds, None);
        assert_eq!(comp.baths, None);
        assert_eq!(comp.sqft, None);
        assert_eq!(comp.year_built, None);
        assert_eq!(comp.lot_acres, None);
    }

    #[test]
    fn unparseable_close_price_becomes_zero_for_the_zero_bucket() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "1 Odd Way,sold,2026-01-01,not-a-price\n",
        );
        assert_eq!(load(csv).rows[0].close_price, 0.0);
    }

    #[test]
    fn empty_and_blank_rows_are_ignored() {
        let csv = concat!(
            "address,status,close_date,close_price\n",
            "\n",
            "1 Real Way,sold,2026-01-01,100000\n",
        );
        assert_eq!(load(csv).rows.len(), 1);
    }
}
