//! Stable data shapes shared by every layer of listing-intel.

use serde::{Deserialize, Serialize};

/// One parcel row from the Vermont grand list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Parcel {
    pub span: String,
    /// The statewide parcel id (`PARCID`), e.g. `024-3-142-000`.
    #[serde(default)]
    pub parcid: Option<String>,
    pub town: String,
    pub address: String,
    pub owner: Option<String>,
    /// VCGI's `HSDECL` homestead-declaration flag. `Some(true)` is a
    /// homestead-declared parcel (`Y`), `Some(false)` an explicit non-homestead
    /// parcel (`N`), and `None` when the parcel layer did not report the flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homestead_declared: Option<bool>,
    pub acres: Option<f64>,
    pub land_value: Option<i64>,
    pub improvement_value: Option<i64>,
    /// The value total: the reported land+improvement split when it is
    /// nonzero, otherwise VCGI's `REAL_FLV`, which still carries the total
    /// when the split is zero or absent.
    pub total_value: Option<i64>,
    /// The grand list year the pack states: the town registry's published
    /// year when it has one, otherwise the VCGI `GLYEAR` below.
    pub gl_year: Option<i32>,
    /// The raw VCGI `GLYEAR`, kept when the registry overrides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcgi_gl_year: Option<i32>,
}

impl Parcel {
    /// The parcel layer's own grand list year. The registry's published year
    /// lives in `gl_year`; `vcgi_gl_year` keeps the raw `GLYEAR` in that case.
    pub fn vcgi_year(&self) -> Option<i32> {
        self.vcgi_gl_year.or(self.gl_year)
    }
}

/// One property transfer row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    pub span: String,
    pub close_date: Option<String>,
    pub price: Option<f64>,
    pub deed_book: Option<String>,
    pub deed_page: Option<String>,
    pub exemption: Option<String>,
    pub property_category: Option<String>,
    pub acres: Option<f64>,
    /// `vcgi` or `ptt`. Every row names the layer it came from.
    pub source: String,
    /// The PTT return number (DLN in older files, returnID in newer files).
    pub dln: Option<String>,
    pub received_date: Option<String>,
    pub posted_date: Option<String>,
    pub street: Option<String>,
    pub town: Option<String>,
    pub real_property_price_paid: Option<f64>,
    pub town_code: Option<String>,
    pub parcel_id: Option<String>,
    pub seller: Option<String>,
    pub buyer: Option<String>,
    pub sellers: Vec<String>,
    pub buyers: Vec<String>,
}

/// One sold comp from the agent's MLS export.
///
/// `close_date` is normalized to `YYYY-MM-DD`. `close_price` is always present
/// for a kept row; the zero row is counted and excluded before this shape is
/// used. Optional fields stay `None` when the export or the row does not carry
/// them, and are never invented.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comp {
    pub address: String,
    pub status: String,
    pub close_date: Option<String>,
    pub close_price: f64,
    pub list_price: Option<f64>,
    pub dom: Option<u32>,
    pub beds: Option<f64>,
    pub baths: Option<f64>,
    pub sqft: Option<f64>,
    pub year_built: Option<i32>,
    pub lot_acres: Option<f64>,
    /// Active rows only; sold rows leave this `None`.
    pub listing_date: Option<String>,
    pub property_type: Option<String>,
    pub mls_id: Option<String>,
    /// The layer the row came from. `csv` in v0.1.
    pub source: String,
}

/// One rental comp from the agent's rental CSV.
///
/// `date` is normalized to `YYYY-MM-DD`. `rent` is always present for a kept
/// row; a row without a positive rent is skipped before this shape is used.
/// Optional fields stay `None` when the export or the row does not carry them,
/// and are never invented.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RentalComp {
    pub address: String,
    pub rent: f64,
    pub beds: Option<f64>,
    pub baths: Option<f64>,
    pub sqft: Option<f64>,
    pub date: Option<String>,
}

/// Where a figure came from and when it was retrieved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceRef {
    pub url: String,
    pub retrieved_at: String,
}

/// Everything the parcel command returns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParcelReport {
    pub parcel: Parcel,
    pub transfers: Vec<Transfer>,
    pub sources: Vec<SourceRef>,
    /// Set when the resolver matched a stored address that differs from the
    /// requested address. The note asks a person to confirm the stored value.
    pub match_note: Option<String>,
}

impl ParcelReport {
    /// Render the report as stable, pretty JSON.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// One dated market figure.
///
/// `value` is in the unit the metric reports: dollars for ZHVI, ZORI, and the
/// median sale price; a rate percent for `MORTGAGE30US`; an index level for the
/// HPI series; a count for inventory. `yoy_pct` is `None` when the source has no
/// reading about twelve months earlier. `vintage` is the source file's
/// `Last-Modified` date when the source reports one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketPoint {
    pub source: String,
    pub metric: String,
    pub geo: String,
    pub date: String,
    pub value: f64,
    pub yoy_pct: Option<f64>,
    pub source_url: String,
    pub retrieved_at: String,
    pub vintage: Option<String>,
}

/// One missing market reading, named rather than filled with a zero.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketGap {
    pub source: String,
    pub metric: String,
    pub geo: String,
    pub message: String,
}

/// One Vermont county, as the VCGI boundary layers report it.
///
/// `fips` is the five-digit county FIPS code (`CNTYGEOID`), which FRED uses in
/// the `ATNHPIUS<fips>A` house-price-index series id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct County {
    /// `Chittenden County`, from the county layer's `CNTYNAME`.
    pub name: String,
    /// `50007`, from the county layer's `CNTYGEOID`.
    pub fips: String,
    /// The county boundary layer the name and FIPS came from.
    pub source_url: String,
    pub retrieved_at: String,
}

/// The stable JSON object for one market run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarketReport {
    pub zip: String,
    pub points: Vec<MarketPoint>,
    pub gaps: Vec<MarketGap>,
    /// The county resolved from the parcel town's boundary polygon; `None`
    /// when no polygon matched or the lookup was skipped.
    #[serde(default)]
    pub county: Option<County>,
}

impl MarketReport {
    /// Render the report as stable, pretty JSON.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}
