//! Property research pack: assembly, rendering, and file output.
//!
//! One [`ReportData`] carries every structured block. Markdown and HTML are two
//! renderings of the same data; JSON is the data itself; `sources.csv` is one
//! row per figure. Every figure names a source and a retrieval date. Local
//! worksheet figures carry the worksheet date [`WORKSHEET_DATE`].

pub mod html;
pub mod links;
pub mod markdown;
pub mod record_facts;
pub mod records;
pub mod town_text;

pub use links::ParcelLinks;
pub use record_facts::{
    ASSESSOR_RECORD_SOURCE, GRAND_LIST_RECORD_SOURCE, RecordFacts, collect_record_facts,
    parse_assessor_text, parse_grand_list_text, parse_tax_rate_text,
};
pub use records::{
    ASSESSOR_FILE, BIDS_FILE, CERTIFICATE_OF_OCCUPANCY_FILE, DEED_FILE, MANIFEST_FILE,
    MissingRecord, PERMITS_FILE, PLANS_DIR, PreparedRecords, RECORDS_DIR, ROAD_CLASS_FILE,
    RecordCategory, RecordContext, RecordRow, RecordSources, RecordStatus, RecordsReport,
    SITE_PLAN_FILE, SURVEY_FILE, TAX_BILL_FILE, TAX_WARRANT_FILE, UTILITIES_FILE, WELL_LOG_FILE,
    ZONING_FILE, prepare_records, supplied_canonical,
};
pub use town_text::{TOWN_TEXT_DIR, TownText, collect_town_text};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::build::BuildStack;
use crate::comps::{ActiveReport, CompsReport};
use crate::error::{Error, Result};
use crate::rentals::RentalsReport;
use crate::sources::fema::FloodReport;
use crate::sources::vcgi::{COUNTIES_URL, PARCEL_LAYER, TRANSFER_LAYER};
use crate::town::TownRecord;
use crate::town::TownSources;
use crate::town::assessor::AssessorCard;
use crate::town::deed::DeedReport;
use crate::town::permits::PermitReport;
use crate::town::tax::annual_estimate;
use crate::town::title_case_town;
use crate::types::{MarketGap, MarketPoint, MarketReport, Parcel, Transfer};

/// The date the local build-cost worksheet figures were read.
pub const WORKSHEET_DATE: &str = "2026-10-02";

/// One missing input, named and tied to the section that wanted it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportGap {
    pub section: String,
    pub message: String,
}

/// One figure's source and retrieval date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRow {
    pub source: String,
    pub figure: String,
    pub url: String,
    pub retrieved_at: String,
}

impl SourceRow {
    fn new(
        source: impl Into<String>,
        figure: impl Into<String>,
        url: impl Into<String>,
        retrieved_at: impl Into<String>,
    ) -> Self {
        Self {
            source: source.into(),
            figure: figure.into(),
            url: url.into(),
            retrieved_at: retrieved_at.into(),
        }
    }
}

/// Fold one figure into a row's figure cell. The separator is `; `, and an
/// identical figure is not repeated.
fn fold_figure(row: &mut SourceRow, figure: &str) {
    let figure = figure.trim();
    if figure.is_empty() {
        return;
    }
    if row.figure.is_empty() {
        row.figure = figure.to_string();
        return;
    }
    if !row.figure.split("; ").any(|part| part == figure) {
        row.figure.push_str("; ");
        row.figure.push_str(figure);
    }
}

/// The location a source row points at. A URL is the key; a row with no URL is
/// a local worksheet, keyed by its source so the worksheet's lines fold into
/// one row.
fn source_location(row: &SourceRow) -> String {
    if row.url.trim().is_empty() {
        format!("local\u{0}{}", row.source)
    } else {
        row.url.clone()
    }
}

/// The CAMA property-card note and page the caller supplied.
///
/// Both fields are data read off the card. The report's
/// `## Assessor card (CAMA)` section prints them, and `sources.csv` cites the
/// card URL. `None` means the caller did not pass that flag; nothing is
/// invented.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CamaCard {
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

impl CamaCard {
    /// True when neither flag carries a value; a blank string counts as empty.
    pub fn is_empty(&self) -> bool {
        let blank =
            |value: &Option<String>| value.as_deref().map(str::trim).is_none_or(str::is_empty);
        blank(&self.note) && blank(&self.url)
    }
}

/// Where the four output files landed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPaths {
    pub markdown: PathBuf,
    pub html: PathBuf,
    pub json: PathBuf,
    pub sources: PathBuf,
}

/// Every block a report can carry. A block is `None` when the caller skipped it
/// or the source failed; the reason is in [`ReportData::gaps`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportData {
    pub address: String,
    /// The town the run was for, when the parcel lookup did not resolve one.
    /// The registry links and grand list year fall back to it.
    #[serde(default)]
    pub town_name: Option<String>,
    pub generated_at: String,
    pub zip: Option<String>,
    pub parcel: Option<Parcel>,
    pub parcel_retrieved_at: Option<String>,
    pub town: Option<TownRecord>,
    pub assessor: Option<AssessorCard>,
    pub assessor_paste: Option<String>,
    pub permits: Option<PermitReport>,
    pub permits_paste: Option<String>,
    pub deed: Option<DeedReport>,
    pub deed_paste: Option<String>,
    pub transfers: Vec<Transfer>,
    pub transfers_retrieved_at: Option<String>,
    pub ptt_url: Option<String>,
    pub comps: Option<CompsReport>,
    pub comps_retrieved_at: Option<String>,
    pub csv_path: Option<String>,
    /// Active and pending competition; `None` when no active CSV was passed.
    pub active_comps: Option<ActiveReport>,
    pub active_comps_retrieved_at: Option<String>,
    pub rentals: Option<RentalsReport>,
    pub rentals_retrieved_at: Option<String>,
    pub rentals_csv_path: Option<String>,
    pub market: Option<MarketReport>,
    pub build: Option<BuildStack>,
    /// The living area passed on `--sqft`, even when no cost stack was built.
    /// It is a lower-priority source for the existing-building table.
    pub requested_sqft: Option<u32>,
    /// The listing facts the agent passed on the command line. They fill the
    /// existing-building table with source `requested`.
    #[serde(default)]
    pub requested_list_price: Option<i64>,
    #[serde(default)]
    pub requested_year: Option<i64>,
    #[serde(default)]
    pub requested_beds: Option<f64>,
    #[serde(default)]
    pub requested_baths: Option<f64>,
    /// The MLS id and listing page URL the caller read the listing facts from.
    /// They make the `listing` rows traceable inside the pack.
    #[serde(default)]
    pub requested_mls_id: Option<String>,
    #[serde(default)]
    pub requested_listing_url: Option<String>,
    /// Deal-sheet facts the agent passed on the command line. They carry source
    /// `requested` and fill a row only when no live source supplies it.
    #[serde(default)]
    pub requested_span: Option<String>,
    #[serde(default)]
    pub requested_owner: Option<String>,
    #[serde(default)]
    pub requested_acres: Option<f64>,
    #[serde(default)]
    pub requested_assessed: Option<i64>,
    #[serde(default)]
    pub requested_building_value: Option<i64>,
    #[serde(default)]
    pub requested_land_value: Option<i64>,
    #[serde(default)]
    pub requested_last_sale_date: Option<String>,
    #[serde(default)]
    pub requested_last_sale_price: Option<i64>,
    #[serde(default)]
    pub requested_book: Option<String>,
    #[serde(default)]
    pub requested_page: Option<String>,
    #[serde(default)]
    pub requested_tax: Option<f64>,
    /// The CAMA card note and exact card page the caller supplied. The
    /// `## Assessor card (CAMA)` section prints them; `sources.csv` cites the
    /// card URL.
    #[serde(default)]
    pub cama: CamaCard,
    /// How the estimated annual tax was built: the homestead/nonhomestead
    /// split, the rates, and any benefit charges the rate card states.
    #[serde(default)]
    pub requested_tax_basis: Option<String>,
    /// The grand-list page the caller read the assessed value, owner, and
    /// year from. The deal sheet and `sources.csv` attribute those facts to
    /// it; a sale, deed, or tax fact keeps its own page.
    #[serde(default)]
    pub town_record_url: Option<String>,
    /// The name shown as the source for the town-record facts.
    #[serde(default = "default_town_record_label")]
    pub town_record_label: String,
    /// The page each town-record fact came from when the facts are split across
    /// documents. An empty value falls back to `town_record_url`; the label
    /// falls back to `town_record_label`.
    #[serde(default)]
    pub tax_source_url: Option<String>,
    #[serde(default)]
    pub tax_source_label: Option<String>,
    #[serde(default)]
    pub sale_source_url: Option<String>,
    #[serde(default)]
    pub sale_source_label: Option<String>,
    #[serde(default)]
    pub deed_source_url: Option<String>,
    #[serde(default)]
    pub deed_source_label: Option<String>,
    /// True when the annual tax is the caller's estimate, not the bill.
    #[serde(default)]
    pub tax_estimated: bool,
    /// The current deed, when the caller read it from the town record. It is
    /// separate from the last-sale deed above: a deed can record a transfer
    /// the transfer layer never indexed.
    #[serde(default)]
    pub requested_deed_date: Option<String>,
    #[serde(default)]
    pub requested_deed_book: Option<String>,
    #[serde(default)]
    pub requested_deed_page: Option<String>,
    /// Facts read from the saved records when VCGI and the assessor card are
    /// empty.
    #[serde(default)]
    pub records_facts: Option<RecordFacts>,
    pub flood: Option<FloodReport>,
    /// Notes under numbered checklist items: what was checked offline and what
    /// still needs a person. Keyed by item number.
    pub offline_notes: BTreeMap<u8, String>,
    /// The saved-record manifest. `None` means no record staging ran; the
    /// manifest then carries only its header.
    #[serde(default)]
    pub records: Option<RecordsReport>,
    /// Selected lines from the town text files.
    #[serde(default)]
    pub town_text: Vec<TownText>,
    pub gaps: Vec<ReportGap>,
}

impl ReportData {
    /// Every figure source row, in report order.
    pub fn source_rows(&self) -> Vec<SourceRow> {
        let mut rows = Vec::new();
        let generated_at = self.generated_at.clone();

        if let Some(parcel) = &self.parcel {
            let date = self
                .parcel_retrieved_at
                .clone()
                .unwrap_or_else(|| generated_at.clone());
            let source = "VCGI parcels";
            rows.push(SourceRow::new(
                source,
                format!("Parcel address {}", parcel.address),
                PARCEL_LAYER,
                date.clone(),
            ));
            rows.push(SourceRow::new(
                source,
                format!("SPAN {}", parcel.span),
                PARCEL_LAYER,
                date.clone(),
            ));
            if let Some(owner) = &parcel.owner {
                rows.push(SourceRow::new(
                    source,
                    format!("Owner of record {owner}"),
                    PARCEL_LAYER,
                    date.clone(),
                ));
            }
            if let Some(acres) = parcel.acres {
                rows.push(SourceRow::new(
                    source,
                    format!("Acreage {}", trim_number(acres)),
                    PARCEL_LAYER,
                    date.clone(),
                ));
            }
            for (label, value) in [
                ("Land value", parcel.land_value),
                ("Improvement value", parcel.improvement_value),
                ("Total value", parcel.total_value),
            ] {
                if let Some(value) = value {
                    rows.push(SourceRow::new(
                        source,
                        format!("{label} {}", money(value)),
                        PARCEL_LAYER,
                        date.clone(),
                    ));
                }
            }
            // The VCGI row states the parcel layer's own GLYEAR. The town
            // registry's published year is the town row's fact, never the
            // parcel layer's, so the override stays out of this row.
            if let Some(year) = parcel.vcgi_year() {
                rows.push(SourceRow::new(
                    source,
                    format!("Grand list year {year}"),
                    PARCEL_LAYER,
                    date.clone(),
                ));
            }
            if let Some(sources) = self.town_sources()
                && let Some(year) = sources.grand_list_year
            {
                rows.push(SourceRow::new(
                    format!("{} grand list", title_case_town(&parcel.town)),
                    format!("Grand list year {year}"),
                    sources.grand_list_url.trim().to_string(),
                    generated_at.clone(),
                ));
            }
        }

        if let Some(county) = self
            .market
            .as_ref()
            .and_then(|market| market.county.as_ref())
        {
            rows.push(SourceRow::new(
                "VCGI boundary",
                format!("County {} ({})", county.name, county.fips),
                COUNTIES_URL,
                county.retrieved_at.clone(),
            ));
        }

        if let Some(town) = &self.town {
            let town_name = title_case_town(&town.town);
            rows.push(SourceRow::new(
                format!("{town_name} grand list {}", town.current.year),
                format!(
                    "Assessed value {}",
                    town.current
                        .assessed
                        .map(money)
                        .unwrap_or_else(|| "not reported".to_string())
                ),
                town.current.source_url.clone(),
                town.current.retrieved_at.clone(),
            ));
            if let Some(prior) = &town.prior {
                let prior_tax = money_float(prior.total_tax);
                rows.push(SourceRow::new(
                    format!("{town_name} grand list {}", prior.year),
                    format!(
                        "Prior assessed {}; total tax {}",
                        prior
                            .assessed
                            .map(money)
                            .unwrap_or_else(|| "not reported".to_string()),
                        prior_tax
                    ),
                    prior.source_url.clone(),
                    prior.retrieved_at.clone(),
                ));
            }
            let tax_date = town
                .sources
                .iter()
                .find(|source| source.name == "Killington tax rates")
                .map(|source| source.retrieved_at.clone())
                .unwrap_or_else(|| generated_at.clone());
            rows.push(SourceRow::new(
                "Killington tax rates",
                format!(
                    "FY{} resident {:.4}; non-resident {:.4}",
                    town.rates.fy, town.rates.resident, town.rates.nonresident
                ),
                town.rates.source_url.clone(),
                tax_date,
            ));
        }

        // One row per document the caller named for the tax, last sale, and
        // current deed. Facts that share a page share a row.
        rows.extend(self.town_record_source_rows());

        // The registry names the town's property-card system. The chat cites a
        // CAMA value only with this page linked, so it is a source row even
        // when the card itself was not saved. A caller-supplied card URL wins:
        // it is the exact card, not the registry's search page.
        if let Some(url) = self.cama_url() {
            let span = self
                .parcel
                .as_ref()
                .map(|parcel| parcel.span.as_str())
                .unwrap_or_default();
            rows.push(SourceRow::new(
                "Property record card (CAMA)",
                if span.is_empty() {
                    "Property card page".to_string()
                } else {
                    format!("Property card for SPAN {span}")
                },
                url,
                generated_at.clone(),
            ));
        }

        // One row carries the listing facts. It is present only when the
        // listing page URL was named, so the MLS id and specs stay traceable.
        if let Some(row) = self.listing_source_row() {
            rows.push(row);
        }

        if let Some(card) = &self.assessor {
            let source = "VGSI assessor card (saved page)";
            let url = self.assessor_paste.clone().unwrap_or_default();
            let date = generated_at.clone();
            rows.push(SourceRow::new(
                source,
                format!("Assessor card SPAN {}", card.span),
                url.clone(),
                date.clone(),
            ));
            if let Some(area) = card.living_area_sqft {
                rows.push(SourceRow::new(
                    source,
                    format!(
                        "Living area {area} sqft; year built {}",
                        card.year_built
                            .map(|year| year.to_string())
                            .unwrap_or_else(|| "not reported".to_string())
                    ),
                    url.clone(),
                    date.clone(),
                ));
            }
            if let Some(total) = card.total_value {
                rows.push(SourceRow::new(
                    source,
                    format!("Assessed total {}", money(total)),
                    url.clone(),
                    date.clone(),
                ));
            }
        }

        if let Some(permits) = &self.permits {
            let source = "VTDEC WWDocs (saved page)";
            let url = self.permits_paste.clone().unwrap_or_default();
            let date = generated_at.clone();
            rows.push(SourceRow::new(
                source,
                format!(
                    "Wastewater permit search SPAN {}: {}",
                    permits.queried.span,
                    permits.status_label()
                ),
                url.clone(),
                date.clone(),
            ));
            for project in &permits.projects {
                rows.push(SourceRow::new(
                    source,
                    format!(
                        "Permit {} issued {}; {} documents; installation certificate {}",
                        project.project_id,
                        project.issued.as_deref().unwrap_or("not reported"),
                        project.files.len(),
                        if project.installation_certificate_present {
                            "present"
                        } else {
                            "absent"
                        }
                    ),
                    url.clone(),
                    date.clone(),
                ));
            }
        }

        // A deed index that was never queried is not a source. Only a real
        // query, even one that returned no rows, earns a row.
        if let Some(deed) = &self.deed
            && deed.status == crate::town::deed::DeedStatus::Queried
        {
            let coverage = if deed.coverage_from.is_empty() || deed.coverage_thru.is_empty() {
                String::new()
            } else {
                format!(
                    "; coverage {} to {}",
                    deed.coverage_from, deed.coverage_thru
                )
            };
            rows.push(SourceRow::new(
                "RECORDhub deed index (paste)",
                format!("Deed index rows {}{coverage}", deed.rows.len()),
                "",
                deed.retrieved_at.clone(),
            ));
        }

        let transfer_date = self
            .transfers_retrieved_at
            .clone()
            .unwrap_or_else(|| generated_at.clone());
        for transfer in &self.transfers {
            let is_ptt = transfer.source == "ptt";
            let source = if is_ptt {
                "Vermont PTT"
            } else {
                "VCGI transfers"
            };
            let url = if is_ptt {
                self.ptt_url.clone().unwrap_or_default()
            } else {
                TRANSFER_LAYER.to_string()
            };
            let date = if is_ptt {
                generated_at.clone()
            } else {
                transfer_date.clone()
            };
            let figure = format!(
                "Sale {} {}",
                transfer
                    .close_date
                    .as_deref()
                    .unwrap_or("date not reported"),
                transfer
                    .price
                    .map(|price| format!("at {}", money(price as i64)))
                    .unwrap_or_else(|| "at price not reported".to_string())
            );
            rows.push(SourceRow::new(source, figure, url, date));
        }

        if let Some(comps) = &self.comps {
            let date = self
                .comps_retrieved_at
                .clone()
                .unwrap_or_else(|| generated_at.clone());
            let url = self.csv_path.clone().unwrap_or_default();
            let source = "MLS CSV (licensed)";
            rows.push(SourceRow::new(
                source,
                format!("Comps kept {}", comps.counts.kept),
                url.clone(),
                date.clone(),
            ));
            if let Some(value) = comps.stats.median_price {
                rows.push(SourceRow::new(
                    source,
                    format!("Median close price {}", money(value as i64)),
                    url.clone(),
                    date.clone(),
                ));
            }
            if let Some(value) = comps.stats.mean_price {
                rows.push(SourceRow::new(
                    source,
                    format!("Mean close price {}", money(value as i64)),
                    url.clone(),
                    date.clone(),
                ));
            }
            if let Some(value) = comps.stats.median_price_per_sqft {
                rows.push(SourceRow::new(
                    source,
                    format!("Median price per square foot {}", money(value as i64)),
                    url.clone(),
                    date.clone(),
                ));
            }
            if let Some(value) = comps.stats.median_dom {
                rows.push(SourceRow::new(
                    source,
                    format!("Median days on market {}", trim_number(value)),
                    url.clone(),
                    date.clone(),
                ));
            }
            for comp in &comps.comps {
                rows.push(SourceRow::new(
                    source,
                    format!(
                        "Comp {} {} {}",
                        comp.comp.address,
                        comp.comp
                            .close_date
                            .as_deref()
                            .unwrap_or("date not reported"),
                        money(comp.comp.close_price as i64)
                    ),
                    url.clone(),
                    date.clone(),
                ));
            }
        }

        if let Some(rentals) = &self.rentals {
            let date = self
                .rentals_retrieved_at
                .clone()
                .unwrap_or_else(|| generated_at.clone());
            let url = self.rentals_csv_path.clone().unwrap_or_default();
            let source = "rental CSV";
            rows.push(SourceRow::new(
                source,
                format!("Rental comps kept {}", rentals.count),
                url.clone(),
                date.clone(),
            ));
            if let Some(value) = rentals.median_rent {
                rows.push(SourceRow::new(
                    source,
                    format!("Median rent {}", money_float(Some(value))),
                    url.clone(),
                    date.clone(),
                ));
            }
            if let Some(value) = rentals.rent_per_sqft {
                rows.push(SourceRow::new(
                    source,
                    format!("Median rent per square foot {}", money_float(Some(value))),
                    url.clone(),
                    date.clone(),
                ));
            }
            for comp in &rentals.comps {
                rows.push(SourceRow::new(
                    source,
                    format!(
                        "Rental {} {} {}",
                        comp.address,
                        comp.date.as_deref().unwrap_or("date not reported"),
                        money_float(Some(comp.rent))
                    ),
                    url.clone(),
                    date.clone(),
                ));
            }
        }

        if let Some(market) = &self.market {
            for point in &market.points {
                rows.push(SourceRow::new(
                    market_source(&point.source),
                    format!(
                        "{} {} {}",
                        point.metric,
                        point.geo,
                        trim_number(point.value)
                    ),
                    point.source_url.clone(),
                    point.retrieved_at.clone(),
                ));
            }
        }

        if let Some(build) = &self.build {
            let source = "build-cost worksheet";
            for (label, range) in [
                (
                    "Chosen tier",
                    build.chosen_tier.low..=build.chosen_tier.high,
                ),
                (
                    "Component sum",
                    build.component_sum.low..=build.component_sum.high,
                ),
                (
                    "Owner-managed",
                    build.owner_managed.low..=build.owner_managed.high,
                ),
                (
                    "Full contract",
                    build.full_contract.low..=build.full_contract.high,
                ),
            ] {
                rows.push(SourceRow::new(
                    source,
                    format!(
                        "{label} {} to {}",
                        money(*range.start()),
                        money(*range.end())
                    ),
                    "",
                    WORKSHEET_DATE,
                ));
            }
            rows.push(SourceRow::new(
                "BLS OEWS",
                format!(
                    "Mean hourly wage anchors, {} {}",
                    build.wages.area, build.wages.period
                ),
                build.wages.source_url.clone(),
                build.wages.retrieved_at.clone(),
            ));
        }

        if let Some(flood) = &self.flood {
            let source = "FEMA NFHL";
            if let Some(label) = flood.zone_label() {
                rows.push(SourceRow::new(
                    source,
                    format!("Flood {label}"),
                    flood.source_url.clone(),
                    flood.retrieved_at.clone(),
                ));
            }
            if let Some(subtype) = &flood.subtype {
                rows.push(SourceRow::new(
                    source,
                    format!("Flood subtype {subtype}"),
                    flood.source_url.clone(),
                    flood.retrieved_at.clone(),
                ));
            }
            if let Some(sfha) = flood.sfha {
                rows.push(SourceRow::new(
                    source,
                    format!("SFHA flag {}", if sfha { "yes" } else { "no" }),
                    flood.source_url.clone(),
                    flood.retrieved_at.clone(),
                ));
            }
            if let Some(bfe) = flood.base_flood_elevation {
                rows.push(SourceRow::new(
                    source,
                    format!("Base flood elevation {}", trim_number(bfe)),
                    flood.source_url.clone(),
                    flood.retrieved_at.clone(),
                ));
            }
        }

        rows
    }

    /// The latest recorded deed with both a book and a page.
    pub fn latest_deed_book_page(&self) -> Option<String> {
        self.transfers
            .iter()
            .filter(|transfer| transfer.deed_book.is_some() && transfer.deed_page.is_some())
            .max_by(|left, right| left.close_date.cmp(&right.close_date))
            .map(|transfer| {
                format!(
                    "{}/{}",
                    transfer.deed_book.as_deref().unwrap_or_default(),
                    transfer.deed_page.as_deref().unwrap_or_default()
                )
            })
    }

    /// The links that apply to this parcel. VGSI and RECORDhub are present only
    /// for a town with that tenant; the permit portal comes from the town config.
    pub fn parcel_links(&self) -> ParcelLinks {
        let town = self
            .parcel
            .as_ref()
            .map(|parcel| parcel.town.as_str())
            .or_else(|| self.town.as_ref().map(|town| town.town.as_str()))
            .or(self.town_name.as_deref())
            .unwrap_or_default();
        let span = self
            .parcel
            .as_ref()
            .map(|parcel| parcel.span.as_str())
            .unwrap_or_default();
        let book_page = self.latest_deed_book_page().or_else(|| {
            self.assessor
                .as_ref()
                .and_then(|card| card.book.clone().zip(card.page.clone()))
                .map(|(book, page)| format!("{book}/{page}"))
        });
        ParcelLinks::for_town(town, span, book_page.as_deref())
    }

    /// The town record registry entry for this parcel's town, when one exists.
    pub fn town_sources(&self) -> Option<TownSources> {
        let town = self
            .parcel
            .as_ref()
            .map(|parcel| parcel.town.as_str())
            .or_else(|| self.town.as_ref().map(|town| town.town.as_str()))
            .or(self.town_name.as_deref())?;
        crate::town::town_sources(town)
    }

    /// The property-card page the CAMA row cites: the caller's exact card URL
    /// when one was passed, otherwise the registry's property-card page. An
    /// empty flag falls through to the registry.
    pub fn cama_url(&self) -> Option<String> {
        if let Some(url) = self
            .cama
            .url
            .as_deref()
            .map(str::trim)
            .filter(|url| !url.is_empty())
        {
            return Some(url.to_string());
        }
        self.town_sources()
            .map(|sources| sources.property_cards_url.trim().to_string())
            .filter(|url| !url.is_empty())
    }

