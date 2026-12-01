//! Property research pack: assembly, rendering, and file output.
//!
//! One [`ReportData`] carries every structured block. Markdown and HTML are two
//! renderings of the same data; JSON is the data itself; `sources.csv` is one
//! row per figure. Every figure names a source and a retrieval date. Local
//! worksheet figures carry the worksheet date [`WORKSHEET_DATE`].

pub mod html;
pub mod markdown;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::build::BuildStack;
use crate::comps::CompsReport;
use crate::error::{Error, Result};
use crate::offline::OfflineReport;
use crate::sources::fema::FloodReport;
use crate::sources::vcgi::{PARCEL_LAYER, TRANSFER_LAYER};
use crate::town::TownRecord;
use crate::town::assessor::AssessorCard;
use crate::town::deed::DeedReport;
use crate::town::permits::PermitReport;
use crate::types::{MarketReport, Parcel, Transfer};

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
    pub market: Option<MarketReport>,
    pub build: Option<BuildStack>,
    pub flood: Option<FloodReport>,
    pub offline: Option<OfflineReport>,
    /// Notes under numbered checklist items: what was checked offline and what
    /// still needs a person. Keyed by item number.
    pub offline_notes: BTreeMap<u8, String>,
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
            if let Some(year) = parcel.gl_year {
                rows.push(SourceRow::new(
                    source,
                    format!("Grand list year {year}"),
                    PARCEL_LAYER,
                    date.clone(),
                ));
            }
        }

        if let Some(town) = &self.town {
            rows.push(SourceRow::new(
                format!("Killington grand list {}", town.current.year),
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
                    format!("Killington grand list {}", prior.year),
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

        if let Some(deed) = &self.deed {
            let coverage = if deed.coverage_from.is_empty() || deed.coverage_thru.is_empty() {
                String::new()
            } else {
                format!(
                    "; coverage {} to {}",
                    deed.coverage_from, deed.coverage_thru
                )
            };
            let figure = match deed.status {
                crate::town::deed::DeedStatus::Queried => {
                    format!("Deed index rows {}{coverage}", deed.rows.len())
                }
                crate::town::deed::DeedStatus::NotQueried => {
                    format!("Deed index not queried{coverage}")
                }
            };
            rows.push(SourceRow::new(
                "RECORDhub deed index (paste)",
                figure,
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

        if let Some(offline) = &self.offline {
            rows.push(SourceRow::new(
                "Offline checklist",
                format!("{} items in 3 buckets", offline.items.len()),
                "",
                offline.retrieved_at.clone(),
            ));
        }

        rows
    }

    /// Unique source locations, in first-seen order, for the Sources section.
    pub fn unique_sources(&self) -> Vec<SourceRow> {
        let mut seen = std::collections::HashSet::new();
        let mut unique = Vec::new();
        for row in self.source_rows() {
            let key = (
                row.source.clone(),
                row.url.clone(),
                row.retrieved_at.clone(),
            );
            if seen.insert(key) {
                unique.push(row);
            }
        }
        unique
    }

    /// Render `sources.csv`.
    pub fn sources_csv_string(&self) -> Result<String> {
        let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
        writer
            .write_record(["source", "figure", "url", "retrieved_at"])
            .map_err(csv_error)?;
        for row in self.source_rows() {
            writer
                .write_record([&row.source, &row.figure, &row.url, &row.retrieved_at])
                .map_err(csv_error)?;
        }
        let bytes = writer
            .into_inner()
            .map_err(|error| Error::Io(error.into_error()))?;
        String::from_utf8(bytes).map_err(|error| Error::BadInput(error.to_string()))
    }

    /// Render `data.json`, including derived source rows.
    pub fn to_json_pretty(&self) -> std::result::Result<String, serde_json::Error> {
        #[derive(Serialize)]
        struct JsonReport<'a> {
            #[serde(flatten)]
            data: &'a ReportData,
            sources: Vec<SourceRow>,
        }

        serde_json::to_string_pretty(&JsonReport {
            data: self,
            sources: self.source_rows(),
        })
    }

    /// Write all four files into `dir`.
    pub fn write(&self, dir: &Path) -> Result<ReportPaths> {
        std::fs::create_dir_all(dir)?;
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

        Ok(ReportPaths {
            markdown,
            html,
            json,
            sources,
        })
    }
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

fn market_source(source: &str) -> &str {
    match source {
        "fred" => "FRED",
        "zillow" => "Zillow",
        other => other,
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::build::build_stack;
    use crate::comps::{CompsOptions, CsvSource, analyze};
    use crate::offline::offline_report;
    use crate::sources::fema::{GeoPoint, parse_flood_body};
    use crate::town::deed::{DeedReport, parse_deed_paste};
    use crate::types::{MarketPoint, Parcel, Transfer};

    fn parcel() -> Parcel {
        Parcel {
            span: "999-999-10001".to_string(),
            town: "KILLINGTON".to_string(),
            address: "1 TEST ROAD".to_string(),
            owner: Some("SAMPLE OWNER ONE".to_string()),
            acres: Some(1.0),
            land_value: Some(50_000),
            improvement_value: Some(200_000),
            total_value: Some(250_000),
            gl_year: Some(2025),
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
        }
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

    fn flood() -> FloodReport {
        let point = GeoPoint {
            lon: -72.77890276461058,
            lat: 43.640012733356485,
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

    fn data() -> ReportData {
        ReportData {
            address: "1 Test Road, Killington, VT 05751".to_string(),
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
            market: Some(market()),
            build: Some(build_stack(1100, "custom", false, false).expect("build stack")),
            flood: Some(flood()),
            offline: Some(offline_report("1 Test Road, Killington, VT 05751").expect("offline")),
            offline_notes: std::collections::BTreeMap::new(),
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
        assert!(text.contains("551250"));
        assert!(text.contains("Zone X"));
        for section in [
            "## Sale history",
            "## Comps",
            "## Market",
            "## Build",
            "## Flood",
            "## Data not on the net",
            "## Sources",
            "## Limits",
        ] {
            assert!(text.contains(section), "missing {section}");
        }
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
    fn a_missing_comps_block_still_renders_its_gap_in_both_formats() {
        let mut data = data();
        data.comps = None;
        data.csv_path = None;
        let message = "No MLS CSV was given, so no comps were read.";
        data.gaps.push(ReportGap {
            section: "Comps".to_string(),
            message: message.to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains(&format!("- {message}")));
        assert!(html.contains(message));
    }

    fn deed_fixture() -> Vec<crate::town::deed::DeedRow> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/town/deed.tsv");
        parse_deed_paste(&std::fs::read_to_string(path).expect("fixture")).expect("deed rows")
    }

    #[test]
    fn a_not_queried_deed_report_carries_coverage_and_book_page() {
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

        let text = markdown::render(&data);

        assert!(text.contains("## Deed index"));
        assert!(text.contains("Not queried"));
        assert!(text.contains("1980-01-01"));
        assert!(text.contains("2026-10-07"));
        assert!(text.contains("100/1"));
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
    fn a_missing_town_record_renders_its_gap_in_both_formats() {
        let mut data = data();
        data.gaps.push(ReportGap {
            section: "Town assessment and tax".to_string(),
            message: "No town adapter is configured for EXAMPLE.".to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("No town adapter is configured for EXAMPLE."));
        assert!(html.contains("No town adapter is configured for EXAMPLE."));
    }

    #[test]
    fn a_failed_town_fetch_renders_the_error_gap_in_both_formats() {
        let mut data = data();
        data.gaps.push(ReportGap {
            section: "Town assessment and tax".to_string(),
            message: "HTTP 500 from https://example.test/listers".to_string(),
        });

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("HTTP 500 from https://example.test/listers"));
        assert!(html.contains("HTTP 500 from https://example.test/listers"));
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
    fn a_report_without_a_deed_paste_still_renders_the_deed_section() {
        let mut data = data();
        data.deed = None;
        data.deed_paste = None;

        let markdown = markdown::render(&data);

        assert!(markdown.contains("## Deed index"));
        assert!(markdown.contains("Not queried"));
        assert!(html::render(&data).contains("<h2>Deed index</h2>"));
    }

    #[test]
    fn an_unreadable_deed_paste_says_so() {
        let mut data = data();
        data.deed = None;
        data.deed_paste = Some("deed.tsv".to_string());

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("The deed paste could not be read."));
        assert!(html.contains("The deed paste could not be read."));
        assert!(!markdown.contains("Not queried. No RECORDhub deed index was supplied."));
    }

    #[test]
    fn offline_notes_render_under_their_numbered_items() {
        let mut data = data();
        data.offline_notes
            .insert(1, "Checked via WWDocs on 2026-12-01.".to_string());
        data.offline_notes
            .insert(15, "2026 grievance window closed 2026-06-05.".to_string());

        let markdown = markdown::render(&data);
        let html = html::render(&data);

        assert!(markdown.contains("- Note: Checked via WWDocs on 2026-12-01."));
        assert!(
            html.contains(
                "<div class=\"note\">Note: 2026 grievance window closed 2026-06-05.</div>"
            )
        );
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
    fn html_offline_items_keep_the_canonical_numbers() {
        let markdown = markdown::render(&data());
        let html = html::render(&data());

        assert_eq!(html.matches("<li value=").count(), 15);
        assert!(markdown.contains("2. **Well records and water tests**"));
        assert!(html.contains("<li value=\"2\"><strong>Well records and water tests</strong>"));
        assert!(markdown.contains("10. **Oil tank status**"));
        assert!(html.contains("<li value=\"10\"><strong>Oil tank status</strong>"));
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
            "market",
            "build",
            "flood",
            "offline",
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
            .filter_map(|line| line.split_once(':').map(|(key, _)| key.trim()))
            .collect();

        assert_eq!(keys, ["name", "description"]);
        assert!(!text.contains("/Users/"));
    }
}
