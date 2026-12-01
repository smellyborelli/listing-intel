//! Vermont parcel, E911, and property-transfer lookups via VCGI ArcGIS layers.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::types::{Parcel, ParcelReport, SourceRef, Transfer};

pub const PARCEL_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_VTPARCELS_WM_NOCACHE_v2/FeatureServer/1/query";
pub const E911_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Emergency_ESITE_point_SP_v1/FeatureServer/0/query";
pub const TRANSFER_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Cadastral_PTTR_point_WM_v1_view/FeatureServer/0/query";
pub const CENSUS_GEOCODER: &str =
    "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress";

const PARCEL_FIELDS: &str =
    "SPAN,TOWN,E911ADDR,ACRESGL,LAND_LV,IMPRV_LV,GLYEAR,OWNER1,OWNER2,PROPTYPE";
const E911_FIELDS: &str = "SPAN,PRIMARYADDRESS,TOWNNAME";
const TRANSFER_FIELDS: &str =
    "span,closeDate,ValPdOrTrn,TownBkNum,TownPgNum,prTxEx,TownGlCat,landSize,TownGlValu";
const FIXTURE_RETRIEVED_AT: &str = "2026-11-30";

const SUFFIX_EXPANSIONS: &[(&str, &str)] = &[
    ("LN", "LANE"),
    ("RD", "ROAD"),
    ("ST", "STREET"),
    ("AVE", "AVENUE"),
    ("DR", "DRIVE"),
    ("CT", "COURT"),
    ("PL", "PLACE"),
    ("TER", "TERRACE"),
];

/// One decoded HTTP response. The status is kept so `doctor` can print it.
#[derive(Debug, Clone)]
pub struct JsonResponse {
    pub status: u16,
    pub body: Value,
}

/// Minimal HTTP surface so offline tests can prove no request was made.
pub trait Transport {
    fn get_json(&self, url: &str) -> Result<JsonResponse>;
}

/// Production transport using a blocking rustls client.
pub struct HttpTransport {
    client: reqwest::blocking::Client,
}

impl HttpTransport {
    pub fn new() -> Result<Self> {
        // Measured 2026-12-01: FEMA NFHL and FRED reset the connection for
        // unknown user agents (HTTP 000) but return 200 for curl/8.7.1; VCGI
        // and Zillow accept it. One client serves VCGI, FEMA, and Census.
        let client = reqwest::blocking::Client::builder()
            .user_agent("curl/8.7.1")
            .http1_only()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(Error::Client)?;
        Ok(Self { client })
    }
}

impl Transport for HttpTransport {
    fn get_json(&self, url: &str) -> Result<JsonResponse> {
        let response = self
            .client
            .get(url)
            .send()
            .map_err(|source| Error::Network {
                url: url.to_string(),
                source,
            })?;
        let status = response.status().as_u16();
        if status >= 400 {
            return Err(Error::Http {
                status,
                url: url.to_string(),
            });
        }
        let body = response.json().map_err(|source| Error::Network {
            url: url.to_string(),
            source,
        })?;
        Ok(JsonResponse { status, body })
    }
}

/// Parcel lookup client. With a fixture directory it never touches the network.
pub struct VcgiClient<T: Transport> {
    transport: T,
    fixtures_dir: Option<PathBuf>,
    retrieved_at: String,
}

impl<T: Transport> VcgiClient<T> {
    pub fn online(transport: T) -> Self {
        Self {
            transport,
            fixtures_dir: None,
            retrieved_at: Utc::now().date_naive().to_string(),
        }
    }

    pub fn with_fixtures(transport: T, dir: impl Into<PathBuf>) -> Self {
        Self {
            transport,
            fixtures_dir: Some(dir.into()),
            retrieved_at: FIXTURE_RETRIEVED_AT.to_string(),
        }
    }

    pub fn is_offline(&self) -> bool {
        self.fixtures_dir.is_some()
    }

    /// Resolve an address to a parcel and its transfers.
    pub fn parcel(&self, address: &str, town: Option<&str>) -> Result<ParcelReport> {
        match &self.fixtures_dir {
            Some(dir) => self.parcel_offline(address, dir),
            None => self.parcel_online(address, town),
        }
    }