    /// The grand list year the pack states: the town's published year comes
    /// first, then the live grand list, then the VCGI parcel year.
    pub fn grand_list_year(&self) -> Option<i32> {
        if let Some(year) = self
            .town_sources()
            .and_then(|sources| sources.grand_list_year)
        {
            return Some(year);
        }
        if let Some(year) = self.town.as_ref().map(|town| town.current.year) {
            return Some(year);
        }
        self.parcel.as_ref().and_then(|parcel| parcel.gl_year)
    }

    /// Write the effective grand list year into the parcel. The registry's
    /// published year (Montpelier: 2026) wins over VCGI's `GLYEAR`; the raw
    /// value stays in `parcel.vcgi_gl_year` so the VCGI row is traceable.
    pub fn apply_effective_grand_list_year(&mut self) {
        let Some(effective) = self.grand_list_year() else {
            return;
        };
        let Some(parcel) = self.parcel.as_mut() else {
            return;
        };
        let raw = parcel.gl_year;
        if raw == Some(effective) {
            return;
        }
        parcel.vcgi_gl_year = raw;
        parcel.gl_year = Some(effective);
    }

    /// Render `records/manifest.csv`. A data set with no staging writes the
    /// header only.
    pub fn records_manifest_csv(&self) -> Result<String> {
        match &self.records {
            Some(records) => records.manifest_csv_string(),
            None => RecordsReport::default().manifest_csv_string(),
        }
    }

    /// The pack's source list: one row per URL, in first-seen order, with the
    /// figures folded into that row. The report's Sources table, `sources.csv`,
    /// and `data.json` all use this list, so a URL never appears twice. A row
    /// with no URL is a local worksheet; those fold by source, since the table
    /// prints the same `local worksheet` label for each.
    pub fn unique_sources(&self) -> Vec<SourceRow> {
        let mut rows: Vec<SourceRow> = Vec::new();
        for row in self.source_rows() {
            let key = source_location(&row);
            match rows
                .iter_mut()
                .find(|existing| source_location(existing) == key)
            {
                Some(existing) => fold_figure(existing, &row.figure),
                None => rows.push(row),
            }
        }
        rows
    }

    /// Render `sources.csv`. One row per URL, exactly the Sources table.
    pub fn sources_csv_string(&self) -> Result<String> {
        let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
        writer
            .write_record(["source", "figure", "url", "retrieved_at"])
            .map_err(csv_error)?;
        for row in self.unique_sources() {
            writer
                .write_record([&row.source, &row.figure, &row.url, &row.retrieved_at])
                .map_err(csv_error)?;
        }
        let bytes = writer
            .into_inner()
            .map_err(|error| Error::Io(error.into_error()))?;
        String::from_utf8(bytes).map_err(|error| Error::BadInput(error.to_string()))
    }

    /// The `sources.csv` rows for the town-record facts the caller supplied.
    ///
    /// The assessed value, owner, and year share one grand-list row. The
    /// annual tax, the last sale, and the current deed each name the page they
    /// came from, and facts that share a page share a row. A fact with no page
    /// of its own falls back to `town_record_url` only when that page is not
    /// the grand list. No URL appears twice.
    pub fn town_record_source_rows(&self) -> Vec<SourceRow> {
        let facts = self.records_facts.as_ref();
        let town_label = self.town_record_label.trim();
        let mut pieces = Vec::new();

        // The assessed value, owner, and grand-list year the caller read from
        // `--town-record-url`. That page is the grand list, so the row exists
        // even when the tax, sale, and deed came from their own documents.
        if let Some(piece) = grand_list_piece(self) {
            pieces.push(piece);
        }

        if let Some(tax) = self
            .requested_tax
            .or_else(|| facts.and_then(|facts| facts.tax))
            && let Some(piece) = source_piece(
                format!("Tax {}", money_float(Some(tax))),
                fact_page(self, self.tax_source_url.as_deref()),
                fact_label(self.tax_source_label.as_deref(), town_label),
            )
        {
            pieces.push(piece);
        }

        let sale_date = if manual_sale_active(self) {
            self.requested_last_sale_date
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        } else {
            None
        }
        .or_else(|| {
            facts.and_then(|facts| {
                facts
                    .last_sale_date
                    .as_deref()
                    .filter(|_| facts.last_sale_price.is_none_or(|price| price > 0))
            })
        });
        let sale_price = positive_sale_price(self.requested_last_sale_price)
            .or_else(|| facts.and_then(|facts| positive_sale_price(facts.last_sale_price)));
        let sale_figure = match (sale_date, sale_price) {
            (Some(date), Some(price)) => Some(format!("last sale {date} ${}", money(price))),
            (Some(date), None) => Some(format!("last sale {date}")),
            (None, Some(price)) => Some(format!("last sale ${}", money(price))),
            (None, None) => None,
        };
        if let Some(figure) = sale_figure
            && let Some(piece) = source_piece(
                figure,
                fact_page(self, self.sale_source_url.as_deref()),
                fact_label(self.sale_source_label.as_deref(), town_label),
            )
        {
            pieces.push(piece);
        }

        let date = self
            .requested_deed_date
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let book = self
            .requested_deed_book
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let page = self
            .requested_deed_page
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let deed = match (date, book, page) {
            (Some(date), Some(book), Some(page)) => Some(format!("{date} {book}/{page}")),
            (Some(date), Some(book), None) => Some(format!("{date} {book}")),
            (Some(date), None, Some(page)) => Some(format!("{date} page {page}")),
            (Some(date), None, None) => Some(date.to_string()),
            (None, Some(book), Some(page)) => Some(format!("{book}/{page}")),
            (None, Some(book), None) => Some(book.to_string()),
            (None, None, Some(page)) => Some(format!("page {page}")),
            (None, None, None) => None,
        };
        if let Some(deed) = deed
            && let Some(piece) = source_piece(
                format!("current deed {deed}"),
                fact_page(self, self.deed_source_url.as_deref()),
                fact_label(self.deed_source_label.as_deref(), town_label),
            )
        {
            pieces.push(piece);
        }

        let mut rows: Vec<SourceRow> = Vec::new();
        for piece in pieces {
            match rows.iter_mut().find(|row| row.url == piece.url) {
                Some(row) => {
                    if !row.figure.is_empty() && !piece.figure.is_empty() {
                        row.figure.push_str("; ");
                    }
                    row.figure.push_str(&piece.figure);
                }
                None => rows.push(SourceRow::new(
                    piece.label,
                    piece.figure,
                    piece.url,
                    self.generated_at.clone(),
                )),
            }
        }
        rows
    }

    /// The `sources.csv` row for a listing page the caller supplied.
    ///
    /// One row covers the MLS id, list price, and building facts the deal
    /// sheet takes from that page. It exists only when a URL was given; an
    /// empty flag adds no row.
    pub fn listing_source_row(&self) -> Option<SourceRow> {
        let url = listing_page(self)?;
        Some(SourceRow::new(
            "listing",
            listing_figure(self),
            url,
            self.generated_at.clone(),
        ))
    }

    /// Render `data.json`, including the deduped source rows. The parcel
    /// carries the effective grand list year the rest of the pack states.
    pub fn to_json_pretty(&self) -> std::result::Result<String, serde_json::Error> {
        #[derive(Serialize)]
        struct JsonReport<'a> {
            #[serde(flatten)]
            data: &'a ReportData,
            sources: Vec<SourceRow>,
        }

        let mut data = self.clone();
        data.apply_effective_grand_list_year();
        let sources = data.unique_sources();
        serde_json::to_string_pretty(&JsonReport {
            data: &data,
            sources,
        })
    }

    /// Write all four files into `dir`, plus the records manifest.
    pub fn write(&self, dir: &Path) -> Result<ReportPaths> {
        std::fs::create_dir_all(dir)?;
        std::fs::create_dir_all(dir.join("records"))?;
        let markdown = dir.join("report.md");
        let html = dir.join("report.html");
        let json = dir.join("data.json");
        let sources = dir.join("sources.csv");

        std::fs::write(&markdown, markdown::render(self))?;
        std::fs::write(&html, html::render(self))?;
        std::fs::write(
            &json,
            self.to_json_pretty()
                .map_err(|error| Error::BadInput(error.to_string()))?,
        )?;
        std::fs::write(&sources, self.sources_csv_string()?)?;
        std::fs::write(dir.join(MANIFEST_FILE), self.records_manifest_csv()?)?;

        Ok(ReportPaths {
            markdown,
            html,
            json,
            sources,
        })
    }
}

/// The deed book/page a Sale history row shows.
fn transfer_deed(transfer: &Transfer) -> String {
    match (&transfer.deed_book, &transfer.deed_page) {
        (Some(book), Some(page)) => format!("{book}/{page}"),
        (Some(book), None) => book.clone(),
        (None, Some(page)) => page.clone(),
        (None, None) => "not reported".to_string(),
    }
}

/// The caller's manual last sale as one Sale history row. A $0 transfer is a
/// deed, not a sale, so it never supplies a row here. The row names the sale
/// source and the run date it was read.
fn manual_sale_history_row(data: &ReportData) -> Option<(Option<String>, Vec<String>)> {
    let date = manual_sale_date(data);
    let price = positive_sale_price(data.requested_last_sale_price);
    if date.is_none() && price.is_none() {
        return None;
    }
    let book = data
        .requested_book
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let page = data
        .requested_page
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let deed = match (book, page) {
        (Some(book), Some(page)) => format!("{book}/{page}"),
        (Some(book), None) => book.to_string(),
        (None, Some(page)) => page.to_string(),
        (None, None) => "not reported".to_string(),
    };
    let source = deal_source(
        data,
        data.sale_source_label.as_deref(),
        data.sale_source_url.as_deref(),
        "requested",
    );
    Some((
        date.map(str::to_string),
        vec![
            date.unwrap_or("not reported").to_string(),
            price
                .map(|price| format!("${}", money(price)))
                .unwrap_or_else(|| "not reported".to_string()),
            deed,
            "not reported".to_string(),
            source.to_string(),
            data.generated_at.clone(),
        ],
    ))
}

/// The Sale history table rows: one per transfer, plus the manual last sale
/// the caller read from a town record when it is not already a transfer row.
/// The manual row carries its own source and retrieved date and sits in date
/// order among the transfer rows.
pub(crate) fn sale_history_rows(data: &ReportData) -> Vec<Vec<String>> {
    let transfer_date = data
        .transfers_retrieved_at
        .as_deref()
        .unwrap_or(&data.generated_at);
    let mut rows: Vec<(Option<String>, Vec<String>)> = data
        .transfers
        .iter()
        .map(|transfer| {
            let is_ptt = transfer.source == "ptt";
            (
                transfer.close_date.clone(),
                vec![
                    transfer
                        .close_date
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                    transfer
                        .price
                        .map(|price| format!("${}", money(price as i64)))
                        .unwrap_or_else(|| "not reported".to_string()),
                    transfer_deed(transfer),
                    transfer
                        .exemption
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                    if is_ptt {
                        "Vermont PTT".to_string()
                    } else {
                        "VCGI transfers".to_string()
                    },
                    if is_ptt {
                        data.generated_at.clone()
                    } else {
                        transfer_date.to_string()
                    },
                ],
            )
        })
        .collect();
    if let Some((date, cells)) = manual_sale_history_row(data) {
        let duplicate = rows
            .iter()
            .any(|(_, existing)| existing[0] == cells[0] && existing[1] == cells[1]);
        if !duplicate {
            let position = rows
                .iter()
                .position(|(transfer_date, _)| match (&date, transfer_date) {
                    (Some(manual), Some(transfer)) => transfer < manual,
                    (Some(_), None) => true,
                    (None, _) => false,
                })
                .unwrap_or(rows.len());
            rows.insert(position, (date, cells));
        }
    }
    rows.into_iter().map(|(_, cells)| cells).collect()
}

/// The ZIP is the last five-digit run in the address.
pub fn zip_from_address(address: &str) -> Option<String> {
    let mut zip = None;
    for token in address.split(|c: char| !c.is_ascii_digit()) {
        if token.len() == 5 {
            zip = Some(token.to_string());
        }
    }
    zip
}

/// A filesystem-safe slug from the full address.
pub fn slug_from_address(address: &str) -> String {
    let mut slug = String::new();
    for ch in address.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "report".to_string()
    } else {
        slug.to_string()
    }
}

pub(crate) fn market_source(source: &str) -> &str {
    match source {
        "fred" => "FRED",
        "zillow" => "Zillow",
        other => other,
    }
}

/// The county name inside a FRED county geo, e.g. `Rutland County` from
/// `Rutland County, VT`.
fn market_county_name(geo: &str) -> &str {
    geo.split(',').next().unwrap_or(geo).trim()
}

/// The plain-language label for a market metric. Unknown metrics keep their
/// raw name.
pub(crate) fn market_metric_label(metric: &str, geo: &str) -> String {
    match metric {
        "MORTGAGE30US" => "30-year fixed mortgage rate".to_string(),
        "VTSTHPI" => "Vermont house price index".to_string(),
        "ZHVI" => "Zillow home value index (ZHVI)".to_string(),
        "for_sale_inventory" => "For-sale listings".to_string(),
        "median_sale_price" => "Median sale price".to_string(),
        "ZORI" => "Zillow observed rent index (ZORI)".to_string(),
        other if other.starts_with("ATNHPIUS") => {
            format!("{} house price index", market_county_name(geo))
        }
        other => other.to_string(),
    }
}

/// The area a market point describes: a country code, a state name, a ZIP, or
/// a county name.
pub(crate) fn market_area(metric: &str, geo: &str) -> String {
    if metric.starts_with("ATNHPIUS") {
        return market_county_name(geo).to_string();
    }
    match geo {
        "US" => "US".to_string(),
        "VT" => "Vermont".to_string(),
        value if value.len() == 5 && value.bytes().all(|byte| byte.is_ascii_digit()) => {
            format!("ZIP {value}")
        }
        value => value.to_string(),
    }
}

enum MarketUnit {
    Percent,
    Index,
    Currency,
    Count,
    Raw,
}

fn market_unit(metric: &str) -> MarketUnit {
    match metric {
        "MORTGAGE30US" => MarketUnit::Percent,
        "VTSTHPI" => MarketUnit::Index,
        "ZHVI" | "median_sale_price" | "ZORI" => MarketUnit::Currency,
        "for_sale_inventory" => MarketUnit::Count,
        other if other.starts_with("ATNHPIUS") => MarketUnit::Index,
        _ => MarketUnit::Raw,
    }
}

/// A market value in the unit its metric reports.
pub(crate) fn market_value(metric: &str, value: f64) -> String {
    match market_unit(metric) {
        MarketUnit::Currency => {
            let cents = (value * 100.0).round() as i64;
            let whole = cents / 100;
            let fraction = (cents % 100).abs();
            if cents < 0 {
                format!("-${}.{fraction:02}", money(whole.abs()))
            } else {
                format!("${}.{fraction:02}", money(whole))
            }
        }
        MarketUnit::Percent => format!("{value:.2}%"),
        MarketUnit::Index => format!("{value:.2}"),
        MarketUnit::Count => format!("{value:.0}"),
        MarketUnit::Raw => trim_number(value),
    }
}

/// The year-over-year direction and size in plain words.
pub(crate) fn market_yoy(yoy: Option<f64>) -> String {
    match yoy {
        None => "not reported".to_string(),
        Some(value) if value.abs() < 0.005 => "flat".to_string(),
        Some(value) if value > 0.0 => format!("up {value:.2}%"),
        Some(value) => format!("down {:.2}%", value.abs()),
    }
}

/// A source date as `Nov 25, 2026`; an unreadable date stays as written.
pub(crate) fn market_date(date: &str) -> String {
    match NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(parsed) => format!(
            "{} {}, {}",
            parsed.format("%b"),
            parsed.day(),
            parsed.year()
        ),
        Err(_) => date.to_string(),
    }
}

/// The sentence a Sale history section prints when there is no transfer row.
///
/// An index that was never queried is not an empty search, so the two states
/// get different words. The second sentence names the layer that did return
/// nothing and the source that is still outstanding.
pub(crate) fn empty_sales_note(data: &ReportData) -> &'static str {
    let queried_empty = data.deed.as_ref().is_some_and(|deed| {
        deed.status == crate::town::deed::DeedStatus::Queried && deed.rows.is_empty()
    });
    if queried_empty {
        "No recorded transfers were found in the queried sources."
    } else {
        "VCGI's transfer layer returned no rows for this SPAN. The town deed index was not queried."
    }
}

/// The line a Sale history section prints for a last sale the caller read from
/// the town record. It sits above the VCGI sentence, so an empty transfer layer
/// no longer contradicts the deal sheet.
///
/// The book/page is a deed fact, not a sales-report fact. When the caller named
/// a different document for the deed, the deed gets its own sentence so the
/// prose never attributes it to the sales report.
pub(crate) fn town_record_sale_line(data: &ReportData) -> Option<String> {
    if !manual_sale_active(data) {
        return None;
    }
    let date = data
        .requested_last_sale_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let mut parts = vec![date.to_string()];
    if let Some(price) = positive_sale_price(data.requested_last_sale_price) {
        parts.push(format!("${}", money(price)));
    }
    let book = data
        .requested_book
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let page = data
        .requested_page
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let deed = match (book, page) {
        (Some(book), Some(page)) => Some(format!("deed {book}/{page}")),
        (Some(book), None) => Some(format!("deed {book}")),
        (None, Some(page)) => Some(format!("deed page {page}")),
        (None, None) => None,
    };
    let sale_label = town_record_prose_label(data, data.sale_source_label.as_deref());
    let Some(deed) = deed else {
        return Some(format!("{sale_label}: {}.", parts.join(", ")));
    };
    let deed_label = town_record_prose_label(data, data.deed_source_label.as_deref());
    if deed_label.eq_ignore_ascii_case(&sale_label) {
        parts.push(deed);
        return Some(format!("{sale_label}: {}.", parts.join(", ")));
    }
    Some(format!(
        "{sale_label}: {}. {deed_label}: {deed}.",
        parts.join(", ")
    ))
}

/// The source name the Sale history prose uses for one town-record fact: its
/// own label when the caller named one, otherwise the town-record label.
fn town_record_prose_label(data: &ReportData, explicit: Option<&str>) -> String {
    let label = fact_label(explicit, data.town_record_label.trim());
    let label = if label.is_empty() {
        "Town record"
    } else {
        label
    };
    capitalize_first(label)
}

/// `town record` becomes `Town record`; the rest of the name keeps its case.
fn capitalize_first(value: &str) -> String {
    let mut characters = value.chars();
    match characters.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), characters.as_str()),
        None => String::new(),
    }
}

/// The human source names behind the points and gaps, joined for prose.
pub(crate) fn market_sources(points: &[MarketPoint], gaps: &[MarketGap]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for source in points
        .iter()
        .map(|point| point.source.as_str())
        .chain(gaps.iter().map(|gap| gap.source.as_str()))
    {
        let label = market_source(source);
        if !names.contains(&label) {
            names.push(label);
        }
    }
    match names.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first, second] => format!("{first} and {second}"),
        many => {
            let (last, rest) = many.split_last().expect("many names");
            format!("{}, and {last}", rest.join(", "))
        }
    }
}

fn csv_error(error: csv::Error) -> Error {
    Error::BadInput(error.to_string())
}

pub(crate) fn money(value: i64) -> String {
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

/// A dollar figure with thousands separators, and cents only when the value has
/// a fractional part. A missing value is a gap word, never `$0`.
pub(crate) fn money_float(value: Option<f64>) -> String {
    match value {
        Some(value) => {
            let cents = (value * 100.0).round() as i64;
            let whole = cents / 100;
            let fraction = (cents % 100).abs();
            if fraction == 0 {
                format!("${}", money(whole))
            } else {
                format!("${}.{fraction:02}", money(whole))
            }
        }
        None => "not reported".to_string(),
    }
}

/// Two decimals when the value has a fraction, no thousands separators so the
/// raw figure stays readable and copyable.
pub(crate) fn trim_number(value: f64) -> String {
    if (value - value.round()).abs() < 0.005 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.2}")
    }
}

/// A deal-sheet fact that is not in the pack. Never `0` or `not reported`.
pub(crate) const NOT_IN_PACK: &str = "not in the pack";

/// The default name for a town record the caller supplied.
pub fn default_town_record_label() -> String {
    "town record".to_string()
}

/// The town-record page the caller named, or `None` when the flag was empty.
fn town_record_page(data: &ReportData) -> Option<&str> {
    data.town_record_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
}

/// The listing page the caller named, or `None` when the flag was empty.
fn listing_page(data: &ReportData) -> Option<&str> {
    data.requested_listing_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
}

/// The MLS id the caller named, or `None` when the flag was empty.
fn listing_mls_id(data: &ReportData) -> Option<&str> {
    data.requested_mls_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

/// The listing figures as one string: the MLS id, the list price, and the
/// building specs the caller copied from the page. Missing parts are left out.
fn listing_figure(data: &ReportData) -> String {
    let mut sections = Vec::new();
    if let Some(mls) = listing_mls_id(data) {
        sections.push(format!("MLS {mls}"));
    }
    if let Some(price) = data.requested_list_price {
        sections.push(format!("list price ${}", money(price)));
    }
    let mut building = Vec::new();
    if let Some(beds) = data.requested_beds {
        building.push(format!("{} bd", trim_number(beds)));
    }
    if let Some(baths) = data.requested_baths {
        building.push(format!("{} ba", trim_number(baths)));
    }
    if let Some(sqft) = data.requested_sqft {
        building.push(format!("{sqft} sqft"));
    }
    if let Some(year) = data.requested_year {
        building.push(format!("built {year}"));
    }
    if !building.is_empty() {
        sections.push(building.join(", "));
    }
    sections.join("; ")
}

/// A fact's page and the name of the document that carries it, before facts
/// that share a page are folded into one `sources.csv` row.
struct SourcePiece {
    url: String,
    label: String,
    figure: String,
}

/// A source piece, or nothing when the fact has no page to cite.
fn source_piece(figure: String, url: Option<&str>, label: &str) -> Option<SourcePiece> {
    let url = url.map(str::trim).filter(|url| !url.is_empty())?;
    let label = label.trim();
    Some(SourcePiece {
        url: url.to_string(),
        label: if label.is_empty() {
            "town record".to_string()
        } else {
            label.to_string()
        },
        figure,
    })
}

/// The page for one town-record fact. Its own page wins, otherwise the shared
/// town-record page. A page the caller used for the assessed value is the
/// grand list: it carries the value, owner, and year, never the tax, sale, or
/// deed, so it is not a fallback for those facts.
fn fact_page<'a>(data: &'a ReportData, explicit: Option<&'a str>) -> Option<&'a str> {
    if let Some(url) = explicit.map(str::trim).filter(|url| !url.is_empty()) {
        return Some(url);
    }
    if town_record_is_grand_list(data) {
        return None;
    }
    town_record_page(data)
}

/// True when the caller supplied the assessed value from the town-record
/// page. That page is the grand list, not a combined tax/sale/deed record.
fn town_record_is_grand_list(data: &ReportData) -> bool {
    data.requested_assessed.is_some()
}

/// The row for the assessed value, owner, and year the caller read from the
/// grand list. One page carries all three facts; without a page there is no
/// row to cite.
fn grand_list_piece(data: &ReportData) -> Option<SourcePiece> {
    let owner = data
        .requested_owner
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if data.requested_assessed.is_none() && owner.is_none() {
        return None;
    }
    let mut parts = Vec::new();
    if let Some(assessed) = data.requested_assessed {
        parts.push(format!("Assessed ${}", money(assessed)));
    }
    if let Some(owner) = owner {
        parts.push(format!("owner {owner}"));
    }
    // The registry's own grand-list row already carries the year when the
    // caller cites that same page. A page of the caller's own keeps its year
    // here, so the row still states what it is.
    let registry_page = data
        .town_sources()
        .map(|sources| sources.grand_list_url.trim().to_string())
        .filter(|url| !url.is_empty());
    let own_page = registry_page.as_deref() != town_record_page(data);
    if own_page && let Some(year) = data.grand_list_year() {
        parts.push(format!("grand list year {year}"));
    }
    source_piece(
        parts.join("; "),
        town_record_page(data),
        data.town_record_label.trim(),
    )
}

/// The source label for a requested assessed value: the grand-list page the
/// caller named, or `requested` when no page was passed.
fn grand_list_source_label(data: &ReportData) -> &str {
    if town_record_page(data).is_some() {
        return fact_label(None, data.town_record_label.trim());
    }
    "requested"
}

/// The name for one town-record fact: its own name when the caller named one,
/// otherwise the town record name.
fn fact_label<'a>(explicit: Option<&'a str>, town_label: &'a str) -> &'a str {
    if let Some(label) = explicit.map(str::trim).filter(|label| !label.is_empty()) {
        return label;
    }
    town_label.trim()
}

/// The source label for a deal-sheet fact. A fact with a page uses its own
/// label when the caller named one, otherwise the town-record label; a fact
/// with no page is `fallback`. A grand-list page is not a page for the tax,
/// sale, or deed.
fn deal_source<'a>(
    data: &'a ReportData,
    label: Option<&'a str>,
    url: Option<&'a str>,
    fallback: &'a str,
) -> &'a str {
    if let Some(label) = label.map(str::trim).filter(|label| !label.is_empty()) {
        return label;
    }
    if fact_page(data, url).is_some() {
        fact_label(None, data.town_record_label.trim())
    } else {
        fallback
    }
}

/// The deal-sheet rows as `[item, value, source]`. A row whose value is not
/// fully known is omitted, never shown as a sentinel.
pub(crate) fn deal_sheet_rows(data: &ReportData) -> Vec<Vec<String>> {
    let assessed = deal_assessed(data);
    let rows = vec![
        deal_fact_row("Address, SPAN, town", deal_address(data)),
        deal_fact_row("Owner, acreage", deal_owner(data)),
        deal_fact_row(
            "Building: beds, baths, living area, year built",
            deal_building(data),
        ),
        deal_fact_row("Listing: MLS id, list price", deal_listing(data)),
        deal_fact_row(deal_assessed_label(&assessed.0), assessed),
        deal_fact_row(deal_tax_label(data), deal_tax(data)),
        deal_fact_row(
            "Last sale: date, price, deed book/page",
            deal_last_sale(data),
        ),
        deal_fact_row("Current deed: date, book/page", deal_current_deed(data)),
        deal_row("Flood: zone, SFHA yes/no", deal_flood(data), "FEMA"),
        deal_row(
            "Permits: none on file / permit numbers; plan count",
            deal_permits(data),
            "WWDocs",
        ),
        deal_row("Comps: count, median, range", deal_comps(data), "MLS CSV"),
        deal_row(
            "Rentals: count, median rent, rent/sqft",
            deal_rentals(data),
            "rental CSV",
        ),
        deal_row(
            "Records: present count, missing count",
            deal_records(data),
            "records",
        ),
    ];
    rows.into_iter()
        .filter(|row| !row[1].contains(NOT_IN_PACK))
        .collect()
}

fn deal_row(item: &str, value: impl Into<String>, source: &str) -> Vec<String> {
    vec![item.to_string(), value.into(), source.to_string()]
}

fn deal_fact_row(item: &str, (value, source): (String, String)) -> Vec<String> {
    deal_row(item, value, &source)
}

/// Join source labels in order, without repeats.
fn deal_sources(sources: &[&str]) -> String {
    let mut joined: Vec<&str> = Vec::new();
    for source in sources {
        if !joined.contains(source) {
            joined.push(source);
        }
    }
    joined.join("; ")
}

fn deal_address(data: &ReportData) -> (String, String) {
    if let Some(parcel) = &data.parcel {
        return (
            format!("{}; SPAN {}; {}", parcel.address, parcel.span, parcel.town),
            "VCGI".to_string(),
        );
    }

    let records = data.records_facts.as_ref();
    let mut parts = Vec::new();
    let mut sources = Vec::new();
    if let Some(address) = records.and_then(|facts| facts.address.as_deref()) {
        parts.push(address.to_string());
        sources.push(records.map(RecordFacts::parcel_source).unwrap_or_default());
    }
    let span = data
        .requested_span
        .as_deref()
        .or_else(|| records.and_then(|facts| facts.span.as_deref()));
    if let Some(span) = span {
        parts.push(format!("SPAN {span}"));
        if data.requested_span.is_some() {
            sources.push("requested");
        } else if let Some(records) = records {
            sources.push(records.parcel_source());
        }
    }
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (parts.join("; "), deal_sources(&sources))
    }
}

fn deal_owner(data: &ReportData) -> (String, String) {
    if let Some(town) = &data.town {
        let owner = town.current.owner.as_str();
        let acres = town
            .current
            .acres
            .map(trim_number)
            .unwrap_or_else(|| NOT_IN_PACK.to_string());
        return (
            format!("{owner}; {acres} ac"),
            "town grand list".to_string(),
        );
    }
    if let Some(parcel) = &data.parcel {
        let owner = parcel
            .owner
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(NOT_IN_PACK);
        let acres = parcel
            .acres
            .map(trim_number)
            .unwrap_or_else(|| NOT_IN_PACK.to_string());
        return (format!("{owner}; {acres} ac"), "VCGI".to_string());
    }

    let records = data.records_facts.as_ref();
    let owner = data
        .requested_owner
        .as_deref()
        .or_else(|| records.and_then(|facts| facts.owner.as_deref()));
    let acres = data
        .requested_acres
        .or_else(|| records.and_then(|facts| facts.acres));
    let mut parts = Vec::new();
    let mut sources = Vec::new();
    if let Some(owner) = owner.filter(|value| !value.trim().is_empty()) {
        parts.push(owner.to_string());
        if data.requested_owner.is_some() {
            sources.push("requested");
        } else if let Some(records) = records {
            sources.push(records.parcel_source());
        }
    }
    if let Some(acres) = acres {
        parts.push(format!("{} ac", trim_number(acres)));
        if data.requested_acres.is_some() {
            sources.push("requested");
        } else if let Some(records) = records {
            sources.push(records.parcel_source());
        }
    }
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (parts.join("; "), deal_sources(&sources))
    }
}

fn deal_building(data: &ReportData) -> (String, String) {
    if let Some(card) = &data.assessor {
        return (live_deal_building(card), "VGSI".to_string());
    }
    if let Some(facts) = &data.records_facts {
        let parts = building_parts(
            facts.beds,
            facts.baths,
            facts.living_area_sqft.map(|area| area as f64),
            facts.year_built,
        );
        if !parts.is_empty() {
            return (parts.join("; "), facts.building_source().to_string());
        }
    }
    // The listing flags fill the row when no saved card carries the building.
    let parts = building_parts(
        data.requested_beds,
        data.requested_baths,
        data.requested_sqft.map(f64::from),
        data.requested_year,
    );
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (parts.join("; "), "listing".to_string())
    }
}

/// The listing id and price row. It carries whichever of the two the caller
/// passed; with neither, the row is omitted like any other unknown value.
fn deal_listing(data: &ReportData) -> (String, String) {
    let mut parts = Vec::new();
    if let Some(mls) = listing_mls_id(data) {
        parts.push(format!("MLS {mls}"));
    }
    if let Some(price) = data.requested_list_price {
        parts.push(format!("list price ${}", money(price)));
    }
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (parts.join("; "), "listing".to_string())
    }
}

fn building_parts(
    beds: Option<f64>,
    baths: Option<f64>,
    living_area_sqft: Option<f64>,
    year_built: Option<i64>,
) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(beds) = beds {
        parts.push(format!("{} beds", trim_number(beds)));
    }
    if let Some(baths) = baths {
        parts.push(format!("{} baths", trim_number(baths)));
    }
    if let Some(area) = living_area_sqft {
        parts.push(format!("{} sqft", trim_number(area)));
    }
    if let Some(year) = year_built {
        parts.push(format!("built {year}"));
    }
    parts
}

fn live_deal_building(card: &AssessorCard) -> String {
    let beds = card
        .bedrooms
        .map(|value| format!("{value} beds"))
        .unwrap_or_else(|| NOT_IN_PACK.to_string());
    let baths = match (card.baths_full, card.baths_half) {
        (Some(full), Some(half)) => format!("{full} full / {half} half baths"),
        (Some(full), None) => format!("{full} baths"),
        (None, Some(half)) => format!("{half} half baths"),
        (None, None) => NOT_IN_PACK.to_string(),
    };
    let area = card
        .living_area_sqft
        .map(|value| format!("{value} sqft"))
        .unwrap_or_else(|| NOT_IN_PACK.to_string());
    let year = card
        .year_built
        .map(|value| format!("built {value}"))
        .unwrap_or_else(|| NOT_IN_PACK.to_string());
    format!("{beds}; {baths}; {area}; {year}")
}

fn deal_assessed(data: &ReportData) -> (String, String) {
    if let Some(town) = &data.town {
        let current = town
            .current
            .assessed
            .map(|value| format!("current ${}", money(value)))
            .unwrap_or_else(|| format!("current {NOT_IN_PACK}"));
        let prior = town
            .prior
            .as_ref()
            .and_then(|row| row.assessed)
            .map(|value| format!("prior ${}", money(value)))
            .unwrap_or_else(|| format!("prior {NOT_IN_PACK}"));
        let delta = town
            .assessed_delta_pct
            .map(|value| format!("delta {value:+.1}%"))
            .unwrap_or_else(|| format!("delta {NOT_IN_PACK}"));
        return (
            format!("{current}; {prior}; {delta}"),
            "town grand list".to_string(),
        );
    }

    let records = data.records_facts.as_ref();
    let current = data
        .requested_assessed
        .or_else(|| records.and_then(|facts| facts.assessed));
    let building = data
        .requested_building_value
        .or_else(|| records.and_then(|facts| facts.building_value));
    let land = data
        .requested_land_value
        .or_else(|| records.and_then(|facts| facts.land_value));

    let mut parts = Vec::new();
    let mut sources = Vec::new();
    if let Some(value) = current {
        parts.push(format!("current ${}", money(value)));
        if data.requested_assessed.is_some() {
            sources.push(grand_list_source_label(data));
        } else if let Some(records) = records {
            sources.push(records.parcel_source());
        }
    } else if let Some(value) = data
        .parcel
        .as_ref()
        .and_then(|parcel| parcel.total_value)
        .filter(|value| *value > 0)
    {
        // VCGI carries the current value when no record supplied one.
        parts.push(format!("current ${}", money(value)));
        sources.push("VCGI");
    }
    // VCGI carries the prior year. The row names the reappraisal delta, so
    // print it whenever the grand list and VCGI disagree.
    if let Some(current) = current
        && let Some(prior) = data.parcel.as_ref().and_then(|parcel| parcel.total_value)
        && prior > 0
        && current != prior
    {
        parts.push(format!("prior ${}", money(prior)));
        let delta = (current - prior) as f64 / prior as f64 * 100.0;
        parts.push(format!("delta {delta:+.1}%"));
    }
    if let Some(value) = building {
        parts.push(format!("building ${}", money(value)));
        if data.requested_building_value.is_some() {
            sources.push("requested");
        } else if let Some(records) = records {
            sources.push(records.parcel_source());
        }
    }
    if let Some(value) = land {
        parts.push(format!("land ${}", money(value)));
        if data.requested_land_value.is_some() {
            sources.push("requested");
        } else if let Some(records) = records {
            sources.push(records.parcel_source());
        }
    }
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (parts.join("; "), deal_sources(&sources))
    }
}

/// The assessed row promises a prior year and a reappraisal delta. When only
/// the current value is known, the label says exactly that.
fn deal_assessed_label(value: &str) -> &'static str {
    if value.contains(';') {
        "Assessed: current, prior, reappraisal delta"
    } else {
        "Assessed value"
    }
}

/// The tax row promises a class, a rate, and a prior bill. The full label is
/// honest only when the town record or the saved text supplies that structure;
/// a single manual figure is just the annual tax. An estimated figure says so
/// in the label, because it is not a bill.
fn deal_tax_label(data: &ReportData) -> &'static str {
    let structured = data.town.is_some()
        || data.records_facts.as_ref().is_some_and(|facts| {
            facts.tax.is_some()
                && (facts.tax_rate.is_some() || facts.tax_rate_nonresident.is_some())
        });
    if data.tax_estimated {
        "Estimated annual tax"
    } else if structured {
        "Annual tax: class estimate, rate, prior tax"
    } else {
        "Annual tax"
    }
}

fn deal_tax(data: &ReportData) -> (String, String) {
    if data.town.is_none() {
        return deal_tax_fallback(data);
    }
    let source = deal_source(
        data,
        data.tax_source_label.as_deref(),
        data.tax_source_url.as_deref(),
        "town grand list",
    );
    (live_deal_tax(data), source.to_string())
}

fn deal_tax_fallback(data: &ReportData) -> (String, String) {
    if let Some(tax) = data.requested_tax {
        return (
            money_float(Some(tax)),
            deal_source(
                data,
                data.tax_source_label.as_deref(),
                data.tax_source_url.as_deref(),
                "requested",
            )
            .to_string(),
        );
    }
    let Some(facts) = &data.records_facts else {
        return (NOT_IN_PACK.to_string(), String::new());
    };
    let Some(tax) = facts.tax else {
        return (NOT_IN_PACK.to_string(), String::new());
    };
    let source = deal_source(
        data,
        data.tax_source_label.as_deref(),
        data.tax_source_url.as_deref(),
        facts.tax_source(),
    )
    .to_string();
    let fy = facts
        .tax_fy
        .map(|fy| format!("FY{fy} "))
        .unwrap_or_default();
    // The 2026 grand list carries no class. With both rates in hand and no
    // class marker, show both estimates rather than guess the parcel's class.
    if facts.tax_class.is_none()
        && let (Some(resident), Some(nonresident), Some(assessed)) =
            (facts.tax_rate, facts.tax_rate_nonresident, facts.assessed)
    {
        let resident_tax = annual_estimate(assessed, resident);
        let nonresident_tax = annual_estimate(assessed, nonresident);
        let value = format!(
            "{fy}resident estimate {} at rate {resident:.4}; \
nonresident estimate {} at rate {nonresident:.4}",
            money_float(Some(resident_tax)),
            money_float(Some(nonresident_tax))
        );
        return (value, source);
    }
    let class = facts.tax_class.as_deref().unwrap_or("unknown");
    let value = match facts.tax_rate {
        Some(rate) => format!(
            "{fy}{class} estimate {} at rate {rate:.4}",
            money_float(Some(tax))
        ),
        None => format!("grand list {}", money_float(Some(tax))),
    };
    (value, source)
}

fn live_deal_tax(data: &ReportData) -> String {
    let Some(town) = &data.town else {
        return NOT_IN_PACK.to_string();
    };
    let fy = town.rates.fy;
    let tax = match town.class.as_str() {
        "resident" => town.resident_estimate.map(|value| {
            format!(
                "FY{fy} resident estimate {} at rate {:.4}",
                money_float(Some(value)),
                town.rates.resident
            )
        }),
        "nonresident" => town.nonresident_estimate.map(|value| {
            format!(
                "FY{fy} nonresident estimate {} at rate {:.4}",
                money_float(Some(value)),
                town.rates.nonresident
            )
        }),
        other => {
            let mut parts = Vec::new();
            if let Some(value) = town.resident_estimate {
                parts.push(format!(
                    "resident {} at {:.4}",
                    money_float(Some(value)),
                    town.rates.resident
                ));
            }
            if let Some(value) = town.nonresident_estimate {
                parts.push(format!(
                    "nonresident {} at {:.4}",
                    money_float(Some(value)),
                    town.rates.nonresident
                ));
            }
            if parts.is_empty() {
                None
            } else {
                Some(format!("class {other}; FY{fy} {}", parts.join("; ")))
            }
        }
    }
    .unwrap_or_else(|| format!("FY{fy} estimate {NOT_IN_PACK}; rate {NOT_IN_PACK}"));
    let prior_tax = town
        .prior_tax
        .map(|value| format!("prior tax {}", money_float(Some(value))))
        .unwrap_or_else(|| format!("prior tax {NOT_IN_PACK}"));
    format!("{tax}; {prior_tax}")
}

/// The exemption code a transfer carries, when it is a real exemption. The
/// codes `0`, `00`, a blank, and `none` all mean no exemption.
fn transfer_exemption(transfer: &Transfer) -> Option<&str> {
    let code = transfer.exemption.as_deref()?.trim();
    if code.is_empty()
        || code.chars().all(|character| character == '0')
        || code.eq_ignore_ascii_case("none")
    {
        None
    } else {
        Some(code)
    }
}

/// A transfer is a sale only when it reports consideration and carries no
/// exemption. A $0 or exempt transfer is a deed, not a sale.
fn is_sale_transfer(transfer: &Transfer) -> bool {
    transfer.price.is_some_and(|price| price > 0.0) && transfer_exemption(transfer).is_none()
}

/// The latest transfer with consideration and no exemption, the one the
/// `Last sale` row may name. The newest transfer of any kind is the current
/// deed; it may be $0 or exempt.
fn newest_sale(transfers: &[Transfer]) -> Option<&Transfer> {
    transfers
        .iter()
        .filter(|transfer| is_sale_transfer(transfer))
        .max_by(|left, right| left.close_date.cmp(&right.close_date))
}

/// A caller-supplied last-sale price counts only when it is positive
/// consideration. A $0 row is a transfer, not a sale.
fn positive_sale_price(price: Option<i64>) -> Option<i64> {
    price.filter(|price| *price > 0)
}

/// True when the caller's last-sale flags describe a sale. A $0 price names a
/// transfer, so its date, price, and deed book/page are ignored.
fn manual_sale_active(data: &ReportData) -> bool {
    data.requested_last_sale_price.is_none_or(|price| price > 0)
}

/// The last-sale date the caller supplied, when its flags describe a sale.
fn manual_sale_date(data: &ReportData) -> Option<&str> {
    if !manual_sale_active(data) {
        return None;
    }
    data.requested_last_sale_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// The transfer the Deal sheet's `Last sale` row uses when the transfer layer
/// wins: the newest consideration sale, unless the caller's town-record sale
/// is newer or the transfer layer is not the sale's named page.
fn deal_sale_transfer(data: &ReportData) -> Option<&Transfer> {
    let manual_price = positive_sale_price(data.requested_last_sale_price);
    let manual_date = manual_sale_date(data);
    let newest = newest_sale(&data.transfers);
    let town_record_sale =
        town_record_page(data).is_some() && (manual_date.is_some() || manual_price.is_some());
    let newer_transfer = newest.is_some_and(|transfer| match manual_date {
        Some(date) => transfer
            .close_date
            .as_deref()
            .is_some_and(|transfer_date| transfer_date > date),
        None => true,
    });
    if let Some(transfer) = newest
        && (!town_record_sale || newer_transfer)
    {
        Some(transfer)
    } else {
        None
    }
}

/// The layer a sale transfer names. A PTT record is not a VCGI record.
fn sale_transfer_source(transfer: &Transfer) -> &'static str {
    if transfer.source == "ptt" {
        "Vermont PTT"
    } else {
        "VCGI"
    }
}

fn deal_last_sale(data: &ReportData) -> (String, String) {
    // A sale the caller read from the town record is the pack's stated last
    // sale, unless the transfer layer already carries a newer sale. The table
    // in Sale history stays as its own source.
    let manual_price = positive_sale_price(data.requested_last_sale_price);
    let manual_date = manual_sale_date(data);
    if let Some(transfer) = deal_sale_transfer(data) {
        let date = transfer
            .close_date
            .clone()
            .unwrap_or_else(|| NOT_IN_PACK.to_string());
        let price = transfer
            .price
            .map(|value| format!("${}", money(value as i64)))
            .unwrap_or_else(|| NOT_IN_PACK.to_string());
        let deed = match (&transfer.deed_book, &transfer.deed_page) {
            (Some(book), Some(page)) => format!("deed {book}/{page}"),
            (Some(book), None) => format!("deed {book}"),
            (None, Some(page)) => format!("deed page {page}"),
            (None, None) => format!("deed {NOT_IN_PACK}"),
        };
        return (
            format!("{date}; {price}; {deed}"),
            sale_transfer_source(transfer).to_string(),
        );
    }

    let records = data.records_facts.as_ref();
    let records_date = records.and_then(|facts| {
        facts
            .last_sale_date
            .as_deref()
            .filter(|_| facts.last_sale_price.is_none_or(|price| price > 0))
    });
    let date = manual_date.or(records_date);
    let price = manual_price
        .or_else(|| records.and_then(|facts| positive_sale_price(facts.last_sale_price)));
    let book = if manual_sale_active(data) {
        data.requested_book
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    } else {
        None
    }
    .or_else(|| records.and_then(|facts| facts.book.as_deref()));
    let page = if manual_sale_active(data) {
        data.requested_page
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    } else {
        None
    }
    .or_else(|| records.and_then(|facts| facts.page.as_deref()));

    let mut parts = Vec::new();
    let mut sources = Vec::new();
    if let Some(date) = date {
        parts.push(date.to_string());
        if manual_date.is_some() {
            sources.push(deal_source(
                data,
                data.sale_source_label.as_deref(),
                data.sale_source_url.as_deref(),
                "requested",
            ));
        } else if let Some(records) = records {
            sources.push(deal_source(
                data,
                data.sale_source_label.as_deref(),
                data.sale_source_url.as_deref(),
                records.last_sale_source(),
            ));
        }
    }
    if let Some(price) = price {
        parts.push(format!("${}", money(price)));
        if manual_price.is_some() {
            sources.push(deal_source(
                data,
                data.sale_source_label.as_deref(),
                data.sale_source_url.as_deref(),
                "requested",
            ));
        } else if let Some(records) = records {
            sources.push(deal_source(
                data,
                data.sale_source_label.as_deref(),
                data.sale_source_url.as_deref(),
                records.last_sale_source(),
            ));
        }
    }
    let deed = match (book, page) {
        (Some(book), Some(page)) => Some(format!("deed {book}/{page}")),
        (Some(book), None) => Some(format!("deed {book}")),
        (None, Some(page)) => Some(format!("deed page {page}")),
        (None, None) => None,
    };
    if let Some(deed) = deed {
        parts.push(deed);
        // The book/page is a deed fact, not a sales-report fact. Cite the
        // document the caller named for the deed; `deal_sources` folds it into
        // one label when the sale and the deed share a document.
        let fallback = if manual_sale_active(data)
            && (data.requested_book.is_some() || data.requested_page.is_some())
        {
            "requested"
        } else if let Some(records) = records {
            records.last_sale_source()
        } else {
            "requested"
        };
        sources.push(deal_source(
            data,
            data.deed_source_label.as_deref(),
            data.deed_source_url.as_deref(),
            fallback,
        ));
    }
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (parts.join("; "), deal_sources(&sources))
    }
}

/// The price the Deal sheet's `Last sale` row shows, with the document that
/// carries it. The Build `Last sale $/sqft` divides this price; a $0 or exempt
/// transfer records a deed and never supplies a sale price.
fn deal_last_sale_price(data: &ReportData) -> Option<(f64, String)> {
    if let Some(transfer) = deal_sale_transfer(data) {
        return Some((transfer.price?, sale_transfer_source(transfer).to_string()));
    }
    if let Some(price) = positive_sale_price(data.requested_last_sale_price) {
        return Some((
            price as f64,
            deal_source(
                data,
                data.sale_source_label.as_deref(),
                data.sale_source_url.as_deref(),
                "requested",
            )
            .to_string(),
        ));
    }
    let records = data.records_facts.as_ref()?;
    let price = positive_sale_price(records.last_sale_price)?;
    Some((
        price as f64,
        deal_source(
            data,
            data.sale_source_label.as_deref(),
            data.sale_source_url.as_deref(),
            records.last_sale_source(),
        )
        .to_string(),
    ))
}

/// The `Current deed` row. It is separate from the last sale: a deed can name
/// an owner and a book/page the transfer layer never indexed, and a $0 or
/// exempt transfer is the deed, not a sale. Without a caller-named deed the
/// newest transfer is the current deed.
fn deal_current_deed(data: &ReportData) -> (String, String) {
    let date = data
        .requested_deed_date
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let book = data
        .requested_deed_book
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let page = data
        .requested_deed_page
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if date.is_none() && book.is_none() && page.is_none() {
        let newest = data
            .transfers
            .iter()
            .max_by(|left, right| left.close_date.cmp(&right.close_date));
        let Some(transfer) = newest else {
            return (NOT_IN_PACK.to_string(), String::new());
        };
        let value = deed_transfer_value(transfer);
        if value == NOT_IN_PACK {
            return (value, String::new());
        }
        let source = if transfer.source == "ptt" {
            "Vermont PTT"
        } else {
            "VCGI"
        };
        return (value, source.to_string());
    }

    let mut parts = Vec::new();
    if let Some(date) = date {
        parts.push(date.to_string());
    }
    match (book, page) {
        (Some(book), Some(page)) => parts.push(format!("{book}/{page}")),
        (Some(book), None) => parts.push(book.to_string()),
        (None, Some(page)) => parts.push(format!("page {page}")),
        (None, None) => {}
    }
    // A matching transfer carries the exemption the deed row must name.
    let matched = data
        .transfers
        .iter()
        .find(|transfer| deed_matches(transfer, date, book, page));
    if let Some(exemption) = matched.and_then(transfer_exemption) {
        parts.push(format!("exemption {exemption}"));
    }
    if parts.is_empty() {
        (NOT_IN_PACK.to_string(), String::new())
    } else {
        (
            parts.join("; "),
            deal_source(
                data,
                data.deed_source_label.as_deref(),
                data.deed_source_url.as_deref(),
                "requested",
            )
            .to_string(),
        )
    }
}

/// The class the annual estimate uses, with the marker that decided it:
/// `HSDECL` when the parcel layer carries the homestead declaration, otherwise
/// the prior grand list's CAT.
pub(crate) fn town_class_label(town: &TownRecord) -> String {
    let marker = match town.homestead_declared {
        Some(true) => Some("HSDECL=Y".to_string()),
        Some(false) => Some("HSDECL=N".to_string()),
        None => town
            .prior
            .as_ref()
            .and_then(|row| row.cat)
            .map(|cat| format!("CAT {cat}")),
    };
    match marker {
        Some(marker) => format!("{} ({marker})", town.class),
        None => town.class.clone(),
    }
}

/// The document the class marker came from: VCGI's `HSDECL`, else the prior
/// grand list's CAT column. `None` when neither marker exists.
pub(crate) fn town_class_source(town: &TownRecord) -> Option<&'static str> {
    if town.homestead_declared.is_some() {
        Some("VCGI parcels")
    } else if town.prior.as_ref().and_then(|row| row.cat).is_some() {
        Some("prior grand list")
    } else {
        None
    }
}