    fn get(&self, url: &str) -> Result<Value> {
        let response = self.transport.get_json(url)?;
        ensure_arcgis_ok(&response.body, url)?;
        Ok(response.body)
    }

    fn parcel_online(&self, address: &str, town: Option<&str>) -> Result<ParcelReport> {
        let forms = address_forms(address);
        if forms.is_empty() {
            return Err(Error::BadInput("address is empty".to_string()));
        }
        let town = town.map(normalize_town);
        let town = town.as_deref();

        // Exact parcel-layer matches first, raw spelling then suffix variant.
        for form in &forms {
            let url = parcel_lookup_url(form, town);
            let body = self.get(&url)?;
            if let Some(parcel) = parse_parcel_body(&body) {
                return self.report_for(parcel, vec![source(&url, &self.retrieved_at)]);
            }
        }

        // Fallback 1: E911 point, then the parcel row by SPAN.
        for form in &forms {
            let url = e911_lookup_url(form, town);
            let body = self.get(&url)?;
            if let Some(span) = parse_e911_span(&body) {
                let parcel_url = parcel_by_span_url(&span);
                let parcel_body = self.get(&parcel_url)?;
                if let Some(parcel) = parse_parcel_body(&parcel_body) {
                    return self.report_for(
                        parcel,
                        vec![
                            source(&url, &self.retrieved_at),
                            source(&parcel_url, &self.retrieved_at),
                        ],
                    );
                }
            }
        }

        // Fallback 2: coordinates only. Never guess a parcel from a point.
        let url = census_lookup_url(address);
        let body = self.get(&url)?;
        if let Some((lat, lon)) = parse_census_coords(&body) {
            return Err(Error::NoParcel {
                address: address.to_string(),
                lat,
                lon,
            });
        }
        Err(Error::NoParcelNoCoordinates {
            address: address.to_string(),
        })
    }

    fn report_for(&self, parcel: Parcel, mut sources: Vec<SourceRef>) -> Result<ParcelReport> {
        let (transfers, transfer_url) = self.fetch_transfers(&parcel.span)?;
        sources.push(source(&transfer_url, &self.retrieved_at));
        Ok(ParcelReport {
            parcel,
            transfers,
            sources,
        })
    }

    fn fetch_transfers(&self, span: &str) -> Result<(Vec<Transfer>, String)> {
        let url = transfer_lookup_url(span);
        let body = self.get(&url)?;
        Ok((parse_transfers_body(&body), url))
    }

    fn parcel_offline(&self, address: &str, dir: &Path) -> Result<ParcelReport> {
        let key = fixture_key(address).ok_or_else(|| Error::NoFixture(address.to_string()))?;
        let parcel_path = dir.join(format!("{key}_parcel.json"));
        let parcel_body = read_json(&parcel_path)?;
        let parcel =
            parse_parcel_body(&parcel_body).ok_or_else(|| Error::NoParcelNoCoordinates {
                address: address.to_string(),
            })?;

        let transfer_path = dir.join(format!("{key}_transfers.json"));
        let transfer_body = read_json(&transfer_path)?;
        let transfers = parse_transfers_body(&transfer_body);

        // Report the canonical live query URLs, not the scratch fixture paths.
        let parcel_url = parcel_lookup_url(&parcel.address, None);
        let transfer_url = transfer_lookup_url(&parcel.span);

        Ok(ParcelReport {
            parcel,
            transfers,
            sources: vec![
                source(&parcel_url, &self.retrieved_at),
                source(&transfer_url, &self.retrieved_at),
            ],
        })
    }
}

/// Check the three VCGI layers with a count-only query. `doctor --full` adds
/// FEMA, FRED, and Zillow in [`crate::sources::doctor_full`].
pub fn doctor<T: Transport>(transport: &T) -> Vec<DoctorCheck> {
    const LAYERS: [(&str, &str); 3] = [
        ("Parcels", PARCEL_LAYER),
        ("E911 points", E911_LAYER),
        ("Transfers", TRANSFER_LAYER),
    ];

    LAYERS
        .iter()
        .map(|(name, endpoint)| {
            let url = build_url(
                endpoint,
                &[("where", "1=1"), ("returnCountOnly", "true"), ("f", "json")],
            );
            json_check(name, transport, &url)
        })
        .collect()
}