/// The value cell for a deed read from a transfer: date, book/page, and the
/// exemption code when the transfer is exempt.
fn deed_transfer_value(transfer: &Transfer) -> String {
    let mut parts = Vec::new();
    if let Some(date) = transfer.close_date.as_deref() {
        parts.push(date.to_string());
    }
    match (&transfer.deed_book, &transfer.deed_page) {
        (Some(book), Some(page)) => parts.push(format!("{book}/{page}")),
        (Some(book), None) => parts.push(book.clone()),
        (None, Some(page)) => parts.push(format!("page {page}")),
        (None, None) => {}
    }
    if let Some(exemption) = transfer_exemption(transfer) {
        parts.push(format!("exemption {exemption}"));
    }
    if parts.is_empty() {
        NOT_IN_PACK.to_string()
    } else {
        parts.join("; ")
    }
}

fn deed_matches(
    transfer: &Transfer,
    date: Option<&str>,
    book: Option<&str>,
    page: Option<&str>,
) -> bool {
    if let Some(date) = date
        && transfer.close_date.as_deref() == Some(date)
    {
        return true;
    }
    book.is_some()
        && transfer.deed_book.as_deref() == book
        && page.is_none_or(|page| transfer.deed_page.as_deref() == Some(page))
}

fn deal_flood(data: &ReportData) -> String {
    let Some(flood) = &data.flood else {
        return NOT_IN_PACK.to_string();
    };
    if flood.gap.is_some() {
        return NOT_IN_PACK.to_string();
    }
    let zone = flood
        .zone_label()
        .unwrap_or_else(|| NOT_IN_PACK.to_string());
    let sfha = flood
        .sfha
        .map(|value| format!("SFHA {}", if value { "yes" } else { "no" }))
        .unwrap_or_else(|| format!("SFHA {NOT_IN_PACK}"));
    if zone == NOT_IN_PACK && sfha.ends_with(NOT_IN_PACK) {
        return NOT_IN_PACK.to_string();
    }
    format!("{zone}; {sfha}")
}