/// Check one JSON endpoint that answers with HTTP 200 and no ArcGIS error.
pub(crate) fn json_check<T: Transport>(name: &str, transport: &T, url: &str) -> DoctorCheck {
    match transport.get_json(url) {
        Ok(response) => {
            let arcgis_error = response.body.get("error").is_some();
            let ok = response.status == 200 && !arcgis_error;
            DoctorCheck {
                name: name.to_string(),
                status: Some(response.status),
                ok,
                error: arcgis_error.then(|| "ArcGIS error object in response".to_string()),
            }
        }
        Err(Error::Http { status, .. }) => DoctorCheck {
            name: name.to_string(),
            status: Some(status),
            ok: false,
            error: Some(format!("HTTP {status}")),
        },
        Err(error) => DoctorCheck {
            name: name.to_string(),
            status: None,
            ok: false,
            error: Some(error.to_string()),
        },
    }
}

/// One row of the `doctor` report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorCheck {
    pub name: String,
    pub status: Option<u16>,
    pub ok: bool,
    pub error: Option<String>,
}

/// Uppercase, trim, collapse spaces, and drop periods and commas.
pub fn normalize_address(raw: &str) -> String {
    raw.chars()
        .map(|c| if c == '.' || c == ',' { ' ' } else { c })
        .collect::<String>()
        .to_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Candidate street forms: raw spelling first, then suffix variants.
pub fn address_forms(raw: &str) -> Vec<String> {
    let base = normalized_street(raw);
    if base.is_empty() {
        return Vec::new();
    }

    let mut forms = vec![base.clone()];
    if let Some(expanded) = replace_last_token(&base, SUFFIX_EXPANSIONS) {
        if expanded != base && !forms.contains(&expanded) {
            forms.push(expanded);
        }
    }
    let contracted: Vec<(&str, &str)> = SUFFIX_EXPANSIONS
        .iter()
        .map(|(short, long)| (*long, *short))
        .collect();
    if let Some(contracted) = replace_last_token(&base, &contracted) {
        if !forms.contains(&contracted) {
            forms.push(contracted);
        }
    }
    forms
}

fn normalized_street(raw: &str) -> String {
    let first = match raw.split_once(',') {
        Some((street, _)) => street,
        None => raw,
    };
    let normalized = normalize_address(first);
    if raw.contains(',') {
        normalized
    } else {
        strip_trailing_state_zip(&normalized)
    }
}

fn normalize_town(raw: &str) -> String {
    let normalized = normalize_address(raw);
    normalized
        .strip_suffix(" VT")
        .unwrap_or(&normalized)
        .to_string()
}

fn strip_trailing_state_zip(normalized: &str) -> String {
    let mut tokens: Vec<&str> = normalized.split_whitespace().collect();
    if tokens
        .last()
        .is_some_and(|token| token.len() == 5 && token.chars().all(|c| c.is_ascii_digit()))
    {
        tokens.pop();
    }
    if tokens.last().is_some_and(|token| *token == "VT") {
        tokens.pop();
    }
    tokens.join(" ")
}

fn replace_last_token(address: &str, map: &[(&str, &str)]) -> Option<String> {
    let (head, last) = address.rsplit_once(' ')?;
    let replacement = map
        .iter()
        .find(|(from, _)| *from == last)
        .map(|(_, to)| *to)?;
    Some(format!("{head} {replacement}"))
}

fn fixture_key(address: &str) -> Option<&'static str> {
    match normalized_street(address).as_str() {
        "1 TEST ROAD" => Some("sample"),
        "2 TEST ROAD" => Some("sample_b"),
        _ => None,
    }
}

fn parcel_lookup_url(form: &str, town: Option<&str>) -> String {
    let mut clause = format!("E911ADDR = '{}' AND PROPTYPE = 'PARCEL'", sql_escape(form));
    if let Some(town) = town {
        clause.push_str(&format!(" AND TOWN = '{}'", sql_escape(town)));
    }
    build_url(
        PARCEL_LAYER,
        &[
            ("where", clause.as_str()),
            ("outFields", PARCEL_FIELDS),
            ("returnGeometry", "false"),
            ("f", "json"),
        ],
    )
}

fn e911_lookup_url(form: &str, town: Option<&str>) -> String {
    let mut clause = format!("PRIMARYADDRESS = '{}'", sql_escape(form));
    if let Some(town) = town {
        clause.push_str(&format!(" AND TOWNNAME = '{}'", sql_escape(town)));
    }
    build_url(
        E911_LAYER,
        &[
            ("where", clause.as_str()),
            ("outFields", E911_FIELDS),
            ("returnGeometry", "false"),
            ("f", "json"),
        ],
    )
}

fn parcel_by_span_url(span: &str) -> String {
    let clause = format!("SPAN = '{}'", sql_escape(span));
    build_url(
        PARCEL_LAYER,
        &[
            ("where", clause.as_str()),
            ("outFields", PARCEL_FIELDS),
            ("returnGeometry", "false"),
            ("f", "json"),
        ],
    )
}

fn transfer_lookup_url(span: &str) -> String {
    // The transfer layer stores SPAN without hyphens even though the parcel
    // layer renders it as 999-999-10001. Strip separators for the exact match.
    let transfer_span = span.replace('-', "");
    let clause = format!("span = '{}'", sql_escape(&transfer_span));
    build_url(
        TRANSFER_LAYER,
        &[
            ("where", clause.as_str()),
            ("outFields", TRANSFER_FIELDS),
            ("orderByFields", "closeDate DESC"),
            ("f", "json"),
        ],
    )
}

fn census_lookup_url(address: &str) -> String {
    build_url(
        CENSUS_GEOCODER,
        &[
            ("address", address),
            ("benchmark", "Public_AR_Current"),
            ("format", "json"),
        ],
    )
}

fn build_url(endpoint: &str, params: &[(&str, &str)]) -> String {
    let mut url = String::from(endpoint);
    for (index, (key, value)) in params.iter().enumerate() {
        url.push(if index == 0 { '?' } else { '&' });
        url.push_str(&percent_encode(key));
        url.push('=');
        url.push_str(&percent_encode(value));
    }
    url
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn sql_escape(value: &str) -> String {
    value.replace('\'', "''")
}

fn ensure_arcgis_ok(body: &Value, url: &str) -> Result<()> {
    if let Some(error) = body.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("ArcGIS error");
        return Err(Error::BadResponse {
            url: url.to_string(),
            message: message.to_string(),
        });
    }
    Ok(())
}

fn parse_parcel_body(body: &Value) -> Option<Parcel> {
    let attrs = body
        .get("features")?
        .as_array()?
        .first()?
        .get("attributes")?;
    let span = string_field(attrs, "SPAN")?;
    let land_value = int_field(attrs, "LAND_LV");
    let improvement_value = int_field(attrs, "IMPRV_LV");
    // A missing component is unknown, not zero. Only a pair of reported
    // components supports a total.
    let total_value = match (land_value, improvement_value) {
        (Some(land), Some(improvement)) => Some(land + improvement),
        _ => None,
    };

    Some(Parcel {
        span,
        town: string_field(attrs, "TOWN").unwrap_or_default(),
        address: string_field(attrs, "E911ADDR").unwrap_or_default(),
        owner: owner_field(attrs),
        acres: f64_field(attrs, "ACRESGL"),
        land_value,
        improvement_value,
        total_value,
        gl_year: int_field(attrs, "GLYEAR").map(|value| value as i32),
    })
}

fn parse_e911_span(body: &Value) -> Option<String> {
    let attrs = body
        .get("features")?
        .as_array()?
        .first()?
        .get("attributes")?;
    // A null SPAN is a miss, not a parcel.
    string_field(attrs, "SPAN")
}

fn parse_census_coords(body: &Value) -> Option<(f64, f64)> {
    let coordinates = body
        .get("result")?
        .get("addressMatches")?
        .as_array()?
        .first()?
        .get("coordinates")?;
    let x = coordinates.get("x")?.as_f64()?;
    let y = coordinates.get("y")?.as_f64()?;
    Some((y, x))
}

fn parse_transfers_body(body: &Value) -> Vec<Transfer> {
    body.get("features")
        .and_then(Value::as_array)
        .map(|features| features.iter().filter_map(parse_transfer_feature).collect())
        .unwrap_or_default()
}