fn deal_permits(data: &ReportData) -> String {
    let Some(permits) = &data.permits else {
        return NOT_IN_PACK.to_string();
    };
    let summary = match permits.status {
        crate::town::permits::PermitStatus::NoneOnFile => "none on file".to_string(),
        crate::town::permits::PermitStatus::Found => {
            let ids = permits
                .projects
                .iter()
                .map(|project| project.project_id.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            if ids.is_empty() {
                "permit on file; number not reported".to_string()
            } else {
                format!("permit {ids}")
            }
        }
    };
    let plans: usize = permits
        .projects
        .iter()
        .map(|project| project.documents_in("Approved Plans"))
        .sum();
    format!("{summary}; {plans} plans")
}

fn deal_comps(data: &ReportData) -> String {
    let Some(comps) = &data.comps else {
        return NOT_IN_PACK.to_string();
    };
    let count = format!("{} comps", comps.counts.kept);
    let median = comps
        .stats
        .median_price
        .map(|value| format!("median {}", money_float(Some(value))))
        .unwrap_or_else(|| format!("median {NOT_IN_PACK}"));
    let range = match (comps.stats.min_price, comps.stats.max_price) {
        (Some(min), Some(max)) => {
            format!("range ${} to ${}", money(min as i64), money(max as i64))
        }
        _ => format!("range {NOT_IN_PACK}"),
    };
    format!("{count}; {median}; {range}")
}

fn deal_rentals(data: &ReportData) -> String {
    let Some(rentals) = &data.rentals else {
        return NOT_IN_PACK.to_string();
    };
    if rentals.count == 0 {
        return format!("0 rentals; median {NOT_IN_PACK}; rent/sqft {NOT_IN_PACK}");
    }
    let count = format!("{} rentals", rentals.count);
    let median = rentals
        .median_rent
        .map(|value| format!("median {}", money_float(Some(value))))
        .unwrap_or_else(|| format!("median {NOT_IN_PACK}"));
    let per_sqft = rentals
        .rent_per_sqft
        .map(|value| format!("rent/sqft {}", money_float(Some(value))))
        .unwrap_or_else(|| format!("rent/sqft {NOT_IN_PACK}"));
    format!("{count}; {median}; {per_sqft}")
}

fn deal_records(data: &ReportData) -> String {
    match &data.records {
        Some(records) => format!(
            "{} saved; {} to pull",
            records.present_count(),
            records.missing_count()
        ),
        None => NOT_IN_PACK.to_string(),
    }
}

/// The existing building's facts as `[item, value, source]`, and whether any of
/// the facts that keep the Build section are present.
///
/// Source priority follows the pack: the assessor card, then the value the
/// caller passed, then the MLS subject row. A figure that no source supplies is
/// omitted; it is never zero and never a `not reported` row.
pub(crate) fn existing_building(data: &ReportData) -> (Vec<Vec<String>>, bool) {
    let living_area = existing_living_area(data);
    let year = existing_year(data);
    let beds_baths = existing_beds_baths(data);
    let lot = existing_lot(data);
    let last_sale_price = deal_last_sale_price(data);
    let list_price = existing_list_price(data);
    let last_sale = living_area.and_then(|(area, _)| {
        last_sale_price.map(|(price, source)| (money_float(Some(price / area)), source))
    });
    let list = living_area.and_then(|(area, _)| {
        list_price.map(|(price, source)| (money_float(Some(price / area)), source))
    });
    let assessed = living_area.and_then(|(area, _)| existing_assessed_per_sqft(data, area));
    let split = existing_assessed_split(data);

    let present = living_area.is_some()
        || year.is_some()
        || beds_baths.is_some()
        || last_sale.is_some()
        || list.is_some();

    let mut rows = Vec::new();
    if let Some((area, source)) = living_area {
        rows.push(item_row("Living area", sqft_label(area), source));
    }
    if let Some((year, source)) = year {
        rows.push(item_row("Year built", year.to_string(), source));
    }
    if let Some((value, source)) = beds_baths {
        rows.push(item_row("Beds / baths", value, source));
    }
    if let Some((acres, source)) = lot {
        rows.push(item_row("Lot", acre_label(acres), source));
    }
    if let Some((value, source)) = last_sale {
        rows.push(item_row("Last sale $/sqft", value, &source));
    }
    if let Some((value, source)) = list {
        rows.push(item_row("List $/sqft", value, source));
    }
    if let Some((value, source)) = assessed {
        rows.push(item_row("Assessed $/sqft", value, source));
    }
    if let Some((value, source)) = split {
        rows.push(item_row("Assessed building / land", value, source));
    }

    (rows, present)
}

fn item_row(item: &str, value: String, source: &str) -> Vec<String> {
    vec![item.to_string(), value, source.to_string()]
}

fn existing_living_area(data: &ReportData) -> Option<(f64, &'static str)> {
    if let Some(area) = data
        .assessor
        .as_ref()
        .and_then(|card| card.living_area_sqft)
        .filter(|area| *area > 0)
    {
        return Some((area as f64, "VGSI"));
    }
    if let Some(area) = data.requested_sqft.filter(|area| *area > 0) {
        return Some((f64::from(area), "requested"));
    }
    data.comps
        .as_ref()
        .and_then(|comps| comps.subject.as_ref())
        .and_then(|subject| subject.comp.sqft)
        .filter(|area| *area > 0.0)
        .map(|area| (area, "MLS"))
}

fn existing_year(data: &ReportData) -> Option<(i64, &'static str)> {
    if let Some(year) = data
        .assessor
        .as_ref()
        .and_then(|card| card.year_built)
        .filter(|year| *year > 0)
    {
        return Some((year, "VGSI"));
    }
    if let Some(year) = data.requested_year.filter(|year| *year > 0) {
        return Some((year, "requested"));
    }
    data.comps
        .as_ref()
        .and_then(|comps| comps.subject.as_ref())
        .and_then(|subject| subject.comp.year_built)
        .filter(|year| *year > 0)
        .map(|year| (i64::from(year), "MLS"))
}

fn existing_beds_baths(data: &ReportData) -> Option<(String, &'static str)> {
    if let Some(card) = &data.assessor {
        let baths = match (card.baths_full, card.baths_half) {
            (Some(full), Some(half)) => Some(full as f64 + half as f64 * 0.5),
            (Some(full), None) => Some(full as f64),
            (None, Some(half)) => Some(half as f64 * 0.5),
            (None, None) => None,
        };
        if let Some(value) = beds_baths_label(card.bedrooms.map(|value| value as f64), baths) {
            return Some((value, "VGSI"));
        }
    }
    if let Some(value) = beds_baths_label(data.requested_beds, data.requested_baths) {
        return Some((value, "requested"));
    }
    let subject = data.comps.as_ref().and_then(|comps| comps.subject.as_ref());
    let (beds, baths) = match subject {
        Some(subject) => (subject.comp.beds, subject.comp.baths),
        None => (None, None),
    };
    beds_baths_label(beds, baths).map(|value| (value, "MLS"))
}

fn beds_baths_label(beds: Option<f64>, baths: Option<f64>) -> Option<String> {
    if beds.is_none() && baths.is_none() {
        return None;
    }
    let values: Vec<String> = [beds, baths]
        .into_iter()
        .flatten()
        .map(trim_number)
        .collect();
    Some(values.join(" / "))
}

fn existing_lot(data: &ReportData) -> Option<(f64, &'static str)> {
    if let Some(acres) = data.parcel.as_ref().and_then(|parcel| parcel.acres) {
        return Some((acres, "VCGI"));
    }
    if let Some(acres) = data.assessor.as_ref().and_then(|card| card.acres) {
        return Some((acres, "VGSI"));
    }
    data.requested_acres.map(|acres| (acres, "requested"))
}

fn existing_list_price(data: &ReportData) -> Option<(f64, &'static str)> {
    if let Some(price) = data.requested_list_price.filter(|price| *price > 0) {
        return Some((price as f64, "requested"));
    }
    data.comps
        .as_ref()
        .and_then(|comps| comps.subject.as_ref())
        .and_then(|subject| subject.comp.list_price)
        .map(|price| (price, "MLS"))
}

fn existing_assessed_per_sqft(
    data: &ReportData,
    living_area: f64,
) -> Option<(String, &'static str)> {
    let (assessed, source) = if let Some(card) = &data.assessor {
        let value = card.total_value.filter(|value| *value > 0).or_else(|| {
            match (card.building_value, card.land_value) {
                (Some(building), Some(land)) if building + land > 0 => Some(building + land),
                _ => None,
            }
        })?;
        (value, "VGSI")
    } else {
        (
            data.records_facts
                .as_ref()
                .and_then(|facts| facts.assessed)?,
            "records",
        )
    };
    Some((money_float(Some(assessed as f64 / living_area)), source))
}

fn existing_assessed_split(data: &ReportData) -> Option<(String, &'static str)> {
    if let Some(card) = &data.assessor
        && let (Some(building), Some(land)) = (card.building_value, card.land_value)
        && building > 0
        && land > 0
    {
        return Some((format!("${} / ${}", money(building), money(land)), "town"));
    }
    if let Some(facts) = &data.records_facts
        && let (Some(building), Some(land)) = (facts.building_value, facts.land_value)
        && building > 0
        && land > 0
    {
        return Some((
            format!("${} / ${}", money(building), money(land)),
            "records",
        ));
    }
    let parcel = data.parcel.as_ref()?;
    match (parcel.improvement_value, parcel.land_value) {
        (Some(building), Some(land)) if building > 0 && land > 0 => {
            Some((format!("${} / ${}", money(building), money(land)), "VCGI"))
        }
        _ => None,
    }
}

fn sqft_label(area: f64) -> String {
    if (area - area.round()).abs() < 0.005 {
        format!("{} sqft", money(area.round() as i64))
    } else {
        format!("{} sqft", trim_number(area))
    }
}

fn acre_label(acres: f64) -> String {
    if (acres - acres.round()).abs() < 0.005 {
        format!("{acres:.1} ac")
    } else {
        format!("{} ac", trim_number(acres))
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::build::build_stack;
    use crate::comps::{CompsOptions, CsvSource, analyze};
    use crate::sources::fema::{GeoPoint, parse_flood_body};
    use crate::town::assessor::parse_assessor_card;
    use crate::town::deed::{DeedReport, parse_deed_paste};
    use crate::types::{County, MarketPoint, Parcel, Transfer};

    fn parcel() -> Parcel {
        Parcel {
            span: "999-999-10001".to_string(),
            parcid: Some("024-3-142-000".to_string()),
            town: "KILLINGTON".to_string(),
            address: "1 TEST ROAD".to_string(),
            owner: Some("SAMPLE OWNER ONE".to_string()),
            homestead_declared: None,
            acres: Some(1.0),
            land_value: Some(50_000),
            improvement_value: Some(200_000),
            total_value: Some(250_000),
            gl_year: Some(2025),
            vcgi_gl_year: None,
        }
    }

    fn transfer() -> Transfer {
        Transfer {
            span: "99999910001".to_string(),
            close_date: Some("2020-01-01".to_string()),
            price: Some(200_000.0),
            deed_book: Some("100".to_string()),
            deed_page: Some("1".to_string()),
            exemption: Some("00".to_string()),
            property_category: Some("02".to_string()),
            acres: Some(1.0),
            source: "vcgi".to_string(),
            dln: None,
            received_date: None,
            posted_date: None,
            street: None,
            town: None,
            real_property_price_paid: None,
            town_code: None,
            parcel_id: None,
            seller: None,
            buyer: None,
            sellers: Vec::new(),
            buyers: Vec::new(),
        }
    }

    fn fixture_transfers(name: &str) -> Vec<Transfer> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/vcgi")
            .join(name);
        let text = std::fs::read_to_string(path).expect("transfer fixture");
        let body: serde_json::Value = serde_json::from_str(&text).expect("transfer json");
        crate::sources::vcgi::parse_transfers_body(&body)
    }

    fn county() -> County {
        County {
            name: "Rutland County".to_string(),
            fips: "50021".to_string(),
            source_url: COUNTIES_URL.to_string(),
            retrieved_at: "2026-12-02".to_string(),
        }
    }

    fn market() -> MarketReport {
        MarketReport {
            zip: "00001".to_string(),
            points: vec![MarketPoint {
                source: "zillow".to_string(),
                metric: "ZHVI".to_string(),
                geo: "00001".to_string(),
                date: "2026-10-31".to_string(),
                value: 551_250.0,
                yoy_pct: Some(10.25),
                source_url: "https://files.zillowstatic.com/zhvi.csv".to_string(),
                retrieved_at: "2026-11-30".to_string(),
                vintage: Some("2026-11-16".to_string()),
            }],
            gaps: Vec::new(),
            county: None,
        }
    }

    fn human_market_point(
        source: &str,
        metric: &str,
        geo: &str,
        date: &str,
        value: f64,
        yoy_pct: f64,
    ) -> MarketPoint {
        MarketPoint {
            source: source.to_string(),
            metric: metric.to_string(),
            geo: geo.to_string(),
            date: date.to_string(),
            value,
            yoy_pct: Some(yoy_pct),
            source_url: format!("https://example.test/{metric}"),
            retrieved_at: "2026-12-02".to_string(),
            vintage: None,
        }
    }

    fn human_market() -> MarketReport {
        MarketReport {
            zip: "05001".to_string(),
            points: vec![
                human_market_point("fred", "MORTGAGE30US", "US", "2026-11-25", 7.21, 15.18),
                human_market_point("fred", "VTSTHPI", "VT", "2026-07-01", 889.49, 2.80),
                human_market_point(
                    "fred",
                    "ATNHPIUS50021A",
                    "Rutland County, VT",
                    "2025-01-01",
                    266.91,
                    0.02,
                ),
                human_market_point("zillow", "ZHVI", "05001", "2026-10-31", 407_718.51, 4.80),
                human_market_point(
                    "zillow",
                    "for_sale_inventory",
                    "05001",
                    "2026-10-31",
                    28.0,
                    16.67,
                ),
            ],
            gaps: vec![
                MarketGap {
                    source: "zillow".to_string(),
                    metric: "median_sale_price".to_string(),
                    geo: "05001".to_string(),
                    message: "no median_sale_price row for ZIP 05001".to_string(),
                },
                MarketGap {
                    source: "zillow".to_string(),
                    metric: "ZORI".to_string(),
                    geo: "05001".to_string(),
                    message: "no ZORI row for ZIP 05001".to_string(),
                },
            ],
            county: Some(county()),
        }
    }

    fn human_market_data() -> ReportData {
        let mut data = data();
        data.zip = Some("05001".to_string());
        data.market = Some(human_market());
        data
    }

    fn comps() -> CompsReport {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/comps/sample.csv");
        analyze(
            &CsvSource::new(path),
            &CompsOptions {
                subject_address: Some("1 Test Road, Killington, VT 05751".to_string()),
                subject_sqft: None,
                months: None,
                as_of: Some("2026-11-30".to_string()),
            },
        )
        .expect("sample comps")
    }

    fn active_comps() -> ActiveReport {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/comps/prime-active.csv");
        crate::comps::active::load(&path).expect("prime active comps")
    }

    fn rentals() -> RentalsReport {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/rentals/sample.csv");
        crate::rentals::analyze(
            &crate::rentals::RentalCsvSource::new(path),
            &crate::rentals::RentalsOptions {
                subject_address: Some("1 Sample Road".to_string()),
            },
        )
        .expect("sample rentals")
    }

    fn flood() -> FloodReport {
        let point = GeoPoint {
            lon: -72.78,
            lat: 43.66,
        };
        parse_flood_body(
            &json!({
                "features": [{
                    "attributes": {
                        "FLD_ZONE": "X",
                        "ZONE_SUBTY": "AREA OF MINIMAL FLOOD HAZARD",
                        "SFHA_TF": "F",
                        "STATIC_BFE": -9999.0,
                        "DEPTH": -9999.0
                    }
                }]
            }),
            point,
            "https://hazards.fema.gov/query",
            "2026-11-30",
        )
    }

    fn records_report() -> RecordsReport {
        RecordsReport {
            rows: vec![
                RecordRow {
                    category: RecordCategory::Assessor,
                    record: "assessor-card".to_string(),
                    display: "assessor card".to_string(),
                    file: ASSESSOR_FILE.to_string(),
                    source: "VGSI".to_string(),
                    url: crate::town::VGSI_SEARCH_URL.to_string(),
                    retrieved_at: "2026-11-30".to_string(),
                    status: RecordStatus::Present,
                },
                RecordRow {
                    category: RecordCategory::Permits,
                    record: "wwdocs-project".to_string(),
                    display: "WWDocs project".to_string(),
                    file: String::new(),
                    source: "WWDocs".to_string(),
                    url: crate::town::WWDOCS_SEARCH_URL.to_string(),
                    retrieved_at: "2026-11-30".to_string(),
                    status: RecordStatus::Missing,
                },
                RecordRow {
                    category: RecordCategory::Deed,
                    record: "deed-index".to_string(),
                    display: "deed index".to_string(),
                    file: DEED_FILE.to_string(),
                    source: "RECORDhub / town clerk".to_string(),
                    url: crate::town::DEED_SEARCH_URL.to_string(),
                    retrieved_at: "2026-11-30".to_string(),
                    status: RecordStatus::Present,
                },
                RecordRow {
                    category: RecordCategory::Permits,
                    record: "ww-9-9999-plan".to_string(),
                    display: "ww-9-9999-plan".to_string(),
                    file: "records/permits/plans/ww-9-9999-plan.pdf".to_string(),
                    source: "WWDocs".to_string(),
                    url: crate::town::WWDOCS_SEARCH_URL.to_string(),
                    retrieved_at: "2026-11-30".to_string(),
                    status: RecordStatus::Present,
                },
                RecordRow {
                    category: RecordCategory::Town,
                    record: "tax-bill".to_string(),
                    display: "tax bill".to_string(),
                    file: String::new(),
                    source: "town clerk".to_string(),
                    url: String::new(),
                    retrieved_at: "2026-11-30".to_string(),
                    status: RecordStatus::Missing,
                },
                RecordRow {
                    category: RecordCategory::Town,
                    record: "Tax warrant text".to_string(),
                    display: "Tax warrant text".to_string(),
                    file: "records/town/text/tax-warrant.txt".to_string(),
                    source: "text extract".to_string(),
                    url: String::new(),
                    retrieved_at: "2026-11-30".to_string(),
                    status: RecordStatus::Present,
                },
            ],
            missing: vec![
                MissingRecord {
                    category: RecordCategory::Permits,
                    record: "wwdocs-project".to_string(),
                    display: "WWDocs project".to_string(),
                    instruction:
                        "save as records/permits/wwdocs-project.pdf and pass --permits-pdf"
                            .to_string(),
                },
                MissingRecord {
                    category: RecordCategory::Town,
                    record: "tax-bill".to_string(),
                    display: "Tax bill".to_string(),
                    instruction: "save as records/town/tax-bill.pdf".to_string(),
                },
            ],
            plans_dir_supplied: true,
        }
    }

    fn assessor() -> AssessorCard {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/town/vgsi-card.html");
        let html = std::fs::read_to_string(path).expect("assessor fixture");
        parse_assessor_card(&html, "999-999-10001").expect("assessor card")
    }

    fn data() -> ReportData {
        ReportData {
            address: "1 Test Road, Killington, VT 05751".to_string(),
            town_name: None,
            generated_at: "2026-11-30".to_string(),
            zip: Some("00001".to_string()),
            parcel: Some(parcel()),
            parcel_retrieved_at: Some("2026-11-30".to_string()),
            town: None,
            assessor: None,
            assessor_paste: None,
            permits: None,
            permits_paste: None,
            deed: None,
            deed_paste: None,
            transfers: vec![transfer()],
            transfers_retrieved_at: Some("2026-11-30".to_string()),
            ptt_url: None,
            comps: Some(comps()),
            comps_retrieved_at: Some("2026-11-30".to_string()),
            csv_path: Some("fixtures/comps/sample.csv".to_string()),
            active_comps: Some(active_comps()),
            active_comps_retrieved_at: Some("2026-11-30".to_string()),
            rentals: Some(rentals()),
            rentals_retrieved_at: Some("2026-11-30".to_string()),
            rentals_csv_path: Some("fixtures/rentals/sample.csv".to_string()),
            market: Some(market()),
            build: Some(build_stack(1100, "custom", false, false).expect("build stack")),
            requested_sqft: Some(1100),
            requested_list_price: None,
            requested_year: None,
            requested_beds: None,
            requested_baths: None,
            requested_mls_id: None,
            requested_listing_url: None,
            requested_span: None,
            requested_owner: None,
            requested_acres: None,
            requested_assessed: None,
            requested_building_value: None,
            requested_land_value: None,
            requested_last_sale_date: None,
            requested_last_sale_price: None,
            requested_book: None,
            requested_page: None,
            requested_tax: None,
            cama: CamaCard::default(),
            requested_tax_basis: None,
            town_record_url: None,
            town_record_label: "town record".to_string(),
            tax_source_url: None,
            tax_source_label: None,
            sale_source_url: None,
            sale_source_label: None,
            deed_source_url: None,
            deed_source_label: None,
            tax_estimated: false,
            requested_deed_date: None,
            requested_deed_book: None,
            requested_deed_page: None,
            records_facts: None,
            flood: Some(flood()),
            offline_notes: std::collections::BTreeMap::new(),
            records: Some(records_report()),
            town_text: Vec::new(),
            gaps: Vec::new(),
        }
    }

    #[test]
    fn zip_is_derived_from_the_address() {
        assert_eq!(
            zip_from_address("1 Test Road, Killington, VT 05751").as_deref(),
            Some("05751")
        );
        assert_eq!(
            zip_from_address("1 Test Road, Killington, VT 05751-1234").as_deref(),
            Some("05751")
        );
        assert_eq!(zip_from_address("1 Test Road, Killington, VT"), None);
    }

    #[test]
    fn slug_is_lowercase_and_hyphenated() {
        assert_eq!(
            slug_from_address("1 Test Road, Killington, VT 05751"),
            "1-test-road-killington-vt-05751"
        );
        assert_eq!(slug_from_address("   "), "report");
    }

    #[test]
    fn markdown_contains_the_subject_span_and_each_figure() {
        let text = markdown::render(&data());

        assert!(text.contains("## Subject"));
        assert!(text.contains("999-999-10001"));
        assert!(text.contains("$173,000"));
        assert!(text.contains("$551,250.00"));
        assert!(text.contains("Zone X"));
        for section in [
            "## Sale history",
            "## Comps",
            "## Rentals",
            "## Market",
            "## Build",
            "## Flood",
            "## Sources",
        ] {
            assert!(text.contains(section), "missing {section}");
        }
    }

    fn markdown_market_section(text: &str) -> &str {
        let start = text.find("## Market").expect("market section");
        let after = start + "## Market".len();
        let end = text[after..]
            .find("\n## ")
            .map(|offset| after + offset)
            .unwrap_or(text.len());
        &text[start..end]
    }

    fn html_market_section(text: &str) -> &str {
        const HEAD: &str = "<h2>Market</h2>";
        let start = text.find(HEAD).expect("market section");
        let after = start + HEAD.len();
        let end = text[after..]
            .find("<h2>")
            .map(|offset| after + offset)
            .unwrap_or(text.len());
        &text[start..end]
    }

    #[test]
    fn the_market_section_reads_as_human_prose() {
        let text = markdown::render(&human_market_data());
        let market = markdown_market_section(&text);

        for label in [
            "30-year fixed mortgage rate",
            "Vermont house price index",
            "Rutland County house price index",
            "Zillow home value index (ZHVI)",
            "For-sale listings",
        ] {
            assert!(market.contains(label), "missing {label}");
        }
        assert!(
            market.contains("| Metric | Area | Value | Year over year | As of | Source |"),
            "missing human table header"
        );
        assert!(market.contains(
            "| 30-year fixed mortgage rate | US | 7.21% | up 15.18% | Nov 25, 2026 | FRED |"
        ));
        assert!(market.contains("$407,718.51"));
        assert!(market.contains(
            "| For-sale listings | ZIP 05001 | 28 | up 16.67% | Oct 31, 2026 | Zillow |"
        ));
        assert!(market.contains("ZIP 05001, Rutland County. Market data retrieved 2026-12-02."));
        assert!(!market.contains("Not available for this market"));
        assert!(market.contains("Source: FRED and Zillow. Retrieved 2026-12-02."));
    }

    #[test]
    fn the_market_section_hides_raw_codes_and_sources() {
        let text = markdown::render(&human_market_data());
        let market = markdown_market_section(&text);

        for raw in [
            "MORTGAGE30US",
            "VTSTHPI",
            "ATNHPIUS",
            "for_sale_inventory",
            "zillow",
            "fred",
        ] {
            assert!(
                !market.contains(raw),
                "raw {raw} leaked into the Market section"
            );
        }
        assert!(
            !market.contains("| ZHVI |"),
            "raw ZHVI leaked into the table"
        );
        assert!(market.contains("Zillow home value index (ZHVI)"));
    }

    #[test]
    fn the_html_market_section_reads_as_human_prose() {
        let text = html::render(&human_market_data());
        let market = html_market_section(&text);

        for label in [
            "30-year fixed mortgage rate",
            "Vermont house price index",
            "Rutland County house price index",
            "Zillow home value index (ZHVI)",
            "For-sale listings",
        ] {
            assert!(market.contains(label), "missing {label}");
        }
        assert!(market.contains("<th>Metric</th>"));
        assert!(market.contains("<th>As of</th>"));
        assert!(market.contains("$407,718.51"));
        assert!(market.contains("up 15.18%"));
        assert!(market.contains("Nov 25, 2026"));
        assert!(!market.contains("Not available for this market"));
        for raw in [
            "MORTGAGE30US",
            "VTSTHPI",
            "ATNHPIUS",
            "for_sale_inventory",
            "zillow",
            "fred",
        ] {
            assert!(
                !market.contains(raw),
                "raw {raw} leaked into the HTML Market section"
            );
        }
        assert!(
            !market.contains("<td>ZHVI</td>"),
            "raw ZHVI leaked into the table"
        );
    }

    #[test]
    fn a_market_without_a_county_omits_the_county_phrase() {
        let mut market = human_market();
        market.county = None;
        market
            .points
            .retain(|point| !point.metric.starts_with("ATNHPIUS"));
        let mut data = human_market_data();
        data.market = Some(market);

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("ZIP 05001. Market data retrieved 2026-12-02."));
        assert!(!markdown_market_section(&markdown).contains("Rutland County"));
        assert!(html.contains("ZIP 05001. Market data retrieved 2026-12-02."));
        assert!(!html_market_section(&html).contains("Rutland County"));
    }

    fn chittenden() -> County {
        County {
            name: "Chittenden County".to_string(),
            fips: "50007".to_string(),
            source_url: COUNTIES_URL.to_string(),
            retrieved_at: "2026-12-02".to_string(),
        }
    }

    /// Answers the two national series and fails the county one, so the batch
    /// carries a gap named by series id.
    struct CountySeriesFails;

    impl crate::sources::fred::FredTransport for CountySeriesFails {
        fn get_text(&self, url: &str) -> crate::Result<String> {
            if url.contains("ATNHPIUS") {
                return Err(crate::Error::Http {
                    status: 500,
                    url: url.to_string(),
                });
            }
            Ok("observation_date,SERIES\n2026-11-25,7.21\n".to_string())
        }
    }

    #[test]
    fn a_failed_county_series_keeps_the_county_header_and_names_the_series() {
        let batch =
            crate::sources::fred::fetch_all(&CountySeriesFails, "2026-12-02", Some(&chittenden()));
        let mut market = human_market();
        market.zip = "05408".to_string();
        market.county = Some(chittenden());
        market.points = batch.points;
        market.gaps = batch.gaps;
        let mut data = human_market_data();
        data.market = Some(market);

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(
            markdown.contains("ZIP 05408, Chittenden County. Market data retrieved 2026-12-02.")
        );
        assert!(html.contains("ZIP 05408, Chittenden County. Market data retrieved 2026-12-02."));
        assert!(!markdown.contains("ZIP 05408. Market data"));

        let value: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");
        let gaps = value["market"]["gaps"].as_array().expect("gaps");
        assert!(
            gaps.iter().any(|gap| gap["metric"] == "ATNHPIUS50007A"),
            "the gap does not name the county series"
        );
    }

    #[test]
    fn data_json_carries_the_county_object() {
        let value: serde_json::Value =
            serde_json::from_str(&human_market_data().to_json_pretty().expect("json"))
                .expect("parse");

        assert_eq!(value["market"]["county"]["name"], "Rutland County");
        assert_eq!(value["market"]["county"]["fips"], "50021");
        assert_eq!(value["market"]["county"]["source_url"], COUNTIES_URL);
        assert_eq!(value["market"]["county"]["retrieved_at"], "2026-12-02");
    }

    #[test]
    fn the_county_adds_one_vcgi_boundary_source_row() {
        let rows = human_market_data().source_rows();
        let boundary: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "VCGI boundary")
            .collect();

        assert_eq!(boundary.len(), 1);
        assert_eq!(boundary[0].figure, "County Rutland County (50021)");
        assert_eq!(boundary[0].url, COUNTIES_URL);
        assert_eq!(boundary[0].retrieved_at, "2026-12-02");
    }

    #[test]
    fn an_unknown_market_metric_keeps_its_raw_label() {
        let mut market = human_market();
        market.points.push(human_market_point(
            "fred",
            "CUSTOM_INDEX",
            "VT",
            "2026-09-01",
            12.5,
            1.0,
        ));
        let mut data = human_market_data();
        data.market = Some(market);

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown_market_section(&markdown).contains("| CUSTOM_INDEX | Vermont |"));
        assert!(html_market_section(&html).contains("<td>CUSTOM_INDEX</td><td>Vermont</td>"));
    }

    #[test]
    fn market_values_and_dates_use_plain_units() {
        assert_eq!(market_yoy(Some(15.18)), "up 15.18%");
        assert_eq!(market_yoy(Some(-1.2)), "down 1.20%");
        assert_eq!(market_yoy(Some(0.0)), "flat");
        assert_eq!(market_yoy(None), "not reported");
        assert_eq!(market_value("MORTGAGE30US", 7.21), "7.21%");
        assert_eq!(market_value("VTSTHPI", 889.49), "889.49");
        assert_eq!(market_value("ZHVI", 407_718.51), "$407,718.51");
        assert_eq!(market_value("for_sale_inventory", 28.0), "28");
        assert_eq!(market_date("2026-11-25"), "Nov 25, 2026");
        assert_eq!(market_date("fall 2026"), "fall 2026");
    }

    #[test]
    fn data_json_market_points_stay_raw() {
        let value: serde_json::Value =
            serde_json::from_str(&human_market_data().to_json_pretty().expect("json"))
                .expect("parse");
        let points = value["market"]["points"].as_array().expect("points");

        assert_eq!(points[0]["metric"], "MORTGAGE30US");
        assert_eq!(points[0]["value"], 7.21);
        assert_eq!(points[1]["metric"], "VTSTHPI");
        assert_eq!(points[2]["metric"], "ATNHPIUS50021A");
        assert_eq!(points[2]["geo"], "Rutland County, VT");
        assert_eq!(points[3]["metric"], "ZHVI");
        assert_eq!(points[3]["value"], 407_718.51);
        assert_eq!(points[4]["source"], "zillow");
    }

    #[test]
    fn the_active_competition_section_renders_its_table() {
        let text = markdown::render(&data());

        assert!(text.contains("## Active competition"));
        assert!(text.contains(
            "| Address | Listing date | List price | $/sqft | Beds | Baths | Sqft | DOM | Type |"
        ));
        assert!(text.contains("500 Test Road"));
        assert!(text.contains("2026-06-01"));
        assert!(text.contains("$350,000"));
    }

    #[test]
    fn the_active_section_is_omitted_when_no_active_csv_was_passed() {
        let mut data = data();
        data.active_comps = None;

        assert!(!markdown::render(&data).contains("## Active competition"));
        assert!(!html::render(&data).contains("<h2>Active competition</h2>"));
    }

    #[test]
    fn the_sold_table_adds_list_price_ratio_year_and_lot() {
        let text = markdown::render(&data());

        assert!(text.contains(
            "| Address | Close date | Price | $/sqft | Beds | Baths | Sqft | DOM | List price | Sold/list | Year | Lot | Type |"
        ));
        assert!(text.contains("| Year | Lot | Type |"));
    }

    #[test]
    fn the_size_adjusted_range_and_cma_review_render() {
        let mut data = data();
        data.comps = Some(
            crate::comps::analyze(
                &CsvSource::new(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../../fixtures/comps/prime-sold.csv"),
                ),
                &CompsOptions {
                    subject_sqft: Some(1500.0),
                    as_of: Some("2026-11-30".to_string()),
                    ..CompsOptions::default()
                },
            )
            .expect("prime sold comps"),
        );
        let text = markdown::render(&data);

        assert!(text.contains("Suggested range (size-only):"));
        assert!(text.contains("the agent must review"));
        assert!(text.contains("### CMA review"));
        assert!(!text.contains("### Full CMA"));
    }

    #[test]
    fn the_cma_review_survives_a_missing_active_export() {
        let mut data = data();
        data.active_comps = None;

        let text = markdown::render(&data);

        assert!(text.contains("### CMA review"));
        assert!(!text.contains("### Full CMA"));
        assert!(!text.contains("## Full CMA"));
    }

    #[test]
    fn the_sold_table_and_stats_include_type_and_the_sold_list_ratio() {
        let mut data = data();
        data.comps = Some(
            crate::comps::analyze(
                &CsvSource::new(
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../../fixtures/comps/prime-sold.csv"),
                ),
                &CompsOptions {
                    as_of: Some("2026-11-30".to_string()),
                    ..CompsOptions::default()
                },
            )
            .expect("prime sold comps"),
        );

        let text = markdown::render(&data);

        assert!(text.contains("| Year | Lot | Type |"));
        assert!(text.contains("| Type | Source | Retrieved |"));
        assert!(text.contains("| Single Family |"));
        assert!(text.contains("| Median sold/list | 1.00 |"));

        let html = html::render(&data);
        assert!(html.contains("<th>Type</th>"));
        assert!(html.contains("<td>Single Family</td>"));
        assert!(html.contains("<td>Median sold/list</td><td>1.00</td>"));
    }

    #[test]
    fn html_has_no_script_and_keeps_the_subject() {
        let text = html::render(&data());

        assert!(!text.to_lowercase().contains("<script"));
        assert!(text.contains("999-999-10001"));
        assert!(text.contains("Zone X"));
        assert!(text.contains("<style>"));
    }

    #[test]
    fn sources_csv_has_a_header_and_at_least_eight_data_rows() {
        let text = data().sources_csv_string().expect("sources csv");
        let mut reader = csv::Reader::from_reader(text.as_bytes());
        let headers = reader.headers().expect("headers").clone();
        assert_eq!(
            headers.iter().collect::<Vec<_>>(),
            ["source", "figure", "url", "retrieved_at"]
        );
        let rows = reader.records().count();
        assert!(rows >= 8, "only {rows} source rows");
    }

    #[test]
    fn comp_source_rows_include_mean_price_and_median_dom() {
        let rows = data().source_rows();
        let comp_rows: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "MLS CSV (licensed)")
            .collect();

        assert!(
            comp_rows
                .iter()
                .any(|row| row.figure.starts_with("Mean close price "))
        );
        assert!(
            comp_rows
                .iter()
                .any(|row| row.figure.starts_with("Median days on market "))
        );
        assert!(
            comp_rows
                .iter()
                .filter(|row| {
                    row.figure.starts_with("Mean close price ")
                        || row.figure.starts_with("Median days on market ")
                })
                .all(|row| row.retrieved_at == "2026-11-30"
                    && row.url == "fixtures/comps/sample.csv")
        );
    }

    #[test]
    fn a_missing_comps_block_omits_the_section() {
        let mut data = data();
        data.comps = None;
        data.csv_path = None;
        data.gaps.push(ReportGap {
            section: "Comps".to_string(),
            message: "No MLS export supplied.".to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Comps"));
        assert!(!html.contains("<h2>Comps</h2>"));
        for text in [&markdown, &html] {
            assert!(!text.contains("Full CMA"));
            assert!(!text.contains("No MLS export supplied"));
        }
    }

    #[test]
    fn the_rentals_section_renders_the_table_and_summary() {
        let text = markdown::render(&data());

        assert!(text.contains("## Rentals"));
        assert!(
            text.contains("| Address | Rent | Beds | Baths | Sqft | Rent/sqft | Date |"),
            "missing rental table header"
        );
        assert!(
            text.contains("Count 2; median rent $2,350; range $2,200 to $2,500"),
            "missing rental summary"
        );
        assert!(text.contains("2 Sample Road"));
        assert!(text.contains("3 Sample Road"));
        assert!(text.contains("4 Sample Road"), "skipped row not named");
    }

    #[test]
    fn html_rentals_section_has_the_table_and_summary() {
        let text = html::render(&data());

        assert!(text.contains("<h2>Rentals</h2>"));
        assert!(text.contains("<th>Rent</th>"));
        assert!(text.contains("<th>Rent/sqft</th>"));
        assert!(text.contains("<th>Date</th>"));
        assert!(text.contains("$2,350"));
    }

    #[test]
    fn the_deal_sheet_rental_row_renders_and_names_absence() {
        let rows = deal_sheet_rows(&data());
        let row = rows
            .iter()
            .find(|row| row[0].starts_with("Rentals:"))
            .expect("rental deal row");
        assert_eq!(row[2], "rental CSV");
        assert_eq!(row[1], "2 rentals; median $2,350; rent/sqft $2.39");

        let mut empty = data();
        empty.rentals = None;
        let rows = deal_sheet_rows(&empty);
        assert!(!rows.iter().any(|row| row[0].starts_with("Rentals:")));
    }

    #[test]
    fn a_missing_rental_csv_omits_the_rentals_section() {
        let mut data = data();
        data.rentals = None;
        data.rentals_csv_path = None;
        data.gaps.push(ReportGap {
            section: "Rentals".to_string(),
            message: "No rental CSV was supplied. Export rental comps and pass --rentals-csv."
                .to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Rentals"));
        assert!(!html.contains("<h2>Rentals</h2>"));
        assert!(!markdown.contains("No rental CSV was supplied"));
    }

    #[test]
    fn data_json_rentals_matches_the_standalone_report() {
        let value: serde_json::Value =
            serde_json::from_str(&data().to_json_pretty().expect("json")).expect("parse");
        let expected = serde_json::to_value(rentals()).expect("rentals json");

        assert_eq!(value["rentals"], expected);
    }

    fn deed_fixture() -> Vec<crate::town::deed::DeedRow> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/town/deed.tsv");
        parse_deed_paste(&std::fs::read_to_string(path).expect("fixture")).expect("deed rows")
    }

    #[test]
    fn a_not_queried_deed_report_omits_the_section() {
        let mut data = data();
        let mut transfer = transfer();
        transfer.deed_book = Some("100".to_string());
        transfer.deed_page = Some("1".to_string());
        transfer.close_date = Some("2020-01-01".to_string());
        transfer.price = Some(200_000.0);
        data.transfers = vec![transfer];
        data.deed = Some(DeedReport::not_queried(
            "1980-01-01",
            "2026-10-07",
            "Cott RECORDhub (KILLINGTON VT)",
            "2026-11-30",
        ));

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Deed index"));
        assert!(!html.contains("<h2>Deed index</h2>"));
        assert!(!markdown.contains("Not queried"));
    }

    #[test]
    fn a_queried_deed_report_carries_the_deed_and_mortgage_rows() {
        let mut data = data();
        data.deed = Some(DeedReport::queried(
            deed_fixture(),
            "1980-01-01",
            "2026-10-07",
            "Cott RECORDhub (KILLINGTON VT)",
            "2026-11-30",
        ));

        let text = markdown::render(&data);

        assert!(text.contains("2020-01-01"));
        assert!(text.contains("100/1"));
        assert!(text.contains("TEST BUYER"));
        assert!(text.contains("100/2"));
        assert!(text.contains("MORTGAGE"));
    }

    #[test]
    fn an_unqueried_deed_adds_no_source_row() {
        let mut data = data();
        data.deed = Some(DeedReport::not_queried(
            "1980-01-01",
            "2026-10-07",
            "Cott RECORDhub (KILLINGTON VT)",
            "2026-11-30",
        ));

        assert!(
            !data
                .source_rows()
                .iter()
                .any(|row| row.source == "RECORDhub deed index (paste)")
        );
        let csv = data.sources_csv_string().expect("sources csv");
        assert!(!csv.contains("RECORDhub deed index"));
        assert!(!csv.contains("Deed index not queried"));
        assert!(!markdown::render(&data).contains("Deed index not queried"));
    }

    #[test]
    fn a_queried_deed_adds_its_source_row() {
        let mut data = data();
        data.deed = Some(DeedReport::queried(
            deed_fixture(),
            "1980-01-01",
            "2026-10-07",
            "Cott RECORDhub (KILLINGTON VT)",
            "2026-11-30",
        ));

        let rows = data.source_rows();
        let deed_rows: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "RECORDhub deed index (paste)")
            .collect();

        assert_eq!(deed_rows.len(), 1);
        assert_eq!(
            deed_rows[0].figure,
            "Deed index rows 2; coverage 1980-01-01 to 2026-10-07"
        );
    }

    fn empty_transfers(deed: Option<DeedReport>) -> ReportData {
        let mut data = data();
        data.transfers.clear();
        data.transfers_retrieved_at = Some("2026-11-30".to_string());
        data.deed = deed;
        data
    }

    #[test]
    fn an_unqueried_deed_does_not_claim_the_parcel_has_no_transfers() {
        let not_queried = DeedReport::not_queried(
            "1980-01-01",
            "2026-10-07",
            "Cott RECORDhub (KILLINGTON VT)",
            "2026-11-30",
        );
        for deed in [None, Some(not_queried)] {
            let data = empty_transfers(deed);
            let markdown = markdown::render(&data);
            let html = html::render(&data);

            assert!(markdown.contains(
                "VCGI's transfer layer returned no rows for this SPAN. The town deed index was not queried."
            ));
            assert!(!markdown.contains("No recorded transfers were found"));
            assert!(
                html.contains("transfer layer returned no rows for this SPAN. The town deed index was not queried.")
            );
            assert!(!html.contains("No recorded transfers were found"));
        }
    }

    #[test]
    fn a_queried_empty_deed_says_the_queried_sources_had_nothing() {
        let data = empty_transfers(Some(DeedReport::queried(
            Vec::new(),
            "1980-01-01",
            "2026-10-07",
            "Cott RECORDhub (KILLINGTON VT)",
            "2026-11-30",
        )));
        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("No recorded transfers were found in the queried sources."));
        assert!(!markdown.contains("town deed index was not queried"));
        assert!(html.contains("No recorded transfers were found in the queried sources."));
        assert!(!html.contains("town deed index was not queried"));
    }

    fn flood_section(report: &str) -> &str {
        let Some(start) = report.find("## Flood") else {
            return "";
        };
        let rest = &report[start..];
        let end = rest[8..]
            .find("\n## ")
            .map(|offset| offset + 8)
            .unwrap_or(rest.len());
        &rest[..end]
    }

    fn html_flood_section(report: &str) -> &str {
        const HEAD: &str = "<h2>Flood</h2>";
        let Some(start) = report.find(HEAD) else {
            return "";
        };
        let after = start + HEAD.len();
        let end = report[after..]
            .find("<h2>")
            .map(|offset| after + offset)
            .unwrap_or(report.len());
        &report[start..end]
    }

    #[test]
    fn the_flood_table_omits_an_absent_base_flood_elevation() {
        let markdown = markdown::render(&data());
        let html = html::render(&data());

        let flood = flood_section(&markdown);
        assert!(flood.contains("Zone X"), "the flood table lost its zone");
        assert!(!flood.contains("Base flood elevation"));
        assert!(!flood.contains("not reported"));

        let flood = html_flood_section(&html);
        assert!(flood.contains("Zone X"));
        assert!(!flood.contains("<td>Base flood elevation</td>"));
        assert!(!flood.contains("not reported"));
    }

    #[test]
    fn a_flood_report_with_no_values_omits_the_section() {
        let mut data = data();
        if let Some(flood) = data.flood.as_mut() {
            flood.zone = None;
            flood.subtype = None;
            flood.sfha = None;
            flood.base_flood_elevation = None;
        }

        assert!(!markdown::render(&data).contains("## Flood"));
        assert!(!html::render(&data).contains("<h2>Flood</h2>"));
    }

    fn town_record() -> crate::town::TownRecord {
        crate::town::TownRecord {
            town: "KILLINGTON".to_string(),
            current: crate::town::grand_list::GrandListRow {
                year: 2026,
                owner: "SAMPLE OWNER ONE".to_string(),
                address: "1 TEST ROAD".to_string(),
                parcel_no: "99-001".to_string(),
                span_suffix: "10001".to_string(),
                acres: Some(1.0),
                assessed: Some(250_000),
                homestead: Some(250_000),
                cat: None,
                total_tax: None,
                source_url: String::new(),
                retrieved_at: String::new(),
            },
            prior: None,
            homestead_declared: None,
            rates: crate::town::tax::TaxRates {
                fy: 2027,
                resident: 1.0,
                nonresident: 0.9,
                resident_edu: None,
                resident_muni: None,
                nonresident_edu: None,
                nonresident_muni: None,
                source_url: String::new(),
            },
            class: "nonresident".to_string(),
            resident_estimate: Some(2_500.0),
            nonresident_estimate: Some(2_250.0),
            prior_tax: None,
            tax_delta_pct: None,
            assessed_delta_pct: None,
            conflicts: Vec::new(),
            sources: Vec::new(),
        }
    }

    #[test]
    fn a_missing_town_record_omits_the_section() {
        let mut data = data();
        data.gaps.push(ReportGap {
            section: "Town assessment and tax".to_string(),
            message: "No town adapter is configured for EXAMPLE.".to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Town assessment and tax"));
        assert!(!html.contains("<h2>Town assessment and tax</h2>"));
        assert!(!markdown.contains("No town adapter is configured for EXAMPLE."));
    }

    #[test]
    fn a_failed_town_fetch_omits_the_section() {
        let mut data = data();
        data.gaps.push(ReportGap {
            section: "Town assessment and tax".to_string(),
            message: "HTTP 500 from https://example.test/listers".to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Town assessment and tax"));
        assert!(!html.contains("<h2>Town assessment and tax</h2>"));
        assert!(!markdown.contains("HTTP 500 from https://example.test/listers"));
    }

    #[test]
    fn tax_rows_name_the_fiscal_year() {
        let mut data = data();
        data.town = Some(town_record());

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        for text in [&markdown, &html] {
            assert!(
                text.contains("FY2027 rate, resident"),
                "missing resident label"
            );
            assert!(
                text.contains("FY2027 rate, non-resident"),
                "missing non-resident label"
            );
        }
    }

    #[test]
    fn a_report_without_a_deed_paste_omits_the_deed_section() {
        let mut data = data();
        data.deed = None;
        data.deed_paste = None;

        let markdown = markdown::render(&data);

        assert!(!markdown.contains("## Deed index"));
        assert!(!html::render(&data).contains("<h2>Deed index</h2>"));
    }

    #[test]
    fn an_unreadable_deed_paste_omits_the_deed_section() {
        let mut data = data();
        data.deed = None;
        data.deed_paste = Some("deed.tsv".to_string());

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Deed index"));
        assert!(!html.contains("<h2>Deed index</h2>"));
        assert!(!markdown.contains("The deed paste could not be read."));
    }

    #[test]
    fn mean_close_price_keeps_a_thousands_separator() {
        let text = markdown::render(&data());

        assert!(
            text.contains("$333,333.33"),
            "mean close price lost its commas"
        );
    }

    #[test]
    fn the_report_omits_the_offline_checklist_but_the_command_still_runs() {
        let markdown = markdown::render(&data());
        let html = html::render(&data());

        assert!(!markdown.contains("Data not on the net"));
        assert!(!html.contains("Data not on the net"));
        assert!(!html.contains("<li value="));

        let offline = crate::offline::offline_report("1 Test Road, Killington, VT 05751")
            .expect("standalone offline report");
        assert_eq!(offline.items.len(), 15);
    }

    #[test]
    fn local_worksheet_rows_carry_the_worksheet_date() {
        let rows = data().source_rows();
        let build: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "build-cost worksheet")
            .collect();

        assert!(!build.is_empty());
        assert!(build.iter().all(|row| row.retrieved_at == WORKSHEET_DATE));
    }

    #[test]
    fn json_carries_every_block_plus_sources_and_gaps() {
        let mut data = data();
        data.gaps.push(ReportGap {
            section: "Market".to_string(),
            message: "no ZIP".to_string(),
        });
        let value: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");

        for key in [
            "address",
            "zip",
            "parcel",
            "transfers",
            "deed",
            "offline_notes",
            "comps",
            "active_comps",
            "rentals",
            "market",
            "build",
            "flood",
            "gaps",
            "sources",
        ] {
            assert!(value.get(key).is_some(), "missing {key}");
        }
        assert_eq!(value["parcel"]["span"], "999-999-10001");
        assert!(value["sources"].as_array().expect("sources").len() >= 8);
    }

    #[test]
    fn the_report_carries_no_protected_class_fields() {
        let text = markdown::render(&data()).to_lowercase();

        for word in ["race", "ethnic", "religion", "familial", "disability"] {
            assert!(!text.contains(word), "found {word}");
        }
    }

    #[test]
    fn the_skill_frontmatter_has_only_name_and_description() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.agents/skills/listing-intel/SKILL.md");
        let text = std::fs::read_to_string(path).expect("skill file");
        let rest = text.strip_prefix("---\n").expect("frontmatter opens");
        let frontmatter = rest.split("\n---").next().expect("frontmatter closes");
        let keys: Vec<&str> = frontmatter
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter(|line| !line.starts_with(' ') && !line.starts_with('\t'))
            .filter_map(|line| line.split_once(':').map(|(key, _)| key.trim()))
            .collect();

        assert_eq!(keys.first().copied(), Some("name"));
        assert_eq!(keys.get(1).copied(), Some("description"));
        assert!(keys[2..].iter().all(|key| *key == "metadata"));
        assert!(!text.contains("/Users/"));
    }

    fn report_temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-report-test-{}-{test}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_deal_sheet_is_the_first_section() {
        let text = markdown::render(&data());
        let deal = text.find("## Deal sheet").expect("deal sheet");
        let subject = text.find("## Subject").expect("subject");

        assert!(deal < subject, "the deal sheet is not first");
        assert!(
            !text[..deal].contains("## "),
            "a section precedes the deal sheet"
        );
        assert!(text.contains("| Item | Value | Source |"));
    }

    #[test]
    fn the_deal_sheet_keeps_only_rows_with_known_values() {
        let rows = deal_sheet_rows(&data());

        assert!(rows.iter().all(|row| row.len() == 3));
        assert!(
            rows.iter().all(|row| !row[1].contains(NOT_IN_PACK)),
            "a deal sheet row printed the sentinel"
        );
        assert!(rows.iter().any(|row| row[0].starts_with("Address")));
        // VCGI carries the current value when no record supplied one.
        let assessed = rows
            .iter()
            .find(|row| row[0].starts_with("Assessed"))
            .expect("assessed row");
        assert_eq!(assessed[0], "Assessed value");
        assert_eq!(assessed[1], "current $250,000");
        assert_eq!(assessed[2], "VCGI");
        assert!(!rows.iter().any(|row| row[0].starts_with("Permits")));
    }

    /// The Burlington case: a city record the caller read, with no live town
    /// adapter. Every figure in the deal sheet comes from a stated source.
    fn town_record_data() -> ReportData {
        let mut data = data();
        data.address = "1 Test Road, Burlington, VT 05401".to_string();
        data.parcel = Some(Parcel {
            span: "999-999-10003".to_string(),
            parcid: Some("024-3-142-000".to_string()),
            town: "BURLINGTON".to_string(),
            address: "1 TEST ROAD".to_string(),
            owner: Some("SAMPLE OWNER ONE".to_string()),
            homestead_declared: None,
            acres: Some(0.15),
            land_value: Some(60_000),
            improvement_value: Some(273_000),
            total_value: Some(333_000),
            gl_year: Some(2025),
            vcgi_gl_year: None,
        });
        data.town = None;
        data.assessor = None;
        data.records_facts = None;
        data.transfers.clear();
        data.transfers_retrieved_at = None;
        data.requested_sqft = Some(1488);
        data.requested_year = Some(1985);
        data.requested_beds = Some(4.0);
        data.requested_baths = Some(2.0);
        data.requested_tax = Some(8_188.0);
        data.requested_last_sale_date = Some("2012-07-02".to_string());
        data.requested_last_sale_price = Some(295_000);
        data.requested_book = Some("1180".to_string());
        data.requested_page = Some("272".to_string());
        data.town_record_url =
            Some("https://property.burlingtonvt.gov/parcel/024-3-142-000".to_string());
        data.town_record_label = "town record".to_string();
        data.requested_deed_date = Some("2012-07-02".to_string());
        data.requested_deed_book = Some("1180".to_string());
        data.requested_deed_page = Some("272".to_string());
        data
    }

    fn brattleboro_data() -> ReportData {
        let mut data = data();
        data.address = "1 Test Hill, Brattleboro, VT 05301".to_string();
        data.town_name = Some("BRATTLEBORO".to_string());
        let parcel = data.parcel.as_mut().expect("parcel");
        parcel.town = "BRATTLEBORO".to_string();
        parcel.address = "1 TEST HILL".to_string();
        parcel.span = "999-000-10001".to_string();
        parcel.parcid = Some("99900010001.000".to_string());
        parcel.owner = Some("SAMPLE OWNER".to_string());
        // No saved records: every registry link prints in the blip.
        data.records = None;
        data
    }

    #[test]
    fn the_town_record_fills_the_deal_sheet_without_contradiction() {
        let data = town_record_data();
        let rows = deal_sheet_rows(&data);
        let row = |prefix: &str| {
            rows.iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))
        };

        let assessed = row("Assessed");
        assert_eq!(assessed[0], "Assessed value");
        assert_eq!(assessed[1], "current $333,000");
        assert_eq!(assessed[2], "VCGI");

        let building = row("Building");
        assert_eq!(building[1], "4 beds; 2 baths; 1488 sqft; built 1985");
        assert_eq!(building[2], "listing");

        let tax = row("Annual tax");
        assert_eq!(tax[0], "Annual tax");
        assert_eq!(tax[1], "$8,188");
        assert_eq!(tax[2], "town record");

        let sale = row("Last sale");
        assert_eq!(sale[1], "2012-07-02; $295,000; deed 1180/272");
        assert_eq!(sale[2], "town record");

        let deed = row("Current deed");
        assert_eq!(deed[0], "Current deed: date, book/page");
        assert_eq!(deed[1], "2012-07-02; 1180/272");
        assert_eq!(deed[2], "town record");

        let markdown = markdown::render(&data);
        assert!(markdown.contains("| Annual tax | $8,188 | town record |"));
        assert!(
            markdown
                .contains("| Current deed: date, book/page | 2012-07-02; 1180/272 | town record |")
        );
        assert!(markdown.contains("| Building: beds, baths, living area, year built | 4 beds; 2 baths; 1488 sqft; built 1985 | listing |"));
    }

    #[test]
    fn a_homestead_declared_town_quotes_the_homestead_rate_in_the_row_and_basis() {
        let mut data = data();
        let mut town = town_record();
        town.homestead_declared = Some(true);
        town.class = "resident".to_string();
        town.rates.resident = 1.65;
        town.rates.nonresident = 1.40;
        town.resident_estimate = Some(5_494.50);
        town.nonresident_estimate = Some(4_662.00);
        town.prior_tax = Some(4_000.0);
        data.town = Some(town);
        data.requested_tax_basis = Some(
            "homestead $333,000 at 1.6500; nonhomestead at 1.4000; benefit charges none"
                .to_string(),
        );

        let rows = deal_sheet_rows(&data);
        let tax = rows
            .iter()
            .find(|row| row[0].starts_with("Annual tax"))
            .expect("tax row");
        assert!(
            tax[1].contains("resident estimate $5,494.50 at rate 1.6500"),
            "tax row: {}",
            tax[1]
        );
        assert!(
            !tax[1].contains("1.4000"),
            "the tax row quoted the nonresident rate"
        );

        let markdown = markdown::render(&data);
        assert!(markdown.contains("Tax basis: homestead $333,000 at 1.6500"));
        assert!(markdown.contains("Class used (HSDECL)"));
        assert!(markdown.contains("resident (HSDECL=Y)"));
    }

    #[test]
    fn a_newer_transfer_keeps_the_deal_sale_row_on_the_vcgi_layer() {
        let mut data = town_record_data();
        data.transfers = vec![transfer()];
        data.transfers_retrieved_at = Some("2026-11-30".to_string());

        let rows = deal_sheet_rows(&data);
        let sale = rows
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("sale row");
        assert_eq!(sale[1], "2020-01-01; $200,000; deed 100/1");
        assert_eq!(sale[2], "VCGI");
    }

    #[test]
    fn a_zero_exempt_transfer_is_the_current_deed_not_the_last_sale() {
        let mut data = town_record_data();
        data.requested_last_sale_date = None;
        data.requested_last_sale_price = None;
        data.requested_book = None;
        data.requested_page = None;
        data.requested_deed_date = None;
        data.requested_deed_book = None;
        data.requested_deed_page = None;
        data.transfers = fixture_transfers("sale_and_transfer.json");
        data.transfers_retrieved_at = Some("2026-11-30".to_string());

        let rows = deal_sheet_rows(&data);
        let row = |prefix: &str| {
            rows.iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))
        };

        // The 2022 $0 exemption-19 transfer is the current deed; the 2015
        // consideration transfer is the last sale.
        let sale = row("Last sale");
        assert_eq!(sale[1], "2015-04-10; $318,000; deed 321/77");
        assert_eq!(sale[2], "VCGI");

        let deed = row("Current deed");
        assert_eq!(deed[1], "2022-09-15; 402/9; exemption 19");
        assert_eq!(deed[2], "VCGI");

        // Sale history keeps both rows, with each exemption shown.
        let markdown = markdown::render(&data);
        assert!(markdown.contains("| 2015-04-10 | $318,000 | 321/77 | 00 | VCGI transfers |"));
        assert!(markdown.contains("| 2022-09-15 | $0 | 402/9 | 19 | VCGI transfers |"));
    }

    #[test]
    fn a_lone_exempt_transfer_is_never_labelled_last_sale() {
        let mut data = town_record_data();
        data.requested_last_sale_date = None;
        data.requested_last_sale_price = None;
        data.requested_book = None;
        data.requested_page = None;
        data.requested_deed_date = None;
        data.requested_deed_book = None;
        data.requested_deed_page = None;
        data.transfers = fixture_transfers("sale_and_transfer.json")
            .into_iter()
            .filter(|transfer| transfer.exemption.as_deref() == Some("19"))
            .collect();

        let rows = deal_sheet_rows(&data);
        assert!(
            rows.iter().all(|row| !row[0].starts_with("Last sale")),
            "a $0 exempt transfer became the last sale"
        );
        let deed = rows
            .iter()
            .find(|row| row[0].starts_with("Current deed"))
            .expect("current deed row");
        assert_eq!(deed[1], "2022-09-15; 402/9; exemption 19");
    }

    #[test]
    fn a_zero_manual_last_sale_loses_to_the_consideration_transfer() {
        let mut data = town_record_data();
        data.requested_last_sale_date = Some("2022-09-15".to_string());
        data.requested_last_sale_price = Some(0);
        data.requested_book = Some("402".to_string());
        data.requested_page = Some("9".to_string());
        data.requested_deed_date = None;
        data.requested_deed_book = None;
        data.requested_deed_page = None;
        data.transfers = fixture_transfers("sale_and_transfer.json");
        data.transfers_retrieved_at = Some("2026-11-30".to_string());

        let rows = deal_sheet_rows(&data);
        let sale = rows
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("sale row");
        assert_eq!(sale[1], "2015-04-10; $318,000; deed 321/77");
        assert_eq!(sale[2], "VCGI");
        assert!(
            !sale[1].contains("402"),
            "a $0 transfer's deed leaked into the last sale"
        );
    }

    /// The Killington rerun shape: a manual 2014 consideration sale read from
    /// the PTT archive beside VCGI's 2021 $0 exemption-19 transfer.
    fn killington_rerun_data() -> ReportData {
        let mut data = town_record_data();
        data.generated_at = "2026-12-03".to_string();
        data.requested_last_sale_date = Some("2014-06-12".to_string());
        data.requested_last_sale_price = Some(245_000);
        data.requested_book = Some("211".to_string());
        data.requested_page = Some("45".to_string());
        data.sale_source_label = Some("PTT archive".to_string());
        data.sale_source_url = Some("https://example.test/ptt/2014".to_string());
        data.deed_source_label = Some("VCGI transfers".to_string());
        data.deed_source_url = Some("https://example.test/vcgi/transfers".to_string());
        data.requested_deed_date = None;
        data.requested_deed_book = None;
        data.requested_deed_page = None;

        let mut exempt = transfer();
        exempt.close_date = Some("2021-10-15".to_string());
        exempt.price = Some(0.0);
        exempt.deed_book = Some("371".to_string());
        exempt.deed_page = Some("386".to_string());
        exempt.exemption = Some("19".to_string());
        exempt.source = "vcgi".to_string();
        data.transfers = vec![exempt];
        data.transfers_retrieved_at = Some("2026-12-02".to_string());
        data
    }

    fn sale_history_section(report: &str) -> &str {
        const HEAD: &str = "## Sale history";
        let start = report.find(HEAD).expect("sale history section");
        let rest = &report[start..];
        let end = rest[HEAD.len()..]
            .find("\n## ")
            .map(|offset| offset + HEAD.len())
            .unwrap_or(rest.len());
        &rest[..end]
    }

    #[test]
    fn the_build_last_sale_uses_the_consideration_sale_not_the_zero_transfer() {
        let mut data = killington_rerun_data();
        data.requested_sqft = Some(2190);
        data.build = None;
        data.comps = None;
        data.assessor = None;

        let (rows, present) = existing_building(&data);
        assert!(present);
        let row = rows
            .iter()
            .find(|row| row[0] == "Last sale $/sqft")
            .expect("build last sale row");
        assert_eq!(row[1], "$111.87");
        assert_eq!(row[2], "PTT archive");

        let markdown = markdown::render(&data);
        assert!(markdown.contains("| Last sale $/sqft | $111.87 | PTT archive |"));
        assert!(!build_section(&markdown).contains("$0"));
    }

    #[test]
    fn a_zero_exempt_transfer_never_drives_the_build_per_sqft() {
        let mut data = killington_rerun_data();
        data.requested_last_sale_date = None;
        data.requested_last_sale_price = None;
        data.requested_book = None;
        data.requested_page = None;
        data.requested_sqft = Some(2190);
        data.build = None;
        data.comps = None;
        data.assessor = None;

        let (rows, present) = existing_building(&data);
        assert!(present);
        assert!(
            rows.iter().all(|row| row[0] != "Last sale $/sqft"),
            "the 2021 $0 transfer supplied a build $/sqft"
        );
    }

    #[test]
    fn sale_history_prints_the_manual_sale_as_its_own_row() {
        let data = killington_rerun_data();
        let markdown = markdown::render(&data);
        let section = sale_history_section(&markdown);

        assert!(section.contains(
            "| 2014-06-12 | $245,000 | 211/45 | not reported | PTT archive | 2026-12-03 |"
        ));
        assert!(
            section.contains("| 2021-10-15 | $0 | 371/386 | 19 | VCGI transfers | 2026-12-02 |")
        );
        let transfer_row = section.find("2021-10-15").expect("transfer row");
        let manual_row = section.find("2014-06-12").expect("manual row");
        assert!(transfer_row < manual_row, "the newer transfer sorts first");

        let rows = deal_sheet_rows(&data);
        let sale = rows
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("deal sheet sale row");
        assert_eq!(sale[1], "2014-06-12; $245,000; deed 211/45");
        assert_eq!(sale[2], "PTT archive; VCGI transfers");
        let deed = rows
            .iter()
            .find(|row| row[0].starts_with("Current deed"))
            .expect("deal sheet deed row");
        assert_eq!(deed[1], "2021-10-15; 371/386; exemption 19");
        assert_eq!(deed[2], "VCGI");

        let html = html::render(&data);
        assert!(html.contains("<td>PTT archive</td>"));
        assert!(html.contains("<td>VCGI transfers</td>"));
        assert!(html.contains("<td>2026-12-03</td>"));
        assert!(html.contains("<td>2026-12-02</td>"));
    }

    #[test]
    fn a_lone_manual_sale_keeps_the_one_record_prose() {
        let mut data = killington_rerun_data();
        data.transfers.clear();
        data.transfers_retrieved_at = None;

        let markdown = markdown::render(&data);
        let section = sale_history_section(&markdown);
        assert!(section.contains("PTT archive: 2014-06-12, $245,000"));
        assert!(
            section.contains("VCGI's transfer layer returned no rows"),
            "the empty transfer note is gone"
        );
        assert!(!section.contains("| Close date |"));
    }

    #[test]
    fn a_town_record_sale_newer_than_the_transfer_layer_wins_the_row() {
        let mut data = town_record_data();
        data.requested_last_sale_date = Some("2024-05-01".to_string());
        data.requested_last_sale_price = Some(420_000);
        data.transfers = vec![transfer()];
        data.transfers_retrieved_at = Some("2026-11-30".to_string());

        let rows = deal_sheet_rows(&data);
        let sale = rows
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("sale row");
        assert_eq!(sale[1], "2024-05-01; $420,000; deed 1180/272");
        assert_eq!(sale[2], "town record");
    }

    #[test]
    fn the_town_record_earns_one_sources_row_and_uses_the_given_label() {
        let mut data = town_record_data();
        data.town_record_label = "City assessor record".to_string();

        let rows = data.town_record_source_rows();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.source, "City assessor record");
        assert_eq!(
            row.figure,
            "Tax $8,188; last sale 2012-07-02 $295,000; current deed 2012-07-02 1180/272"
        );
        assert_eq!(
            row.url,
            "https://property.burlingtonvt.gov/parcel/024-3-142-000"
        );
        assert_eq!(row.retrieved_at, "2026-11-30");

        let csv = data.sources_csv_string().expect("sources csv");
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let record = reader
            .records()
            .map(|row| row.expect("row"))
            .find(|row| &row[0] == "City assessor record")
            .expect("town record row");
        assert_eq!(
            &record[1],
            "Tax $8,188; last sale 2012-07-02 $295,000; current deed 2012-07-02 1180/272"
        );
        assert_eq!(
            &record[2],
            "https://property.burlingtonvt.gov/parcel/024-3-142-000"
        );
        assert_eq!(&record[3], "2026-11-30");

        data.town_record_url = None;
        assert!(data.town_record_source_rows().is_empty());
        assert!(
            !data
                .sources_csv_string()
                .expect("csv")
                .contains("City assessor record")
        );
    }

    #[test]
    fn an_empty_town_record_url_adds_no_row() {
        let mut data = town_record_data();
        data.town_record_url = Some("   ".to_string());

        assert!(data.town_record_source_rows().is_empty());
    }

    #[test]
    fn the_records_blip_links_brattleboros_own_records() {
        let data = brattleboro_data();
        let markdown = markdown::render(&data);

        for line in [
            "- Assessor: [Town assessor](https://brattleboro.gov/assessors-listers).",
            "- Property cards: [AxisGIS property cards](https://www.axisgis.com/BrattleboroVT/).",
            "- Grand list: [2026 As Billed grand list](https://drive.google.com/file/d/1OwqdHxZ8PyQJfJ5UCFkS-OxWEEy3veHE/view).",
            "- Deed: [Town clerk land records](https://brattleboro.gov/land-records).",
            "- Permits, zoning, CO: [Planning and ZBA](https://brattleboro.gov/planning-services).",
            "- Tax: [Town office](https://brattleboro.gov/tax-rates-and-tax-bills).",
        ] {
            assert!(markdown.contains(line), "missing {line}\n{markdown}");
        }
        assert!(!markdown.contains("town lister"));
        assert!(!markdown.contains("VGSI"));

        let html = html::render(&data);
        assert!(html.contains("https://brattleboro.gov/assessors-listers"));
        assert!(html.contains("https://www.axisgis.com/BrattleboroVT/"));
        assert!(html.contains("https://brattleboro.gov/land-records"));
        assert!(html.contains("https://brattleboro.gov/planning-services"));
        assert!(html.contains("https://brattleboro.gov/tax-rates-and-tax-bills"));
        assert!(!html.contains("town lister"));
        assert!(!html.contains("VGSI"));
    }

    #[test]
    fn the_grand_list_row_carries_the_assessed_owner_and_year() {
        let mut data = brattleboro_data();
        let grand_list = "https://records.example.test/brattleboro-2026-gl";
        data.town_record_url = Some(grand_list.to_string());
        data.town_record_label = "2026 As Billed grand list".to_string();
        data.requested_assessed = Some(123_456);
        data.requested_owner = Some("SAMPLE OWNER".to_string());

        let rows = data.town_record_source_rows();
        let row = rows
            .iter()
            .find(|row| row.url == grand_list)
            .expect("grand list row");
        assert_eq!(row.source, "2026 As Billed grand list");
        assert_eq!(
            row.figure,
            "Assessed $123,456; owner SAMPLE OWNER; grand list year 2026"
        );

        let sheet = deal_sheet_rows(&data);
        let assessed = sheet
            .iter()
            .find(|row| row[0].starts_with("Assessed"))
            .expect("assessed row");
        assert!(assessed[1].starts_with("current $123,456"));
        assert_eq!(
            assessed[2], "2026 As Billed grand list",
            "the assessed value must cite the grand list"
        );
        let sale = sheet
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("sale row");
        assert_eq!(sale[2], "VCGI");
        let deed = sheet
            .iter()
            .find(|row| row[0].starts_with("Current deed"))
            .expect("deed row");
        assert_eq!(deed[2], "VCGI");

        let csv = data.sources_csv_string().expect("sources csv");
        assert_eq!(csv.matches("2026 As Billed grand list").count(), 1);
        assert!(csv.contains("Assessed $123,456"));
    }

    #[test]
    fn the_assessed_value_does_not_relabel_the_sale_or_deed() {
        let mut data = brattleboro_data();
        data.town_record_url = Some("https://records.example.test/brattleboro-2026-gl".to_string());
        data.town_record_label = "2026 As Billed grand list".to_string();
        data.requested_assessed = Some(123_456);
        data.requested_last_sale_date = Some("2022-09-09".to_string());
        data.requested_last_sale_price = Some(382_000);
        data.requested_book = Some("486".to_string());
        data.requested_page = Some("817".to_string());
        data.requested_deed_date = Some("2022-09-09".to_string());
        data.requested_deed_book = Some("486".to_string());
        data.requested_deed_page = Some("817".to_string());
        data.sale_source_label = Some("Test transfer layer".to_string());
        data.sale_source_url = Some("https://records.example.test/transfers".to_string());
        data.deed_source_label = Some("Town clerk deed".to_string());
        data.deed_source_url = Some("https://records.example.test/deed".to_string());

        let sheet = deal_sheet_rows(&data);
        let row = |prefix: &str| {
            sheet
                .iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))
        };
        assert_eq!(row("Last sale")[2], "Test transfer layer; Town clerk deed");
        assert_eq!(row("Current deed")[2], "Town clerk deed");

        // Without a per-fact page the grand list never claims the sale or the
        // deed; their own label is `requested`.
        data.sale_source_label = None;
        data.sale_source_url = None;
        data.deed_source_label = None;
        data.deed_source_url = None;
        let sheet = deal_sheet_rows(&data);
        let row = |prefix: &str| {
            sheet
                .iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))
        };
        assert_eq!(row("Last sale")[2], "requested");
        assert_eq!(row("Current deed")[2], "requested");
        assert!(
            !row("Last sale")[2].contains("grand list")
                && !row("Current deed")[2].contains("grand list"),
            "the grand-list page relabelled a sale or deed row"
        );

        let sources = data.town_record_source_rows();
        assert!(!sources.iter().any(|row| row.figure.contains("last sale")));
        assert!(
            !sources
                .iter()
                .any(|row| row.figure.contains("current deed"))
        );
    }

    #[test]
    fn the_registry_year_overrides_the_vcgi_year_in_the_subject_table() {
        let mut data = brattleboro_data();
        data.parcel.as_mut().unwrap().gl_year = Some(2025);

        let markdown = markdown::render(&data);
        assert!(
            markdown.contains("| Grand list year | 2026 | Brattleboro grand list |"),
            "the Subject table keeps the VCGI year: {markdown}"
        );
        assert!(!markdown.contains("| Grand list year | 2025 |"));

        let html = html::render(&data);
        assert!(
            html.contains("<td>Grand list year</td><td>2026</td><td>Brattleboro grand list</td>")
        );

        let rows = data.source_rows();
        assert!(
            rows.iter()
                .any(|row| row.source == "VCGI parcels" && row.figure == "Grand list year 2025"),
            "the VCGI row lost its raw year"
        );
        assert!(
            !rows
                .iter()
                .any(|row| row.source == "VCGI parcels" && row.figure == "Grand list year 2026"),
            "the VCGI row carries the town's year"
        );
        assert!(
            rows.iter().any(|row| row.source == "Brattleboro grand list"
                && row.figure == "Grand list year 2026")
        );

        let json: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");
        assert_eq!(json["parcel"]["gl_year"], 2026);
        assert_eq!(json["parcel"]["vcgi_gl_year"], 2025);
    }

    #[test]
    fn a_cama_note_alone_opens_the_brattleboro_card_section() {
        let mut data = brattleboro_data();
        data.cama.note =
            Some("AxisGIS property card: session unreadable; the card was not read.".to_string());

        let markdown = markdown::render(&data);
        assert!(markdown.contains("## Assessor card (CAMA)"));
        assert!(markdown.contains("session unreadable"));
        assert!(markdown.contains("| Card | https://www.axisgis.com/BrattleboroVT/ |"));

        let html = html::render(&data);
        assert!(html.contains("<h2>Assessor card (CAMA)</h2>"));
        assert!(html.contains("session unreadable"));
        assert!(html.contains("https://www.axisgis.com/BrattleboroVT/"));

        let csv = data.sources_csv_string().expect("sources csv");
        assert_eq!(csv.matches("Property record card (CAMA)").count(), 1);
        assert!(csv.contains("https://www.axisgis.com/BrattleboroVT/"));
    }

    #[test]
    fn each_fact_uses_its_own_page_and_label_in_the_deal_sheet() {
        let mut data = town_record_data();
        data.tax_source_label = Some("City rate card".to_string());
        data.tax_source_url = Some("https://example.test/rate-card".to_string());
        data.sale_source_label = Some("City sales report".to_string());
        data.sale_source_url = Some("https://example.test/sales".to_string());
        data.deed_source_label = Some("VCGI transfers".to_string());
        data.deed_source_url = Some("https://example.test/transfers".to_string());

        let rows = deal_sheet_rows(&data);
        let source = |prefix: &str| {
            rows.iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))[2]
                .clone()
        };

        assert_eq!(source("Annual tax"), "City rate card");
        assert_eq!(source("Last sale"), "City sales report; VCGI transfers");
        assert_eq!(source("Current deed"), "VCGI transfers");
    }

    #[test]
    fn the_tax_rate_page_is_the_tax_source_not_the_grand_list_page() {
        let mut data = data();
        let mut town = town_record();
        town.prior_tax = Some(4_000.0);
        let mut prior = town.current.clone();
        prior.year = 2025;
        prior.assessed = Some(200_000);
        town.prior = Some(prior);
        town.assessed_delta_pct = Some(25.0);
        data.town = Some(town);
        data.tax_source_label = Some("Killington tax rates".to_string());
        data.tax_source_url = Some("https://example.test/tax-rates".to_string());
        data.town_record_url = Some("https://example.test/grand-list".to_string());
        data.town_record_label = "Killington grand list 2026".to_string();

        let rows = deal_sheet_rows(&data);
        let source = |prefix: &str| {
            rows.iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))[2]
                .clone()
        };
        assert_eq!(source("Annual tax"), "Killington tax rates");
        assert_eq!(source("Assessed"), "town grand list");
        assert_ne!(source("Annual tax"), source("Assessed"));

        // The rate page carries the tax figure; the grand-list page carries
        // the sale and deed facts, not the tax.
        let mut record = town_record_data();
        record.town_record_label = "Killington grand list 2026".to_string();
        record.town_record_url = Some("https://example.test/grand-list".to_string());
        record.tax_source_label = Some("Killington tax rates".to_string());
        record.tax_source_url = Some("https://example.test/tax-rates".to_string());

        let sources = record.town_record_source_rows();
        let tax = sources
            .iter()
            .find(|row| row.source == "Killington tax rates")
            .expect("tax source row");
        assert_eq!(tax.figure, "Tax $8,188");
        assert_eq!(tax.url, "https://example.test/tax-rates");
        let grand = sources
            .iter()
            .find(|row| row.url == "https://example.test/grand-list")
            .expect("grand list row");
        assert!(!grand.figure.contains("Tax"));
    }

    #[test]
    fn the_last_sale_row_names_the_sale_and_the_deed_document() {
        let mut data = town_record_data();
        data.sale_source_label = Some("City Property Sales report".to_string());
        data.sale_source_url = Some("https://example.test/sales".to_string());
        data.deed_source_label = Some("VCGI transfers".to_string());
        data.deed_source_url = Some("https://example.test/transfers".to_string());

        let rows = deal_sheet_rows(&data);
        let sale = rows
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("sale row");

        assert_eq!(sale[1], "2012-07-02; $295,000; deed 1180/272");
        assert_eq!(sale[2], "City Property Sales report; VCGI transfers");

        let markdown = markdown::render(&data);
        assert!(markdown.contains(
            "| Last sale: date, price, deed book/page | 2012-07-02; $295,000; deed 1180/272 | City Property Sales report; VCGI transfers |"
        ));

        // The sales-report row still carries only the sale facts.
        let rows = data.town_record_source_rows();
        let sales = rows
            .iter()
            .find(|row| row.source == "City Property Sales report")
            .expect("sales row");
        assert_eq!(sales.figure, "last sale 2012-07-02 $295,000");
        assert_eq!(sales.url, "https://example.test/sales");
    }

    #[test]
    fn a_last_sale_row_with_one_document_names_it_once() {
        let mut data = town_record_data();
        data.sale_source_label = Some("City Property Sales report".to_string());
        data.sale_source_url = Some("https://example.test/sales".to_string());
        data.deed_source_label = Some("City Property Sales report".to_string());
        data.deed_source_url = Some("https://example.test/sales".to_string());

        let rows = deal_sheet_rows(&data);
        let sale = rows
            .iter()
            .find(|row| row[0].starts_with("Last sale"))
            .expect("sale row");

        assert_eq!(sale[1], "2012-07-02; $295,000; deed 1180/272");
        assert_eq!(sale[2], "City Property Sales report");
    }

    #[test]
    fn an_unset_per_fact_source_falls_back_to_the_town_record_label() {
        let mut data = town_record_data();
        data.tax_source_label = Some("City rate card".to_string());
        data.tax_source_url = Some("https://example.test/rate-card".to_string());

        let rows = deal_sheet_rows(&data);
        let source = |prefix: &str| {
            rows.iter()
                .find(|row| row[0].starts_with(prefix))
                .unwrap_or_else(|| panic!("missing {prefix} row"))[2]
                .clone()
        };

        assert_eq!(source("Annual tax"), "City rate card");
        assert_eq!(source("Last sale"), "town record");
        assert_eq!(source("Current deed"), "town record");
    }

    #[test]
    fn distinct_source_urls_earn_one_sources_row_each() {
        let mut data = town_record_data();
        data.tax_source_label = Some("City rate card".to_string());
        data.tax_source_url = Some("https://example.test/rate-card".to_string());
        data.sale_source_label = Some("City sales report".to_string());
        data.sale_source_url = Some("https://example.test/sales".to_string());
        data.deed_source_label = Some("VCGI transfers".to_string());
        data.deed_source_url = Some("https://example.test/transfers".to_string());

        let rows = data.town_record_source_rows();
        assert_eq!(rows.len(), 3);

        let row_for = |label: &str| {
            rows.iter()
                .find(|row| row.source == label)
                .unwrap_or_else(|| panic!("missing {label} row"))
        };
        assert_eq!(row_for("City rate card").figure, "Tax $8,188");
        assert_eq!(
            row_for("City rate card").url,
            "https://example.test/rate-card"
        );
        assert_eq!(
            row_for("City sales report").figure,
            "last sale 2012-07-02 $295,000"
        );
        assert_eq!(
            row_for("City sales report").url,
            "https://example.test/sales"
        );
        assert_eq!(
            row_for("VCGI transfers").figure,
            "current deed 2012-07-02 1180/272"
        );
        assert_eq!(
            row_for("VCGI transfers").url,
            "https://example.test/transfers"
        );

        let urls: Vec<&str> = rows.iter().map(|row| row.url.as_str()).collect();
        let unique: std::collections::BTreeSet<&str> = urls.iter().copied().collect();
        assert_eq!(unique.len(), urls.len(), "a URL appears twice");
    }

    #[test]
    fn facts_that_share_a_page_share_one_sources_row() {
        let mut data = town_record_data();
        data.tax_source_label = Some("City rate card".to_string());
        data.tax_source_url = Some("https://example.test/rate-card".to_string());
        data.sale_source_label = Some("City sales report".to_string());
        data.sale_source_url = Some("https://example.test/rate-card".to_string());

        let rows = data.town_record_source_rows();
        assert_eq!(rows.len(), 2);
        let shared = rows
            .iter()
            .find(|row| row.url == "https://example.test/rate-card")
            .expect("shared row");
        assert_eq!(shared.figure, "Tax $8,188; last sale 2012-07-02 $295,000");
    }

    #[test]
    fn an_estimated_tax_row_says_estimated() {
        let mut data = data();
        data.parcel = None;
        data.town = None;
        data.assessor = None;
        data.records_facts = None;
        data.requested_tax = Some(8_188.0);

        let rows = deal_sheet_rows(&data);
        let tax = rows
            .iter()
            .find(|row| row[0].starts_with("Annual tax"))
            .expect("tax row");
        assert_eq!(tax[0], "Annual tax");

        data.tax_estimated = true;
        let rows = deal_sheet_rows(&data);
        let tax = rows
            .iter()
            .find(|row| row[0].starts_with("Estimated annual tax"))
            .expect("estimated tax row");
        assert_eq!(tax[0], "Estimated annual tax");
        assert_eq!(tax[1], "$8,188");
    }

    #[test]
    fn an_estimated_structured_tax_keeps_the_exact_estimated_label() {
        let mut data = data();
        data.records_facts = Some(records_facts());
        data.tax_estimated = true;

        assert_eq!(deal_tax_label(&data), "Estimated annual tax");
    }

    #[test]
    fn the_registry_grand_list_year_overrides_the_vcgi_year() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.parcel.as_mut().unwrap().gl_year = Some(2025);

        assert_eq!(data.grand_list_year(), Some(2026));

        let markdown = markdown::render(&data);
        let html = html::render(&data);
        assert!(
            markdown.contains("| Grand list year | 2026 |"),
            "markdown misses 2026: {markdown}"
        );
        assert!(
            html.contains("<td>Grand list year</td><td>2026</td>"),
            "html misses 2026"
        );

        let row = data
            .source_rows()
            .into_iter()
            .find(|row| row.figure == "Grand list year 2026")
            .expect("grand list year source row");
        assert_eq!(
            row.url,
            "https://www.montpelier-vt.org/DocumentCenter/View/12867"
        );
        assert_eq!(row.source, "Montpelier grand list");

        let vcgi = data
            .source_rows()
            .into_iter()
            .find(|row| row.source == "VCGI parcels" && row.figure == "Grand list year 2025")
            .expect("VCGI year source row");
        assert_eq!(vcgi.url, PARCEL_LAYER);
    }

    #[test]
    fn the_subject_shows_the_vcgi_total_from_real_flv_with_its_year() {
        let mut data = data();
        data.town = Some(town_record());
        let parcel = data.parcel.as_mut().unwrap();
        parcel.land_value = Some(0);
        parcel.improvement_value = Some(0);
        parcel.total_value = Some(293_340);
        parcel.gl_year = Some(2025);

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(
            markdown.contains("| VCGI value | $293,340 (2025) | VCGI parcels |"),
            "markdown misses the VCGI total: {markdown}"
        );
        assert!(
            html.contains("<td>VCGI value</td><td>$293,340 (2025)</td><td>VCGI parcels</td>"),
            "html misses the VCGI total"
        );
        assert!(!markdown.contains("$0 (stale)"));
        assert!(!html.contains("$0 (stale)"));
    }

    #[test]
    fn the_vcgi_source_row_keeps_the_parcel_layers_year() {
        let mut data = data();
        data.town = Some(town_record());
        let parcel = data.parcel.as_mut().unwrap();
        parcel.land_value = Some(0);
        parcel.improvement_value = Some(0);
        parcel.total_value = Some(293_340);
        parcel.gl_year = Some(2025);

        let rows = data.source_rows();
        let vcgi_year = rows
            .iter()
            .find(|row| row.source == "VCGI parcels" && row.figure == "Grand list year 2025")
            .expect("VCGI year row");
        assert_eq!(vcgi_year.url, PARCEL_LAYER);
        assert!(
            !rows
                .iter()
                .any(|row| row.source == "VCGI parcels" && row.figure == "Grand list year 2026"),
            "the VCGI row carries the town's year"
        );
        let town_row = rows
            .iter()
            .find(|row| row.source == "Killington grand list 2026")
            .expect("town row");
        assert_eq!(town_row.figure, "Assessed value 250,000");

        let csv = data.sources_csv_string().expect("sources csv");
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let records: Vec<csv::StringRecord> = reader
            .records()
            .map(|row| row.expect("sources row"))
            .collect();
        let vcgi_row = records
            .iter()
            .find(|row| &row[0] == "VCGI parcels")
            .expect("VCGI source row");
        assert!(
            vcgi_row[1].contains("Grand list year 2025"),
            "sources.csv misses the VCGI year: {csv}"
        );
        assert!(
            !vcgi_row[1].contains("Grand list year 2026"),
            "sources.csv gives the VCGI row the town's year: {csv}"
        );
        assert!(
            records
                .iter()
                .any(|row| &row[0] == "Killington grand list 2026"),
            "sources.csv misses the town row"
        );
    }

    #[test]
    fn data_json_parcel_carries_the_effective_grand_list_year() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.parcel.as_mut().unwrap().gl_year = Some(2025);

        let json: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");

        assert_eq!(json["parcel"]["gl_year"], 2026);
        assert_eq!(json["parcel"]["vcgi_gl_year"], 2025);
    }

    #[test]
    fn the_registry_property_card_is_a_cama_source_row() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();

        let rows = data.source_rows();
        let cama: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "Property record card (CAMA)")
            .collect();
        assert_eq!(cama.len(), 1);
        assert_eq!(
            cama[0].url,
            "http://montpeliervt.patriotproperties.com/default.asp"
        );
        assert_eq!(cama[0].figure, "Property card for SPAN 999-999-10003");

        let csv = data.sources_csv_string().expect("sources csv");
        assert_eq!(csv.matches("Property record card (CAMA)").count(), 1);
    }

    fn cama_data() -> ReportData {
        let mut data = town_record_data();
        data.cama = CamaCard {
            note: Some("Owner SAMPLE OWNER TWO; sale 2019-05-01 $210,000; card beds 3".to_string()),
            url: Some("https://cards.example.test/parcel/999-999-10003".to_string()),
        };
        data
    }

    #[test]
    fn the_cama_section_prints_the_note_and_card_url() {
        let data = cama_data();
        let markdown = markdown::render(&data);

        assert!(markdown.contains("## Assessor card (CAMA)"));
        assert!(
            markdown.contains(
                "| Note | Owner SAMPLE OWNER TWO; sale 2019-05-01 $210,000; card beds 3 |"
            )
        );
        assert!(markdown.contains("| Card | https://cards.example.test/parcel/999-999-10003 |"));

        let html = html::render(&data);
        assert!(html.contains("<h2>Assessor card (CAMA)</h2>"));
        assert!(html.contains("Owner SAMPLE OWNER TWO; sale 2019-05-01 $210,000; card beds 3"));
        assert!(html.contains("https://cards.example.test/parcel/999-999-10003"));
    }

    #[test]
    fn the_cama_section_is_absent_without_a_cama_flag() {
        let data = town_record_data();

        assert!(data.cama.is_empty());
        assert!(!markdown::render(&data).contains("## Assessor card (CAMA)"));
        assert!(!html::render(&data).contains("<h2>Assessor card (CAMA)</h2>"));
    }

    #[test]
    fn the_cama_section_falls_back_to_the_registry_card_page_for_a_note_only() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.cama.note = Some("Card owner SAMPLE OWNER TWO".to_string());

        let markdown = markdown::render(&data);
        assert!(markdown.contains("## Assessor card (CAMA)"));
        assert!(markdown.contains("Card owner SAMPLE OWNER TWO"));
        assert!(markdown.contains("http://montpeliervt.patriotproperties.com/default.asp"));
    }

    #[test]
    fn the_tax_basis_line_prints_under_the_deal_sheet_tax_row() {
        let mut data = town_record_data();
        data.requested_tax_basis = Some(
            "homestead $333,000 at 1.7000; nonhomestead at 1.9000; benefit charges none"
                .to_string(),
        );
        let markdown = markdown::render(&data);

        let tax_at = markdown
            .find("| Annual tax | $8,188 | town record |")
            .expect("tax row");
        let basis_at = markdown
            .find("Tax basis: homestead $333,000 at 1.7000; nonhomestead at 1.9000; benefit charges none")
            .expect("tax basis line");
        assert!(basis_at > tax_at, "the basis line sits under the tax row");

        let html = html::render(&data);
        assert!(html.contains(
            "<p>Tax basis: homestead $333,000 at 1.7000; nonhomestead at 1.9000; benefit charges none</p>"
        ));
    }

    #[test]
    fn the_tax_basis_line_is_absent_without_the_flag() {
        let data = town_record_data();

        assert!(!markdown::render(&data).contains("Tax basis:"));
        assert!(!html::render(&data).contains("Tax basis:"));
    }

    #[test]
    fn data_json_carries_the_cama_and_tax_basis() {
        let mut data = cama_data();
        data.requested_tax_basis = Some("homestead rate 1.7000; benefit charges none".to_string());

        let json: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");

        assert_eq!(
            json["cama"]["note"],
            "Owner SAMPLE OWNER TWO; sale 2019-05-01 $210,000; card beds 3"
        );
        assert_eq!(
            json["cama"]["url"],
            "https://cards.example.test/parcel/999-999-10003"
        );
        assert_eq!(
            json["requested_tax_basis"],
            "homestead rate 1.7000; benefit charges none"
        );
    }

    #[test]
    fn data_json_leaves_the_cama_and_tax_basis_empty_when_absent() {
        let data = town_record_data();

        let json: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");

        assert!(json["cama"]["note"].is_null());
        assert!(json["cama"]["url"].is_null());
        assert!(json["requested_tax_basis"].is_null());
    }

    #[test]
    fn the_cama_source_row_uses_the_supplied_card_url() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.cama.url = Some("https://cards.example.test/parcel/999-999-10003".to_string());

        let rows = data.source_rows();
        let cama: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "Property record card (CAMA)")
            .collect();
        assert_eq!(cama.len(), 1);
        assert_eq!(
            cama[0].url,
            "https://cards.example.test/parcel/999-999-10003"
        );
        assert_eq!(cama[0].figure, "Property card for SPAN 999-999-10003");

        let csv = data.sources_csv_string().expect("sources csv");
        assert_eq!(csv.matches("Property record card (CAMA)").count(), 1);
        assert!(csv.contains("https://cards.example.test/parcel/999-999-10003"));
        assert!(!csv.contains("http://montpeliervt.patriotproperties.com/default.asp"));
    }

    #[test]
    fn the_cama_source_row_falls_back_to_the_registry_for_an_empty_flag() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.cama.url = Some("   ".to_string());

        let rows = data.source_rows();
        let cama: Vec<&SourceRow> = rows
            .iter()
            .filter(|row| row.source == "Property record card (CAMA)")
            .collect();
        assert_eq!(cama.len(), 1);
        assert_eq!(
            cama[0].url,
            "http://montpeliervt.patriotproperties.com/default.asp"
        );
    }

    #[test]
    fn a_cama_flag_matching_the_registry_leaves_one_url_row() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.cama.url = Some("http://montpeliervt.patriotproperties.com/default.asp".to_string());

        let csv = data.sources_csv_string().expect("sources csv");
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let mut urls: Vec<String> = Vec::new();
        for row in reader.records() {
            let row = row.expect("row");
            let url = row[2].to_string();
            assert!(!urls.contains(&url), "duplicate URL row: {url}");
            urls.push(url);
        }
        assert_eq!(csv.matches("Property record card (CAMA)").count(), 1);
    }

    #[test]
    fn sources_csv_has_one_row_per_url_with_its_figures_folded() {
        let data = data();
        let csv = data.sources_csv_string().expect("sources csv");
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let mut seen: Vec<String> = Vec::new();
        let mut parcels = None;
        for row in reader.records() {
            let row = row.expect("row");
            let url = row[2].to_string();
            if url.is_empty() {
                continue;
            }
            assert!(!seen.contains(&url), "duplicate URL row: {url}");
            seen.push(url.clone());
            if url == PARCEL_LAYER {
                parcels = Some(row);
            }
        }
        let parcels = parcels.expect("a VCGI parcels row");
        assert_eq!(&parcels[0], "VCGI parcels");
        for figure in [
            "SPAN 999-999-10001",
            "Owner of record SAMPLE OWNER ONE",
            "Acreage 1",
            "Total value 250,000",
            "Grand list year 2025",
        ] {
            assert!(
                parcels[1].contains(figure),
                "missing {figure} in the folded cell: {}",
                &parcels[1]
            );
        }
        assert_eq!(
            seen.len(),
            data.unique_sources()
                .iter()
                .filter(|row| !row.url.is_empty())
                .count()
        );
    }

    #[test]
    fn the_records_blip_names_every_montpelier_record_link() {
        let mut data = town_record_data();
        data.parcel.as_mut().unwrap().town = "MONTPELIER".to_string();
        data.records = Some(RecordsReport {
            rows: Vec::new(),
            missing: vec![MissingRecord {
                category: RecordCategory::Assessor,
                record: "assessor-card".to_string(),
                display: "Assessor card".to_string(),
                instruction: "save as records/assessor/assessor-card.pdf".to_string(),
            }],
            plans_dir_supplied: false,
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        for url in [
            "https://www.montpelier-vt.org/149/Assessor",
            "http://montpeliervt.patriotproperties.com/default.asp",
            "https://www.montpelier-vt.org/DocumentCenter/View/12867",
            "https://www.montpelier-vt.org/DocumentCenter/View/12904",
            "https://www.montpelier-vt.org/162/City-Clerk",
            "https://www.montpelier-vt.org/303/Property-Tax-Information",
            "https://www.montpelier-vt.org/228/Planning-Community-Development",
        ] {
            assert!(markdown.contains(url), "markdown misses {url}");
            assert!(html.contains(url), "html misses {url}");
        }
        assert!(markdown.contains("- Assessor: [City assessor]("));
        assert!(markdown.contains("- Property cards: [City property cards]("));
        assert!(markdown.contains("- Grand list: [2026 grand list]("));
        assert!(markdown.contains("- Tax rate card: [2026 tax rate card]("));
        assert!(markdown.contains("- Permits, zoning, CO: [City planning and zoning]("));
        assert!(
            !markdown.contains("town lister"),
            "markdown still says town lister"
        );
        assert!(!html.contains("town lister"), "html still says town lister");
        assert!(!markdown.contains("VGSI"), "markdown still says VGSI");
        assert!(!html.contains("VGSI"), "html still says VGSI");
    }

    #[test]
    fn the_listing_row_carries_the_mls_id_and_list_price() {
        let mut data = data();
        data.requested_mls_id = Some("7321456".to_string());
        data.requested_list_price = Some(275_000);

        let rows = deal_sheet_rows(&data);
        let listing = rows
            .iter()
            .find(|row| row[0].starts_with("Listing"))
            .expect("listing row");
        assert_eq!(listing[0], "Listing: MLS id, list price");
        assert_eq!(listing[1], "MLS 7321456; list price $275,000");
        assert_eq!(listing[2], "listing");
    }

    #[test]
    fn a_listing_row_renders_with_either_value_alone() {
        let mut only_mls = data();
        only_mls.requested_mls_id = Some("7321456".to_string());
        let rows = deal_sheet_rows(&only_mls);
        let listing = rows
            .iter()
            .find(|row| row[0].starts_with("Listing"))
            .expect("listing row");
        assert_eq!(listing[1], "MLS 7321456");

        let mut only_price = data();
        only_price.requested_list_price = Some(275_000);
        let rows = deal_sheet_rows(&only_price);
        let listing = rows
            .iter()
            .find(|row| row[0].starts_with("Listing"))
            .expect("listing row");
        assert_eq!(listing[1], "list price $275,000");
        assert_eq!(listing[2], "listing");
    }

    #[test]
    fn a_pack_without_listing_values_has_no_listing_row() {
        let mut data = data();
        data.requested_mls_id = Some("   ".to_string());
        data.requested_list_price = None;

        assert!(
            !deal_sheet_rows(&data)
                .iter()
                .any(|row| row[0].starts_with("Listing"))
        );
    }

    #[test]
    fn the_listing_page_earns_one_sources_row_with_the_listing_figures() {
        let mut data = data();
        data.requested_mls_id = Some("7321456".to_string());
        data.requested_list_price = Some(275_000);
        data.requested_beds = Some(3.0);
        data.requested_baths = Some(2.0);
        data.requested_sqft = Some(1988);
        data.requested_year = Some(1969);
        data.requested_listing_url = Some("https://www.prime.one/property/7321456".to_string());

        let row = data.listing_source_row().expect("listing row");
        assert_eq!(row.source, "listing");
        assert_eq!(
            row.figure,
            "MLS 7321456; list price $275,000; 3 bd, 2 ba, 1988 sqft, built 1969"
        );
        assert_eq!(row.url, "https://www.prime.one/property/7321456");
        assert_eq!(row.retrieved_at, "2026-11-30");

        let csv = data.sources_csv_string().expect("sources csv");
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let record = reader
            .records()
            .map(|row| row.expect("row"))
            .find(|row| &row[0] == "listing")
            .expect("listing row");
        assert_eq!(
            &record[1],
            "MLS 7321456; list price $275,000; 3 bd, 2 ba, 1988 sqft, built 1969"
        );
        assert_eq!(&record[2], "https://www.prime.one/property/7321456");
        assert_eq!(&record[3], "2026-11-30");
    }

    #[test]
    fn an_empty_listing_url_adds_no_sources_row() {
        let mut data = data();
        data.requested_mls_id = Some("7321456".to_string());
        data.requested_list_price = Some(275_000);
        data.requested_listing_url = Some("   ".to_string());

        assert!(data.listing_source_row().is_none());
        assert!(
            !data
                .sources_csv_string()
                .expect("sources csv")
                .contains("7321456")
        );
    }

    #[test]
    fn a_listing_url_without_facts_still_earns_its_row() {
        let mut data = data();
        data.requested_sqft = None;
        data.requested_listing_url = Some("https://www.prime.one/property/7321456".to_string());

        let row = data.listing_source_row().expect("listing row");
        assert_eq!(row.source, "listing");
        assert_eq!(row.figure, "");
        assert_eq!(row.url, "https://www.prime.one/property/7321456");
    }

    #[test]
    fn data_json_exposes_the_requested_listing_fields() {
        let mut data = data();
        data.requested_mls_id = Some("7321456".to_string());
        data.requested_listing_url = Some("https://www.prime.one/property/7321456".to_string());

        let json: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("data json");
        assert_eq!(json["requested_mls_id"], "7321456");
        assert_eq!(
            json["requested_listing_url"],
            "https://www.prime.one/property/7321456"
        );
    }

    #[test]
    fn the_sale_history_splits_the_deed_into_its_own_sentence() {
        let mut data = town_record_data();
        data.requested_last_sale_date = Some("2024-12-12".to_string());
        data.requested_last_sale_price = Some(256_000);
        data.requested_book = Some("725".to_string());
        data.requested_page = Some("972".to_string());
        data.sale_source_label = Some("City Property Sales report".to_string());
        data.sale_source_url = Some("https://example.test/sales".to_string());
        data.deed_source_label = Some("VCGI transfers".to_string());
        data.deed_source_url = Some("https://example.test/transfers".to_string());

        let line =
            "City Property Sales report: 2024-12-12, $256,000. VCGI transfers: deed 725/972.";
        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains(line), "missing split sale history line");
        assert!(html.contains(line));
        assert!(
            !markdown.contains("City Property Sales report: 2024-12-12, $256,000, deed 725/972."),
            "the deed is still attributed to the sales report"
        );
    }

    #[test]
    fn one_sale_history_label_keeps_one_sentence() {
        let mut data = town_record_data();
        data.sale_source_label = Some("City Property Sales report".to_string());
        data.sale_source_url = Some("https://example.test/sales".to_string());
        data.deed_source_label = Some("City Property Sales report".to_string());
        data.deed_source_url = Some("https://example.test/sales".to_string());

        let line = "City Property Sales report: 2012-07-02, $295,000, deed 1180/272.";
        let markdown = markdown::render(&data);

        assert!(
            markdown.contains(line),
            "missing one-label sale history line"
        );
        assert!(html::render(&data).contains(line));
    }

    #[test]
    fn the_sale_history_names_the_town_record_above_the_vcgi_sentence() {
        let data = town_record_data();
        let markdown = markdown::render(&data);
        let html = html::render(&data);

        let line = "Town record: 2012-07-02, $295,000, deed 1180/272.";
        assert!(markdown.contains(line), "missing town record line");
        assert!(markdown.contains(
            "VCGI's transfer layer returned no rows for this SPAN. The town deed index was not queried."
        ));
        let town_line = markdown.find(line).expect("town line");
        let vcgi = markdown
            .find("VCGI's transfer layer returned no rows")
            .expect("vcgi sentence");
        assert!(
            town_line < vcgi,
            "the town line is not above the VCGI sentence"
        );

        assert!(html.contains(line));
        assert!(html.contains("transfer layer returned no rows for this SPAN."));
    }

    #[test]
    fn the_subject_table_and_data_json_carry_the_parcel_id() {
        let data = data();
        let markdown = markdown::render(&data);
        let html = html::render(&data);
        let json: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");

        assert!(markdown.contains("| Parcel ID | 024-3-142-000 | VCGI parcels |"));
        assert!(html.contains("<td>Parcel ID</td>"));
        assert!(html.contains("<td>024-3-142-000</td>"));
        assert_eq!(json["parcel"]["parcid"], "024-3-142-000");
    }

    #[test]
    fn a_manual_tax_keeps_the_short_label_and_names_the_town_record() {
        let mut data = data();
        data.parcel = None;
        data.town = None;
        data.assessor = None;
        data.records_facts = None;
        data.requested_tax = Some(8_188.0);

        let rows = deal_sheet_rows(&data);
        let tax = rows
            .iter()
            .find(|row| row[0].starts_with("Annual tax"))
            .expect("tax row");
        assert_eq!(tax[0], "Annual tax");
        assert_eq!(tax[1], "$8,188");
        assert_eq!(tax[2], "requested");

        data.town_record_url = Some("https://example.test/town".to_string());
        let rows = deal_sheet_rows(&data);
        let tax = rows
            .iter()
            .find(|row| row[0].starts_with("Annual tax"))
            .expect("tax row");
        assert_eq!(tax[2], "town record");
    }

    fn records_facts() -> RecordFacts {
        RecordFacts {
            assessed: Some(300_000),
            tax: Some(5_100.0),
            tax_rate: Some(1.7),
            tax_rate_nonresident: Some(1.9),
            tax_fy: Some(2026),
            grand_list_source: true,
            ..RecordFacts::default()
        }
    }

    #[test]
    fn the_records_assessed_row_prints_the_vcgi_prior_and_delta() {
        let mut data = data();
        data.parcel.as_mut().unwrap().total_value = Some(150_000);
        data.records_facts = Some(records_facts());

        let (value, source) = deal_assessed(&data);

        assert_eq!(value, "current $300,000; prior $150,000; delta +100.0%");
        assert_eq!(source, GRAND_LIST_RECORD_SOURCE);
    }

    #[test]
    fn the_records_assessed_row_omits_a_prior_that_matches_or_is_absent() {
        let mut without_parcel = data();
        without_parcel.parcel = None;
        without_parcel.records_facts = Some(records_facts());
        assert_eq!(deal_assessed(&without_parcel).0, "current $300,000");

        let mut matching = data();
        matching.parcel.as_mut().unwrap().total_value = Some(300_000);
        matching.records_facts = Some(records_facts());
        assert_eq!(deal_assessed(&matching).0, "current $300,000");
    }

    #[test]
    fn the_records_tax_row_prints_both_classes_when_no_class_is_known() {
        let mut data = data();
        data.records_facts = Some(records_facts());

        let (value, source) = deal_tax(&data);

        assert_eq!(
            value,
            "FY2026 resident estimate $5,100 at rate 1.7000; \
nonresident estimate $5,700 at rate 1.9000"
        );
        assert_eq!(source, GRAND_LIST_RECORD_SOURCE);
    }

    #[test]
    fn the_records_tax_row_keeps_the_single_class_wording() {
        let mut classed = records_facts();
        classed.tax_class = Some("resident".to_string());

        let mut classed_data = data();
        classed_data.records_facts = Some(classed);
        assert_eq!(
            deal_tax(&classed_data).0,
            "FY2026 resident estimate $5,100 at rate 1.7000"
        );

        // One rate only: the single-rate wording, with no class marker.
        let mut one_rate = records_facts();
        one_rate.tax_rate_nonresident = None;

        let mut one_rate_data = data();
        one_rate_data.records_facts = Some(one_rate);
        assert_eq!(
            deal_tax(&one_rate_data).0,
            "FY2026 unknown estimate $5,100 at rate 1.7000"
        );
    }

    #[test]
    fn a_synthetic_assessor_shows_the_build_table() {
        let mut data = data();
        data.assessor = Some(assessor());
        data.build = None;
        data.requested_sqft = None;
        data.comps = None;

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("## Build"));
        assert!(markdown.contains("### Existing building"));
        assert!(markdown.contains("Living area"));
        assert!(html.contains("<h2>Build</h2>"));
        assert!(html.contains("<td>Living area</td>"));
        assert!(!markdown.contains("### New construction"));
    }

    #[test]
    fn a_report_without_building_facts_omits_the_build_section() {
        let mut data = data();
        data.build = None;
        data.requested_sqft = None;
        data.comps = None;
        data.assessor = None;
        data.parcel = None;
        data.transfers.clear();
        data.town = None;

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Build"));
        assert!(!html.contains("<h2>Build</h2>"));
    }

    #[test]
    fn a_lot_alone_does_not_open_the_build_section() {
        let mut data = data();
        data.build = None;
        data.requested_sqft = None;
        data.comps = None;
        data.assessor = None;
        data.town = None;
        data.transfers.clear();
        data.parcel = Some(Parcel {
            acres: Some(0.86),
            land_value: Some(0),
            improvement_value: Some(0),
            total_value: Some(0),
            ..parcel()
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(!markdown.contains("## Build"));
        assert!(!markdown.contains("| Lot |"));
        assert!(!html.contains("<h2>Build</h2>"));
    }

    fn build_section(report: &str) -> &str {
        let Some(start) = report.find("## Build") else {
            return "";
        };
        let rest = &report[start..];
        let end = rest[8..]
            .find("\n## ")
            .map(|offset| offset + 8)
            .unwrap_or(rest.len());
        &rest[..end]
    }

    #[test]
    fn a_requested_sqft_opens_the_build_table_and_zero_values_are_omitted() {
        let mut data = data();
        data.build = None;
        data.requested_sqft = Some(1988);
        data.comps = None;
        data.assessor = None;
        data.town = None;
        data.parcel = Some(Parcel {
            acres: Some(0.86),
            land_value: Some(0),
            improvement_value: Some(0),
            total_value: Some(0),
            ..parcel()
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("## Build"));
        assert!(markdown.contains("| Living area | 1,988 sqft | requested |"));
        assert!(markdown.contains("| Last sale $/sqft | $100.60 | VCGI |"));
        assert!(!markdown.contains("Assessed building / land"));
        assert!(!build_section(&markdown).contains("not reported"));
        assert!(html.contains("<h2>Build</h2>"));
        assert!(html.contains("<td>1,988 sqft</td>"));
        assert!(html.contains("<td>$100.60</td>"));
    }

    #[test]
    fn requested_listing_flags_fill_the_build_table_without_blank_rows() {
        let mut data = data();
        data.build = None;
        data.requested_sqft = Some(1988);
        data.requested_list_price = Some(275_000);
        data.requested_year = Some(1969);
        data.requested_beds = Some(3.0);
        data.requested_baths = Some(2.0);
        data.comps = None;
        data.assessor = None;
        data.town = None;
        data.transfers.clear();
        data.parcel = Some(Parcel {
            acres: Some(8.0),
            land_value: Some(0),
            improvement_value: Some(0),
            total_value: Some(0),
            ..parcel()
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("| Living area | 1,988 sqft | requested |"));
        assert!(markdown.contains("| Year built | 1969 | requested |"));
        assert!(markdown.contains("| Beds / baths | 3 / 2 | requested |"));
        assert!(markdown.contains("| Lot | 8.0 ac | VCGI |"));
        assert!(markdown.contains("| List $/sqft | $138.33 | requested |"));
        assert!(!build_section(&markdown).contains("not reported"));
        assert!(html.contains("<td>1,988 sqft</td>"));
        assert!(html.contains("<td>1969</td>"));
        assert!(html.contains("<td>3 / 2</td>"));
        assert!(html.contains("<td>$138.33</td>"));
    }

    #[test]
    fn a_deal_sheet_with_no_known_value_is_omitted() {
        let mut empty = data();
        empty.parcel = None;
        empty.town = None;
        empty.assessor = None;
        empty.permits = None;
        empty.comps = None;
        empty.rentals = None;
        empty.flood = None;
        empty.records = None;
        empty.transfers.clear();
        empty.requested_sqft = None;
        empty.requested_year = None;
        empty.requested_beds = None;
        empty.requested_baths = None;

        assert!(deal_sheet_rows(&empty).is_empty());
        assert!(!markdown::render(&empty).contains("## Deal sheet"));
        assert!(!html::render(&empty).contains("<h2>Deal sheet</h2>"));
    }

    #[test]
    fn the_limits_heading_is_absent() {
        assert!(!markdown::render(&data()).contains("## Limits"));
        assert!(!html::render(&data()).contains("<h2>Limits</h2>"));
    }

    #[test]
    fn records_follow_permits_and_name_the_links() {
        let text = markdown::render(&data());
        let records = text.find("## Records").expect("records");
        let comps = text.find("## Comps").expect("comps");

        assert!(records < comps);
        assert!(text.contains("### Pull these yourself"));
        assert!(!text.contains("Vermont Parcel Viewer"));
        assert!(text.contains(
            "[WWDocs](https://anrweb.vt.gov/DEC/WWDocs/Default.aspx) — SPAN 999-999-10001."
        ));
        assert!(!text.contains("Town permit portal"));
        assert!(!text.contains("[VGSI card](https://gis.vgsi.com/KillingtonVT/Search.aspx)."));
        assert!(!text.contains(
            "[RECORDhub](https://recordhub.cottsystems.com/KillngtonVT/Portal/SearchSites/Home?OrganizationId=178)."
        ));
        assert!(text.contains("[Vermont Land Survey Library](https://landsurvey.vermont.gov/)."));
        assert!(!text.contains("search the town and address"));
        assert!(!text.contains("Book/page"));
        assert!(text.contains("| Assessor | assessor card |"));
        assert!(!text.contains("save as"));
        assert!(!text.contains("--permits-pdf"));
        assert!(!text.contains("Export "));
    }

    #[test]
    fn unconfigured_town_links_fall_back_to_named_labels_and_the_state_directory() {
        let mut data = data();
        data.records = None;
        data.assessor = None;
        data.town = None;
        data.parcel = Some(Parcel {
            town: "EXAMPLE".to_string(),
            ..parcel()
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("- Assessor: town lister."));
        assert!(markdown.contains(
            "- Deed: [VMCTA land records directory](https://vmcta.org/Vermont_Land_Records_Online)."
        ));
        assert!(markdown.contains("- Tax: town office."));
        assert!(!markdown.contains("Permits, zoning, CO"));
        assert!(markdown.contains(
            "- Road class: [VTrans town highway map](https://vtrans.vermont.gov/planning/maps/town-maps)."
        ));
        assert!(html.contains("<li>Assessor: town lister.</li>"));
        assert!(html.contains(
            "<li>Deed: <a href=\"https://vmcta.org/Vermont_Land_Records_Online\">VMCTA land records directory</a>.</li>"
        ));
        assert!(html.contains("<li>Tax: town office.</li>"));
        assert!(!markdown.contains("[RECORDhub]("));
        assert!(!markdown.contains("Vermont Parcel Viewer"));
    }

    #[test]
    fn burlington_links_name_the_city_offices_in_markdown_and_html() {
        let mut data = data();
        data.records = None;
        data.assessor = None;
        data.town = None;
        data.parcel = Some(Parcel {
            town: "BURLINGTON".to_string(),
            ..parcel()
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(
            markdown.contains(
                "- Assessor: [City assessor record](https://property.burlingtonvt.gov/)."
            )
        );
        assert!(markdown.contains(
            "- Deed: [City land records](https://www.burlingtonvt.gov/211/Land-Records)."
        ));
        assert!(markdown.contains(
            "- Tax: [City tax page](https://www.burlingtonvt.gov/429/Property-Tax-Calculator)."
        ));
        assert!(markdown.contains(
            "- Permits, zoning, CO: [permit portal](https://burlingtonvt.portal.opengov.com/)."
        ));
        assert!(
            html.contains(
                "<a href=\"https://property.burlingtonvt.gov/\">City assessor record</a>"
            )
        );
        assert!(html.contains(
            "<a href=\"https://www.burlingtonvt.gov/211/Land-Records\">City land records</a>"
        ));
        assert!(html.contains(
            "<a href=\"https://www.burlingtonvt.gov/429/Property-Tax-Calculator\">City tax page</a>"
        ));
        assert!(
            html.contains("<a href=\"https://burlingtonvt.portal.opengov.com/\">permit portal</a>")
        );
        assert!(!markdown.contains("gis.vgsi.com"));
        assert!(!markdown.contains("recordhub.cottsystems.com"));
        assert!(!html.contains("gis.vgsi.com"));
        assert!(!html.contains("recordhub.cottsystems.com"));
    }

    #[test]
    fn town_section_labels_title_case_the_town_name() {
        let mut data = data();
        let mut town = town_record();
        town.town = "SOUTH BURLINGTON".to_string();
        data.town = Some(town);

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("South Burlington grand list 2026"));
        assert!(html.contains("South Burlington grand list 2026"));
        assert!(!markdown.contains("SOUTH BURLINGTON grand list"));
        assert!(!html.contains("SOUTH BURLINGTON grand list"));
    }

    #[test]
    fn the_records_table_groups_by_category() {
        let text = markdown::render(&data());
        let start = text.find("## Records").expect("records");
        let end = text.find("### Pull these yourself").expect("links blip");
        let section = &text[start..end];

        assert!(section.contains("| Category | Record | File | Source | Status |"));
        let assessor = section.find("| Assessor |").expect("assessor row");
        let permits = section.find("| Permits |").expect("permits row");
        let deed = section.find("| Deed |").expect("deed row");
        let town = section.find("| Town |").expect("town row");

        assert!(assessor < permits && permits < deed && deed < town);
        assert!(!section.contains("| missing |"));
    }

    #[test]
    fn the_records_table_lists_text_extracts_and_their_count() {
        let markdown = markdown::render(&data());
        let start = markdown.find("## Records").expect("records");
        let end = markdown
            .find("### Pull these yourself")
            .expect("links blip");
        let section = &markdown[start..end];

        assert!(section.contains(
            "| Town | Tax warrant text | records/town/text/tax-warrant.txt | text extract | present |"
        ));
        assert!(section.contains("Text extracts: 1 files"));

        let html = html::render(&data());
        assert!(html.contains("Tax warrant text"));
        assert!(html.contains("<p>Text extracts: 1 files</p>"));
    }

    #[test]
    fn html_records_links_are_anchors() {
        let mut data = data();
        data.records = None;
        let text = html::render(&data);

        assert!(!text.contains("Vermont Parcel Viewer"));
        assert!(!text.contains("Town permit portal"));
        assert!(
            text.contains(
                "<a href=\"https://gis.vgsi.com/KillingtonVT/Search.aspx\">VGSI card</a>"
            )
        );
        assert!(
            text.contains("<a href=\"https://anrweb.vt.gov/DEC/WWDocs/Default.aspx\">WWDocs</a>")
        );
        assert!(text.contains(
            "<a href=\"https://recordhub.cottsystems.com/KillngtonVT/Portal/SearchSites/Home?OrganizationId=178\">RECORDhub</a>"
        ));
        assert!(!text.contains("search the town and address"));
        assert!(!text.contains("Book/page"));
        assert!(!text.contains("Mblu"));
        assert!(text.contains("<h2>Records</h2>"));
        assert!(text.contains("<h3>Pull these yourself</h3>"));
        assert!(!text.contains("<strong>Missing:</strong>"));
        assert!(!text.contains("save as"));
    }

    #[test]
    fn a_sparse_report_keeps_only_the_data_sections() {
        let mut data = data();
        data.town = None;
        data.assessor = None;
        data.permits = None;
        data.deed = None;
        data.rentals = None;
        data.active_comps = None;
        data.comps = None;
        data.build = None;
        data.requested_sqft = None;
        data.flood = None;
        data.town_text.clear();

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        for absent in [
            "## Rentals",
            "## Data not on the net",
            "### Full CMA",
            "## Assessor card",
            "## Deed index",
            "## Town assessment and tax",
        ] {
            assert!(!markdown.contains(absent), "found {absent}");
        }
        for present in [
            "## Deal sheet",
            "## Subject",
            "## Records",
            "### Pull these yourself",
            "## Market",
            "## Sources",
        ] {
            assert!(markdown.contains(present), "missing {present}");
        }
        assert!(markdown.contains("saved;"));
        assert!(markdown.contains("to pull"));
        for instruction in ["Pass --", "Export ", "Save ", "Open ", "Query ", "Request "] {
            assert!(!markdown.contains(instruction), "found {instruction}");
            assert!(!html.contains(instruction), "found {instruction}");
        }
        assert!(!html.contains("<h2>Assessor card</h2>"));
        assert!(!html.contains("<h2>Deed index</h2>"));
        assert!(!html.contains("<h2>Town assessment and tax</h2>"));
        assert!(!html.contains("<h2>Rentals</h2>"));
        assert!(!html.contains("<h3>Full CMA</h3>"));
    }

    #[test]
    fn write_always_stages_the_records_folder_and_manifest() {
        let dir = report_temp_dir("write");
        let mut empty = data();
        empty.records = None;

        let paths = empty.write(&dir).expect("write");

        assert!(paths.markdown.exists());
        assert!(dir.join("records").is_dir());
        assert_eq!(
            std::fs::read_to_string(dir.join(MANIFEST_FILE)).expect("manifest"),
            "category,record,file,source,url,retrieved_at,status\n"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_pack_never_prints_an_absolute_source_path() {
        assert!(!markdown::render(&data()).contains("/Users/"));
        assert!(!html::render(&data()).contains("/Users/"));
    }

    #[test]
    fn a_parcelless_report_writes_four_files_and_keeps_the_subject_gap() {
        let dir = report_temp_dir("parcelless");
        let mut data = data();
        data.parcel = None;
        data.gaps.push(ReportGap {
            section: "Subject".to_string(),
            message: "no parcel matched for 1 Test Road".to_string(),
        });

        let paths = data.write(&dir).expect("write");

        for path in [&paths.markdown, &paths.html, &paths.json, &paths.sources] {
            assert!(path.exists(), "missing {}", path.display());
        }
        let markdown = std::fs::read_to_string(&paths.markdown).expect("markdown");
        assert!(markdown.contains("no parcel matched for 1 Test Road"));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn town_text() -> TownText {
        TownText {
            label: "Grand list".to_string(),
            file: "records/town/text/grand-list.txt".to_string(),
            excerpt: "SMITH JOHN 1 TEST ROAD 250000".to_string(),
            matched: true,
            lines: 4,
        }
    }

    #[test]
    fn the_town_text_section_renders_between_town_and_assessor() {
        let mut data = data();
        data.town = Some(town_record());
        data.town_text = vec![town_text()];

        let markdown = markdown::render(&data);

        let town = markdown
            .find("## Town assessment and tax")
            .expect("town section");
        let documents = markdown
            .find("## Town documents (text)")
            .expect("town documents section");
        assert!(!markdown.contains("## Assessor card"));
        assert!(town < documents);
        let between = &markdown[town + "## Town assessment and tax".len()..documents];
        assert!(
            !between.contains("\n## "),
            "the town text did not follow the town data"
        );
        assert!(markdown.contains("### Grand list"));
        assert!(markdown.contains("Source: records/town/text/. 1 text files; 1 matched; 1 shown."));
        assert!(markdown.contains("```text\nSMITH JOHN 1 TEST ROAD 250000\n```"));
        assert!(
            markdown.contains("Full text: records/town/text/grand-list.txt (4 lines, matched)")
        );
    }

    #[test]
    fn html_escapes_the_town_excerpt() {
        let mut data = data();
        data.town_text = vec![TownText {
            label: "Town document note".to_string(),
            file: "records/town/text/note.txt".to_string(),
            excerpt: "<script>alert(\"x\") & 'y'</script>".to_string(),
            matched: true,
            lines: 2,
        }];

        let html = html::render(&data);

        assert!(!html.contains("<script>alert"));
        assert!(
            html.contains("&lt;script&gt;alert(&quot;x&quot;) &amp; &#39;y&#39;&lt;/script&gt;")
        );
        assert!(html.contains("<h3>Town document note</h3>"));
        assert!(html.contains("<pre>"));
        assert!(html.contains("Full text: records/town/text/note.txt (2 lines, matched)"));
    }

    #[test]
    fn unmatched_town_text_is_not_shown() {
        let mut data = data();
        data.town_text = vec![
            town_text(),
            TownText {
                label: "Town document zoning".to_string(),
                file: "records/town/text/zoning.txt".to_string(),
                excerpt: "I\nI\nI".to_string(),
                matched: false,
                lines: 3,
            },
        ];

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("### Grand list"));
        assert!(!markdown.contains("Town document zoning"));
        assert!(!html.contains("Town document zoning"));
        assert!(markdown.contains("Source: records/town/text/. 2 text files; 1 matched; 1 shown."));
        assert!(html.contains("Source: records/town/text/. 2 text files; 1 matched; 1 shown."));
    }

    #[test]
    fn no_matched_town_text_omits_the_section() {
        let mut data = data();
        data.town_text = vec![TownText {
            label: "Town document zoning".to_string(),
            file: "records/town/text/zoning.txt".to_string(),
            excerpt: "I\nI\nI".to_string(),
            matched: false,
            lines: 3,
        }];

        assert!(!markdown::render(&data).contains("## Town documents (text)"));
        assert!(!html::render(&data).contains("Town documents (text)"));
    }

    #[test]
    fn no_town_text_omits_the_section() {
        assert!(!markdown::render(&data()).contains("## Town documents (text)"));
        assert!(!html::render(&data()).contains("Town documents (text)"));
    }

    #[test]
    fn json_carries_the_town_text() {
        let mut data = data();
        data.town_text = vec![town_text()];

        let value: serde_json::Value =
            serde_json::from_str(&data.to_json_pretty().expect("json")).expect("parse");

        assert_eq!(value["town_text"][0]["label"], "Grand list");
        assert_eq!(
            value["town_text"][0]["file"],
            "records/town/text/grand-list.txt"
        );
        assert_eq!(value["town_text"][0]["matched"], true);
        assert_eq!(value["town_text"][0]["lines"], 4);
    }
}