fn parse_transfer_feature(feature: &Value) -> Option<Transfer> {
    let attrs = feature.get("attributes")?;
    Some(Transfer {
        span: string_field(attrs, "span").unwrap_or_default(),
        close_date: attrs.get("closeDate").and_then(parse_date),
        price: attrs.get("ValPdOrTrn").and_then(parse_price),
        deed_book: string_field(attrs, "TownBkNum"),
        deed_page: string_field(attrs, "TownPgNum"),
        exemption: string_field(attrs, "prTxEx"),
        property_category: string_field(attrs, "TownGlCat"),
        acres: attrs.get("landSize").and_then(|value| value.as_f64()),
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
    })
}

fn parse_price(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let cleaned: String = text
                .chars()
                .filter(|c| !matches!(c, '$' | ',' | ' '))
                .collect();
            cleaned.parse().ok()
        }
        _ => None,
    }
}

fn parse_date(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => number.as_i64().and_then(millis_to_date),
        Value::String(text) => {
            let text = text.trim();
            if text.is_empty() {
                return None;
            }
            if let Ok(millis) = text.parse::<i64>() {
                return millis_to_date(millis);
            }
            if let Ok(datetime) = DateTime::parse_from_rfc3339(text) {
                return Some(datetime.date_naive().to_string());
            }
            if text.len() >= 10 {
                return NaiveDate::parse_from_str(&text[..10], "%Y-%m-%d")
                    .ok()
                    .map(|date| date.to_string());
            }
            None
        }
        _ => None,
    }
}

fn millis_to_date(millis: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp_millis(millis).map(|datetime| datetime.date_naive().to_string())
}

fn string_field(attrs: &Value, key: &str) -> Option<String> {
    let value = attrs.get(key)?.as_str()?.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn int_field(attrs: &Value, key: &str) -> Option<i64> {
    attrs.get(key).and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_f64().map(|number| number as i64))
    })
}

fn f64_field(attrs: &Value, key: &str) -> Option<f64> {
    attrs.get(key).and_then(Value::as_f64)
}

fn owner_field(attrs: &Value) -> Option<String> {
    match (string_field(attrs, "OWNER1"), string_field(attrs, "OWNER2")) {
        (Some(first), Some(second)) => Some(format!("{first} & {second}")),
        (Some(first), None) => Some(first),
        (None, Some(second)) => Some(second),
        (None, None) => None,
    }
}

fn source(url: &str, retrieved_at: &str) -> SourceRef {
    SourceRef {
        url: url.to_string(),
        retrieved_at: retrieved_at.to_string(),
    }
}

fn path_string(path: &Path) -> String {
    path.display().to_string()
}

fn read_json(path: &Path) -> Result<Value> {
    let text = std::fs::read_to_string(path)?;
    serde_json::from_str(&text).map_err(|error| Error::BadResponse {
        url: path_string(path),
        message: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use serde_json::json;

    use super::*;

    struct RecordingTransport {
        calls: Rc<Cell<usize>>,
    }

    impl Transport for RecordingTransport {
        fn get_json(&self, _url: &str) -> Result<JsonResponse> {
            self.calls.set(self.calls.get() + 1);
            Err(Error::BadInput("network disabled in test".to_string()))
        }
    }

    fn fixture_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/vcgi")
    }

    fn offline_client(calls: &Rc<Cell<usize>>) -> VcgiClient<RecordingTransport> {
        VcgiClient::with_fixtures(
            RecordingTransport {
                calls: Rc::clone(calls),
            },
            fixture_dir(),
        )
    }

    #[test]
    fn normalize_address_is_uppercase_without_punctuation() {
        assert_eq!(normalize_address("  1 test road., "), "1 TEST ROAD");
    }

    #[test]
    fn road_and_rd_both_reach_a_candidate() {
        let abbreviated = address_forms("1 Test Rd");
        let expanded = address_forms("1 Test Road");

        assert!(abbreviated.contains(&"1 TEST RD".to_string()));
        assert!(abbreviated.contains(&"1 TEST ROAD".to_string()));
        assert!(expanded.contains(&"1 TEST ROAD".to_string()));
        assert!(expanded.contains(&"1 TEST RD".to_string()));
    }

    #[test]
    fn sample_fixture_lookup_returns_span() {
        let calls = Rc::new(Cell::new(0));
        let report = offline_client(&calls)
            .parcel("1 Test Road, Killington, VT 05751", Some("Killington"))
            .unwrap();

        assert_eq!(report.parcel.span, "999-999-10001");
        assert_eq!(report.parcel.town, "KILLINGTON");
        assert_eq!(report.parcel.acres, Some(1.0));
        assert!(
            report
                .parcel
                .owner
                .as_deref()
                .unwrap_or_default()
                .contains("SAMPLE OWNER ONE")
        );
    }

    #[test]
    fn second_fixture_lookup_returns_span() {
        let calls = Rc::new(Cell::new(0));
        let report = offline_client(&calls)
            .parcel("2 Test Road, Killington, VT", Some("Killington"))
            .unwrap();

        assert_eq!(report.parcel.span, "999-999-10002");
        assert_eq!(report.parcel.town, "KILLINGTON");
        assert!(
            report
                .parcel
                .owner
                .as_deref()
                .unwrap_or_default()
                .contains("SAMPLE OWNER TWO")
        );
    }

    #[test]
    fn transfer_parse_returns_at_least_one_row() {
        let body = read_json(&fixture_dir().join("sample_transfers.json")).unwrap();
        let transfers = parse_transfers_body(&body);

        assert!(!transfers.is_empty());
        assert_eq!(transfers[0].close_date.as_deref(), Some("2020-01-01"));
        assert_eq!(transfers[0].price, Some(200_000.0));
        assert_eq!(transfers[0].deed_book.as_deref(), Some("100"));
        assert_eq!(transfers[0].deed_page.as_deref(), Some("1"));
        assert_eq!(transfers[0].source, "vcgi");
    }

    #[test]
    fn price_parses_number_and_numeric_string() {
        assert_eq!(parse_price(&json!(200_000)), Some(200_000.0));
        assert_eq!(parse_price(&json!("200000")), Some(200_000.0));
        assert_eq!(parse_price(&json!("$200,000")), Some(200_000.0));
    }

    #[test]
    fn date_parses_epoch_millis_and_iso_string() {
        assert_eq!(
            parse_date(&json!(1_577_836_800_000_i64)),
            Some("2020-01-01".to_string())
        );
        assert_eq!(
            parse_date(&json!("2025-01-03")),
            Some("2025-01-03".to_string())
        );
        assert_eq!(
            parse_date(&json!("2025-01-03T00:00:00Z")),
            Some("2025-01-03".to_string())
        );
    }

    #[test]
    fn offline_mode_makes_no_http_request() {
        let calls = Rc::new(Cell::new(0));
        let report = offline_client(&calls)
            .parcel("1 Test Road, Killington, VT 05751", None)
            .unwrap();

        assert_eq!(report.parcel.span, "999-999-10001");
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn parcel_query_is_exact_match_only() {
        let url = parcel_lookup_url("1 TEST ROAD", Some("KILLINGTON"));

        assert!(!url.to_uppercase().contains("LIKE"));
        assert!(url.contains("E911ADDR"));
    }

    #[test]
    fn a_null_component_leaves_the_total_unknown_not_zero() {
        let body = json!({
            "features": [{
                "attributes": {
                    "SPAN": "999-999-10001",
                    "LAND_LV": null,
                    "IMPRV_LV": 50_000
                }
            }]
        });
        let parcel = parse_parcel_body(&body).expect("parcel");

        assert_eq!(parcel.land_value, None);
        assert_eq!(parcel.improvement_value, Some(50_000));
        assert_eq!(parcel.total_value, None);
    }

    #[test]
    fn two_reported_zero_components_still_make_a_zero_total() {
        let body = json!({
            "features": [{
                "attributes": {
                    "SPAN": "999-999-10001",
                    "LAND_LV": 0,
                    "IMPRV_LV": 0
                }
            }]
        });
        let parcel = parse_parcel_body(&body).expect("parcel");

        assert_eq!(parcel.land_value, Some(0));
        assert_eq!(parcel.improvement_value, Some(0));
        assert_eq!(parcel.total_value, Some(0));
    }
}
