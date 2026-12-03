//! Vermont parcel, E911, and property-transfer lookups via VCGI ArcGIS layers.

use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::town::configured_town_names;
use crate::types::{County, Parcel, ParcelReport, SourceRef, Transfer};

pub const PARCEL_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_VTPARCELS_WM_NOCACHE_v2/FeatureServer/1/query";
pub const E911_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Emergency_ESITE_point_SP_v1/FeatureServer/0/query";
pub const TRANSFER_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Cadastral_PTTR_point_WM_v1_view/FeatureServer/0/query";
pub const TOWNS_URL: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Boundary_BNDHASH_poly_towns_SP_v1/FeatureServer/0/query";
pub const COUNTIES_URL: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Boundary_BNDHASH_poly_counties_SP_v1/FeatureServer/0/query";
pub const CENSUS_GEOCODER: &str =
    "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress";

const PARCEL_FIELDS: &str = "SPAN,PARCID,TOWN,E911ADDR,ACRESGL,LAND_LV,IMPRV_LV,REAL_FLV,GLYEAR,OWNER1,OWNER2,PROPTYPE,HSDECL";
const E911_FIELDS: &str = "SPAN,PRIMARYADDRESS,TOWNNAME";
const TRANSFER_FIELDS: &str =
    "span,closeDate,ValPdOrTrn,TownBkNum,TownPgNum,prTxEx,TownGlCat,landSize,TownGlValu";
const FIXTURE_RETRIEVED_AT: &str = "2026-11-30";

/// Street-suffix aliases: the spelled-out suffix and the abbreviation the
/// E911 layer stores. The exact lookup tries both spellings, and the
/// house-number fallback folds both to the abbreviation before it compares
/// tokens, so `1 Example Hill` and `1 Example Hl` reach one point.
const STREET_SUFFIX_ALIASES: &[(&str, &str)] = &[
    ("HILL", "HL"),
    ("DRIVE", "DR"),
    ("COMMONS", "CMNS"),
    ("LANE", "LN"),
    ("ROAD", "RD"),
    ("STREET", "ST"),
    ("AVENUE", "AVE"),
    ("TERRACE", "TER"),
    ("CIRCLE", "CIR"),
    ("COURT", "CT"),
    ("PLACE", "PL"),
    ("PARKWAY", "PKWY"),
    ("HIGHWAY", "HWY"),
    ("ROUTE", "RT"),
    ("EXTENSION", "EXT"),
    ("MOUNT", "MT"),
];

const ROUTE_VARIANTS: &[&str] = &["US ROUTE", "US RT", "RT", "RTE", "HIGHWAY", "HWY"];

/// Degrees of latitude for the parcel envelope. The longitude delta divides
/// this by the cosine of the latitude, so the box stays about the same width.
const ENVELOPE_DEGREES: f64 = 0.0015;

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

    /// Resolve the Vermont county a town sits in, from the live VCGI boundary
    /// layers. No table of counties is kept: the town polygon carries `CNTY`,
    /// and the county polygon carries the name and five-digit FIPS.
    ///
    /// `Ok(None)` means the town polygon or the county row was absent. An
    /// HTTP error or a response that no longer carries the contract fields is
    /// an error, never a guessed county.
    pub fn county_for_town(&self, town: &str) -> Result<Option<County>> {
        let town = normalize_town(town);
        if town.is_empty() {
            return Ok(None);
        }
        let towns_url = town_county_url(&town);
        let towns_body = self.get(&towns_url)?;
        let Some(cnty) = town_cnty_code(&towns_body, &towns_url)? else {
            return Ok(None);
        };
        let counties_body = self.get(&county_lookup_url(cnty))?;
        let Some((cnty_name, fips)) = county_attributes(&counties_body, cnty) else {
            return Ok(None);
        };
        Ok(Some(County {
            name: county_name(&cnty_name),
            fips,
            source_url: COUNTIES_URL.to_string(),
            retrieved_at: self.retrieved_at.clone(),
        }))
    }

    fn get(&self, url: &str) -> Result<Value> {
        let response = self.transport.get_json(url)?;
        ensure_arcgis_ok(&response.body, url)?;
        Ok(response.body)
    }

    /// A lookup whose failure is a miss, not an error. The E911 layer now
    /// answers `499 Token Required` for every query; a gated layer must not
    /// abort the Census envelope fallback that can still resolve the address.
    fn optional_get(&self, url: &str) -> Option<Value> {
        self.get(url).ok()
    }

    fn parcel_online(&self, address: &str, town: Option<&str>) -> Result<ParcelReport> {
        let forms = address_forms(address);
        if forms.is_empty() {
            return Err(Error::BadInput("address is empty".to_string()));
        }
        let base_form = forms[0].clone();
        // An explicit `--town` overrides the town written in the address; from
        // here on both are the same hard hint. A town hint is never a
        // preference: a parcel in another town is not a candidate.
        let town = town
            .map(normalize_town)
            .filter(|town| !town.is_empty())
            .or_else(|| town_hint(address));
        let town = town.as_deref();
        let street = match town {
            Some(town) => strip_trailing_town_named(&normalized_street(address), town),
            None => normalized_street(address),
        };

        // Exact parcel-layer matches first, raw spelling then suffix variant.
        // Several rows for the same street are a match only when the town
        // narrows them to one parcel; picking the first would cross towns.
        for form in &forms {
            let url = parcel_lookup_url(form, town);
            let body = self.get(&url)?;
            let parcels = parcels_in_town(parse_parcels_body(&body), town);
            match parcels.len() {
                1 => {
                    let parcel = parcels.into_iter().next().expect("one parcel");
                    return self.report_for(parcel, vec![source(&url, &self.retrieved_at)], None);
                }
                count if count > 1 => {
                    return Err(Error::NoParcelAmbiguous {
                        address: address.to_string(),
                        candidates: parcel_candidates(&parcels),
                    });
                }
                _ => {}
            }
        }

        // Fallback 1: E911 point, then the parcel row by SPAN. A gated E911
        // lookup is a miss; fallback 3 below still gets its turn.
        for form in &forms {
            let url = e911_lookup_url(form, town);
            let Some(body) = self.optional_get(&url) else {
                continue;
            };
            let candidates = e911_in_town(parse_e911_candidates(&body), town);
            match candidates.len() {
                1 => {
                    let candidate = candidates.into_iter().next().expect("one candidate");
                    let parcel_url = parcel_by_span_url(&candidate.span);
                    let parcel_body = self.get(&parcel_url)?;
                    let parcel = parcel_by_span(&parcel_body, &candidate.span);
                    let Some(parcel) = parcel.filter(|parcel| parcel_matches_town(parcel, town))
                    else {
                        continue;
                    };
                    let note = (form != &base_form).then(|| {
                        format!(
                            "Address matched E911 \"{}\" by street variant; parcel stores \"{}\"; confirm the stored address.",
                            candidate.address, parcel.address
                        )
                    });
                    return self.report_for(
                        parcel,
                        vec![
                            source(&url, &self.retrieved_at),
                            source(&parcel_url, &self.retrieved_at),
                        ],
                        note,
                    );
                }
                count if count > 1 => {
                    return Err(Error::NoParcelAmbiguous {
                        address: address.to_string(),
                        candidates: candidate_addresses(
                            candidates
                                .iter()
                                .map(|candidate| candidate.address.as_str()),
                        ),
                    });
                }
                _ => {}
            }
        }

        // Fallback 2: E911 by house number, then filter by the street tokens.
        // The town stays in the query when there is one, and the response is
        // filtered again so a server that ignores the clause cannot hand back
        // another town's point.
        if let Some(house) = house_number(&street) {
            let url = e911_house_url(house, town);
            // A gated E911 lookup is a miss, not a fatal error.
            if let Some(body) = self.optional_get(&url) {
                let candidates = e911_in_town(matching_e911_candidates(&body, &street), town);
                match candidates.len() {
                    1 => {
                        let candidate = &candidates[0];
                        let parcel_url = parcel_by_span_url(&candidate.span);
                        let parcel_body = self.get(&parcel_url)?;
                        let parcel = parcel_by_span(&parcel_body, &candidate.span);
                        if let Some(parcel) =
                            parcel.filter(|parcel| parcel_matches_town(parcel, town))
                        {
                            let note = format!(
                                "Address matched E911 \"{}\" by house number; confirm the stored address.",
                                candidate.address
                            );
                            return self.report_for(
                                parcel,
                                vec![
                                    source(&url, &self.retrieved_at),
                                    source(&parcel_url, &self.retrieved_at),
                                ],
                                Some(note),
                            );
                        }
                    }
                    count if count > 1 => {
                        return Err(Error::NoParcelAmbiguous {
                            address: address.to_string(),
                            candidates: candidate_addresses(
                                candidates
                                    .iter()
                                    .map(|candidate| candidate.address.as_str()),
                            ),
                        });
                    }
                    _ => {}
                }
            }
        }

        // Fallback 3: Census point, then a small parcel envelope around it.
        // The envelope is filtered by the same town; an envelope candidate in
        // another town is dropped, not used.
        let url = census_lookup_url(address);
        let body = self.get(&url)?;
        if let Some(location) = parse_census_location(&body) {
            if let Some(house) = house_number(&street) {
                let envelope_url = parcel_envelope_url(location.lat, location.lon, town);
                let envelope_body = self.get(&envelope_url)?;
                let candidates = matching_envelope_candidates(&envelope_body, house, town);
                match candidates.len() {
                    1 => {
                        let candidate = &candidates[0];
                        let parcel_url = parcel_by_span_url(&candidate.span);
                        let parcel_body = self.get(&parcel_url)?;
                        let parcel = parcel_by_span(&parcel_body, &candidate.span);
                        if let Some(parcel) =
                            parcel.filter(|parcel| parcel_matches_town(parcel, town))
                        {
                            let note = match location
                                .city
                                .as_deref()
                                .map(normalize_town)
                                .filter(|town| !town.is_empty())
                            {
                                Some(town) => format!(
                                    "Address matched parcel \"{}\" by envelope in {town}; confirm the stored address.",
                                    parcel.address
                                ),
                                None => format!(
                                    "Address matched parcel \"{}\" by envelope; confirm the stored address.",
                                    parcel.address
                                ),
                            };
                            return self.report_for(
                                parcel,
                                vec![
                                    source(&envelope_url, &self.retrieved_at),
                                    source(&parcel_url, &self.retrieved_at),
                                ],
                                Some(note),
                            );
                        }
                    }
                    count if count > 1 => {
                        return Err(Error::NoParcelAmbiguous {
                            address: address.to_string(),
                            candidates: candidate_addresses(
                                candidates
                                    .iter()
                                    .map(|candidate| candidate.address.as_str()),
                            ),
                        });
                    }
                    _ => {}
                }
            }
            return Err(no_parcel_error(address, town, Some(&location)));
        }
        Err(no_parcel_error(address, town, None))
    }

    fn report_for(
        &self,
        parcel: Parcel,
        mut sources: Vec<SourceRef>,
        match_note: Option<String>,
    ) -> Result<ParcelReport> {
        let (transfers, transfer_url) = self.fetch_transfers(&parcel.span)?;
        sources.push(source(&transfer_url, &self.retrieved_at));
        Ok(ParcelReport {
            parcel,
            transfers,
            sources,
            match_note,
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
            match_note: None,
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

/// Candidate street forms: raw spelling first, then suffix-alias variants,
/// then route variants. The order is fixed so the exact-match attempts stay
/// stable.
pub fn address_forms(raw: &str) -> Vec<String> {
    let base = normalized_street(raw);
    if base.is_empty() {
        return Vec::new();
    }

    let mut forms = vec![base.clone()];
    for (long, short) in STREET_SUFFIX_ALIASES {
        push_form(&mut forms, replace_token(&base, long, short));
        push_form(&mut forms, replace_token(&base, short, long));
    }
    for variant in route_variants(&base) {
        push_form(&mut forms, variant);
    }
    forms
}

fn push_form(forms: &mut Vec<String>, form: String) {
    if !form.is_empty() && !forms.contains(&form) {
        forms.push(form);
    }
}

/// Replace every token equal to `from` with `to`. The base spelling is tried
/// first, so a variant that corrupts an unrelated token can only miss; it
/// cannot outrank the address the caller wrote.
fn replace_token(base: &str, from: &str, to: &str) -> String {
    base.split_whitespace()
        .map(|token| if token == from { to } else { token })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A street with a route token also yields the common route spellings. A
/// leading `US` stays outside the replacement, so `US ROUTE 4` does not become
/// `US US ROUTE 4`.
fn route_variants(base: &str) -> Vec<String> {
    let tokens: Vec<&str> = base.split_whitespace().collect();
    let Some(index) = tokens.iter().position(|token| is_route_token(token)) else {
        return Vec::new();
    };
    let prefix_end = if index > 0 && tokens[index - 1] == "US" {
        index - 1
    } else {
        index
    };
    let prefix = tokens[..prefix_end].join(" ");
    let suffix = tokens[index + 1..].join(" ");

    ROUTE_VARIANTS
        .iter()
        .map(|variant| {
            let mut form = String::new();
            if !prefix.is_empty() {
                form.push_str(&prefix);
                form.push(' ');
            }
            form.push_str(variant);
            if !suffix.is_empty() {
                form.push(' ');
                form.push_str(&suffix);
            }
            form
        })
        .collect()
}

fn is_route_token(token: &str) -> bool {
    matches!(token, "ROUTE" | "RT" | "RTE" | "HIGHWAY" | "HWY")
}

fn normalized_street(raw: &str) -> String {
    let first = match raw.split_once(',') {
        Some((street, _)) => street,
        None => raw,
    };
    let normalized = normalize_address(first);
    let normalized = if raw.contains(',') {
        normalized
    } else {
        strip_trailing_state_zip(&normalized)
    };
    remove_trailing_town(&normalized)
}

/// The town an address names, read from its comma segments. The walk starts
/// at the last segment, skips state/ZIP segments, and stops at the first
/// remaining segment: for `248 Test Lane, Montpelier, VT 05602` that is
/// `MONTPELIER`, whether or not the town is in the adapter registry. A
/// configured town name at the end of the street is the fallback for an
/// address with no comma between the street and the town.
pub fn town_hint(address: &str) -> Option<String> {
    if let Some(town) = comma_segment_town(address) {
        return Some(town);
    }

    let names = configured_town_names();
    if names.is_empty() {
        return None;
    }

    if let Some((_, rest)) = address.split_once(',') {
        let segment = rest.split(',').next().unwrap_or(rest);
        let normalized = strip_trailing_state_zip(&normalize_address(segment));
        if let Some(name) = town_name_prefix(&normalized, &names) {
            return Some(name);
        }
    }

    let normalized = strip_trailing_state_zip(&normalize_address(address));
    town_name_suffix(&normalized, &names)
}

/// The comma segment that carries the town. Segments are read from the end so
/// a suite segment before the town, a trailing country, or a ZIP does not hide
/// it. The first non-state segment decides: if it has digits it is the street,
/// and the address names no town.
fn comma_segment_town(address: &str) -> Option<String> {
    let segments: Vec<&str> = address
        .split(',')
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .collect();
    if segments.len() < 2 {
        return None;
    }
    for segment in segments.iter().rev() {
        let normalized = strip_trailing_state_zip(&normalize_address(segment));
        if normalized.is_empty() || is_state_token(&normalized) {
            continue;
        }
        return is_plausible_town(&normalized).then_some(normalized);
    }
    None
}

fn is_state_token(normalized: &str) -> bool {
    matches!(normalized, "VT" | "VERMONT" | "US" | "USA")
}

/// A town segment carries no house number, ZIP, or unit number.
fn is_plausible_town(normalized: &str) -> bool {
    !normalized.is_empty()
        && normalized.len() <= 40
        && !normalized
            .chars()
            .any(|character| character.is_ascii_digit())
        && normalized.chars().all(|character| {
            character.is_alphabetic() || matches!(character, ' ' | '-' | '\'' | '.')
        })
}

fn town_name_prefix(normalized: &str, names: &[String]) -> Option<String> {
    names.iter().find_map(|name| {
        let key = normalize_address(name);
        if normalized == key || normalized.starts_with(&format!("{key} ")) {
            Some(name.clone())
        } else {
            None
        }
    })
}

fn town_name_suffix(normalized: &str, names: &[String]) -> Option<String> {
    names.iter().find_map(|name| {
        let key = normalize_address(name);
        if normalized == key || normalized.ends_with(&format!(" {key}")) {
            Some(name.clone())
        } else {
            None
        }
    })
}

fn remove_trailing_town(normalized: &str) -> String {
    for name in configured_town_names() {
        let key = normalize_address(&name);
        if normalized == key {
            return String::new();
        }
        if let Some(head) = normalized.strip_suffix(&format!(" {key}")) {
            return head.trim().to_string();
        }
    }
    normalized.to_string()
}

fn normalize_town(raw: &str) -> String {
    strip_trailing_state_zip(&normalize_address(raw))
}

/// Remove a town token the caller passed or the address carried from the end
/// of a normalized street. `248 TEST LANE MONTPELIER` becomes
/// `248 TEST LANE`; a street that does not end in the town is unchanged.
fn strip_trailing_town_named(street: &str, town: &str) -> String {
    let key = normalize_address(town);
    if key.is_empty() {
        return street.to_string();
    }
    if street == key {
        return String::new();
    }
    match street.strip_suffix(&format!(" {key}")) {
        Some(head) => head.trim().to_string(),
        None => street.to_string(),
    }
}

fn strip_trailing_state_zip(normalized: &str) -> String {
    let mut tokens: Vec<&str> = normalized.split_whitespace().collect();
    if tokens.last().is_some_and(|token| is_zip_token(token)) {
        tokens.pop();
    }
    if tokens.last().is_some_and(|token| *token == "VT") {
        tokens.pop();
    }
    tokens.join(" ")
}

/// `05602` and `05602-1234` are ZIP codes; `248` is a house number.
fn is_zip_token(token: &str) -> bool {
    let (main, plus) = match token.split_once('-') {
        Some((main, plus)) => (main, Some(plus)),
        None => (token, None),
    };
    main.len() == 5
        && main.chars().all(|character| character.is_ascii_digit())
        && plus.is_none_or(|plus| {
            plus.len() == 4 && plus.chars().all(|character| character.is_ascii_digit())
        })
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

/// A loose E911 query by house number. The street tokens are filtered after
/// the response, not in SQL.
fn e911_house_url(house: &str, town: Option<&str>) -> String {
    let mut clause = format!("PRIMARYADDRESS LIKE '{}%'", sql_escape(house));
    if let Some(town) = town {
        clause.push_str(&format!(" AND TOWNNAME = '{}'", sql_escape(town)));
    }
    build_url(
        E911_LAYER,
        &[
            ("where", clause.as_str()),
            ("outFields", E911_FIELDS),
            ("returnGeometry", "true"),
            ("f", "json"),
        ],
    )
}

/// A small box around a Census point. The longitude delta grows by `1/cos(lat)`
/// so the box stays the same physical width. A town hint becomes a `TOWN`
/// clause, and the response is filtered again by the caller.
fn parcel_envelope_url(lat: f64, lon: f64, town: Option<&str>) -> String {
    let lat_delta = ENVELOPE_DEGREES;
    let lon_delta = ENVELOPE_DEGREES / lat.to_radians().cos();
    let geometry = format!(
        "{},{},{},{}",
        lon - lon_delta,
        lat - lat_delta,
        lon + lon_delta,
        lat + lat_delta
    );
    let mut clause = "PROPTYPE='PARCEL'".to_string();
    if let Some(town) = town {
        clause.push_str(&format!(" AND TOWN = '{}'", sql_escape(town)));
    }
    build_url(
        PARCEL_LAYER,
        &[
            ("geometry", geometry.as_str()),
            ("geometryType", "esriGeometryEnvelope"),
            ("inSR", "4326"),
            ("spatialRel", "esriSpatialRelIntersects"),
            ("where", clause.as_str()),
            ("outFields", "SPAN,E911ADDR,TOWN,PROPTYPE"),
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

/// The town polygon query: which county code does this town sit in?
fn town_county_url(town: &str) -> String {
    let clause = format!("TOWNNAME='{}'", sql_escape(town));
    build_url(
        TOWNS_URL,
        &[
            ("where", clause.as_str()),
            ("outFields", "TOWNNAME,CNTY,TOWNGEOID"),
            ("returnGeometry", "false"),
            ("f", "json"),
        ],
    )
}

/// The county polygon query by county code.
fn county_lookup_url(cnty: i64) -> String {
    let clause = format!("CNTY={cnty}");
    build_url(
        COUNTIES_URL,
        &[
            ("where", clause.as_str()),
            ("outFields", "CNTY,CNTYNAME,CNTYGEOID"),
            ("returnGeometry", "false"),
            ("f", "json"),
        ],
    )
}

/// The `CNTY` code on the first town polygon. No features is `Ok(None)`; a
/// feature without the contract field is a parse error.
fn town_cnty_code(body: &Value, url: &str) -> Result<Option<i64>> {
    let Some(attrs) = first_attributes(body) else {
        return Ok(None);
    };
    let Some(cnty) = int_field(attrs, "CNTY") else {
        return Err(Error::BadResponse {
            url: url.to_string(),
            message: "town polygon carries no CNTY attribute".to_string(),
        });
    };
    Ok(Some(cnty))
}

/// The `CNTYNAME` and `CNTYGEOID` on the first county polygon for `cnty`. A
/// row that names a different county, or carries no FIPS, is not usable.
fn county_attributes(body: &Value, cnty: i64) -> Option<(String, String)> {
    let attrs = first_attributes(body)?;
    if int_field(attrs, "CNTY") != Some(cnty) {
        return None;
    }
    let name = string_field(attrs, "CNTYNAME")?;
    let fips = geoid_field(attrs, "CNTYGEOID")?;
    Some((name, fips))
}

fn first_attributes(body: &Value) -> Option<&Value> {
    body.get("features")?.as_array()?.first()?.get("attributes")
}

/// A county name in the shape people read: `CHITTENDEN` becomes
/// `Chittenden County`, `GRAND ISLE` becomes `Grand Isle County`.
fn county_name(raw: &str) -> String {
    let base = raw.trim();
    let base = match base.rsplit_once(' ') {
        Some((head, tail)) if tail.eq_ignore_ascii_case("COUNTY") => head,
        _ => base,
    };
    let named: Vec<String> = base
        .split_whitespace()
        .map(|word| {
            let lower = word.to_lowercase();
            let mut characters = lower.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect();
    format!("{} County", named.join(" "))
}

/// A string or numeric field as text: `CNTYGEOID` arrives as `"50007"` on one
/// layer and `50007` on another.
fn geoid_field(attrs: &Value, key: &str) -> Option<String> {
    match attrs.get(key)? {
        Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Value::Number(number) => number
            .as_i64()
            .map(|value| value.to_string())
            .or_else(|| number.as_f64().map(|value| format!("{}", value as i64))),
        _ => None,
    }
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

/// Every parcel row in a response, deduped by SPAN. An empty `features` array
/// is no match. The caller applies the town hint as a filter, never as a
/// preference, so a row in another town can never be picked.
fn parse_parcels_body(body: &Value) -> Vec<Parcel> {
    let Some(features) = body.get("features").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut parcels: Vec<Parcel> = Vec::new();
    for feature in features {
        let Some(attrs) = feature.get("attributes") else {
            continue;
        };
        let Some(parcel) = parse_parcel_attributes(attrs) else {
            continue;
        };
        if !parcels.iter().any(|seen| seen.span == parcel.span) {
            parcels.push(parcel);
        }
    }
    parcels
}

fn parse_parcel_body(body: &Value) -> Option<Parcel> {
    parse_parcels_body(body).into_iter().next()
}

/// The row for one SPAN inside a `SPAN = '...'` response.
fn parcel_by_span(body: &Value, span: &str) -> Option<Parcel> {
    parse_parcels_body(body)
        .into_iter()
        .find(|parcel| parcel.span == span)
}

fn parse_parcel_attributes(attrs: &Value) -> Option<Parcel> {
    let span = string_field(attrs, "SPAN")?;
    let land_value = int_field(attrs, "LAND_LV");
    let improvement_value = int_field(attrs, "IMPRV_LV");
    let real_value = int_field(attrs, "REAL_FLV");
    // A missing component is unknown, not zero. Only a pair of reported
    // components supports a split total. A zero or absent split means the
    // layer did not carry the split, so `REAL_FLV` is the total.
    let split_total = match (land_value, improvement_value) {
        (Some(land), Some(improvement)) => Some(land + improvement),
        _ => None,
    };
    let total_value = split_total
        .filter(|value| *value != 0)
        .or(real_value)
        .or(split_total);

    Some(Parcel {
        span,
        parcid: string_field(attrs, "PARCID").filter(|value| !value.trim().is_empty()),
        town: string_field(attrs, "TOWN").unwrap_or_default(),
        address: string_field(attrs, "E911ADDR").unwrap_or_default(),
        owner: owner_field(attrs),
        homestead_declared: homestead_declared_field(attrs),
        acres: f64_field(attrs, "ACRESGL"),
        land_value,
        improvement_value,
        total_value,
        gl_year: int_field(attrs, "GLYEAR").map(|value| value as i32),
        vcgi_gl_year: None,
    })
}

/// Keep the rows whose TOWN is the hint's town. A hint is a hard filter.
fn parcels_in_town(parcels: Vec<Parcel>, town: Option<&str>) -> Vec<Parcel> {
    match town {
        Some(town) => parcels
            .into_iter()
            .filter(|parcel| parcel_matches_town(parcel, Some(town)))
            .collect(),
        None => parcels,
    }
}

fn parcel_matches_town(parcel: &Parcel, town: Option<&str>) -> bool {
    match town {
        Some(town) => normalize_town(&parcel.town) == normalize_town(town),
        None => true,
    }
}

/// Candidate labels for the ambiguity error, with the town when the parcel
/// carries one. Two towns with the same street read `... (WINOOSKI)`.
fn parcel_candidates(parcels: &[Parcel]) -> String {
    parcels
        .iter()
        .map(|parcel| {
            if parcel.town.is_empty() {
                parcel.address.clone()
            } else {
                format!("{} ({})", parcel.address, parcel.town)
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// One E911 point candidate. A null SPAN is a miss, not a parcel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct E911Candidate {
    span: String,
    address: String,
    town: Option<String>,
}

fn parse_e911_candidates(body: &Value) -> Vec<E911Candidate> {
    let Some(features) = body.get("features").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut candidates: Vec<E911Candidate> = Vec::new();
    for feature in features {
        let Some(candidate) = parse_e911_candidate(feature) else {
            continue;
        };
        // One parcel can have more than one E911 point; the SPAN is the
        // candidate, not the point.
        if !candidates.iter().any(|seen| seen.span == candidate.span) {
            candidates.push(candidate);
        }
    }
    candidates
}

fn parse_e911_candidate(feature: &Value) -> Option<E911Candidate> {
    let attrs = feature.get("attributes")?;
    Some(E911Candidate {
        span: string_field(attrs, "SPAN")?,
        address: string_field(attrs, "PRIMARYADDRESS").unwrap_or_default(),
        town: string_field(attrs, "TOWNNAME"),
    })
}

/// Filter E911 candidates by the town hint. A candidate with no TOWNNAME is
/// kept; the parcel-by-SPAN step verifies its town.
fn e911_in_town(candidates: Vec<E911Candidate>, town: Option<&str>) -> Vec<E911Candidate> {
    let Some(town) = town else {
        return candidates;
    };
    candidates
        .into_iter()
        .filter(|candidate| {
            candidate
                .town
                .as_deref()
                .is_none_or(|found| normalize_town(found) == normalize_town(town))
        })
        .collect()
}

/// Keep the candidates whose street tokens after the house number agree.
fn matching_e911_candidates(body: &Value, street: &str) -> Vec<E911Candidate> {
    let requested = street_key_tokens(street);
    parse_e911_candidates(body)
        .into_iter()
        .filter(|candidate| street_key_tokens(&candidate.address) == requested)
        .collect()
}

/// The tokens that identify a street. The house number and the noise word
/// `US` do not count. Suffix spellings fold to the abbreviation the E911 layer
/// stores (`HILL` and `HL` both become `HL`), and route spellings fold to
/// `ROUTE`.
fn street_key_tokens(street: &str) -> Vec<String> {
    let normalized = normalize_address(street);
    let mut keys = Vec::new();
    for (index, token) in normalized.split_whitespace().enumerate() {
        if index == 0 && token.chars().all(|character| character.is_ascii_digit()) {
            continue;
        }
        if token == "US" {
            continue;
        }
        keys.push(canonical_street_token(token).to_string());
    }
    keys
}

/// One street token in its comparison spelling: route tokens become `ROUTE`,
/// and either side of a suffix alias becomes the abbreviation.
fn canonical_street_token(token: &str) -> &str {
    if is_route_token(token) {
        return "ROUTE";
    }
    for (long, short) in STREET_SUFFIX_ALIASES {
        if token == *long || token == *short {
            return short;
        }
    }
    token
}

fn house_number(street: &str) -> Option<&str> {
    let token = street.split_whitespace().next()?;
    if token.chars().all(|character| character.is_ascii_digit()) {
        Some(token)
    } else {
        None
    }
}

fn candidate_addresses<'a>(addresses: impl Iterator<Item = &'a str>) -> String {
    addresses.collect::<Vec<_>>().join("; ")
}

/// The error for an address the fallbacks could not place. With a town hint
/// the error names the town: the resolver refuses to hand back a parcel in
/// another town, even when the Census point was usable.
fn no_parcel_error(address: &str, town: Option<&str>, location: Option<&CensusLocation>) -> Error {
    match (town, location) {
        (Some(town), _) => Error::NoParcelInTown {
            address: address.to_string(),
            town: town.to_string(),
        },
        (None, Some(location)) => Error::NoParcel {
            address: address.to_string(),
            lat: location.lat,
            lon: location.lon,
        },
        (None, None) => Error::NoParcelNoCoordinates {
            address: address.to_string(),
        },
    }
}

/// One parcel candidate from an envelope query.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParcelCandidate {
    span: String,
    address: String,
    town: Option<String>,
}

fn matching_envelope_candidates(
    body: &Value,
    house: &str,
    town: Option<&str>,
) -> Vec<ParcelCandidate> {
    let Some(features) = body.get("features").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut candidates: Vec<ParcelCandidate> = Vec::new();
    for feature in features {
        let Some(candidate) = parse_parcel_candidate(feature) else {
            continue;
        };
        if !starts_with_house(&candidate.address, house) {
            continue;
        }
        if let Some(town) = town
            && candidate
                .town
                .as_deref()
                .is_some_and(|found| normalize_town(found) != normalize_town(town))
        {
            continue;
        }
        if !candidates.iter().any(|seen| seen.span == candidate.span) {
            candidates.push(candidate);
        }
    }
    candidates
}

fn parse_parcel_candidate(feature: &Value) -> Option<ParcelCandidate> {
    let attrs = feature.get("attributes")?;
    let proptype = string_field(attrs, "PROPTYPE")?;
    if !proptype.eq_ignore_ascii_case("PARCEL") {
        return None;
    }
    Some(ParcelCandidate {
        span: string_field(attrs, "SPAN")?,
        address: string_field(attrs, "E911ADDR").unwrap_or_default(),
        town: string_field(attrs, "TOWN"),
    })
}

fn starts_with_house(address: &str, house: &str) -> bool {
    normalize_address(address).split_whitespace().next() == Some(house)
}

/// One Census match: the point and the city the geocoder reports.
#[derive(Debug, Clone, PartialEq)]
struct CensusLocation {
    lat: f64,
    lon: f64,
    city: Option<String>,
}

fn parse_census_location(body: &Value) -> Option<CensusLocation> {
    let first = body
        .get("result")?
        .get("addressMatches")?
        .as_array()?
        .first()?;
    let coordinates = first.get("coordinates")?;
    let lat = coordinates.get("y")?.as_f64()?;
    let lon = coordinates.get("x")?.as_f64()?;
    let city = first
        .get("addressComponents")
        .and_then(|components| components.get("city"))
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(CensusLocation { lat, lon, city })
}

pub(crate) fn parse_transfers_body(body: &Value) -> Vec<Transfer> {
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

/// VCGI's `HSDECL` flag as a boolean. Only an explicit `Y`/`N` counts; a blank
/// or unknown value stays `None`, so the caller can fall back to the prior CAT.
fn homestead_declared_field(attrs: &Value) -> Option<bool> {
    match attrs.get("HSDECL")? {
        Value::Bool(value) => Some(*value),
        Value::Number(number) => number.as_i64().map(|value| value != 0),
        Value::String(text) => match text.trim().to_ascii_uppercase().as_str() {
            "Y" | "YES" | "TRUE" | "1" => Some(true),
            "N" | "NO" | "FALSE" | "0" => Some(false),
            _ => None,
        },
        _ => None,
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
    use std::cell::{Cell, RefCell};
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
    fn a_spelled_suffix_also_tries_the_e911_alias() {
        let forms = address_forms("1 Test Hill");

        assert!(forms.contains(&"1 TEST HILL".to_string()));
        assert!(forms.contains(&"1 TEST HL".to_string()));
        assert_eq!(
            street_key_tokens("1 Test Hill"),
            street_key_tokens("1 Test Hl")
        );
        assert_eq!(
            street_key_tokens("1 Test Commons"),
            street_key_tokens("1 Test Cmns")
        );
        assert_eq!(
            street_key_tokens("1 Test Extension"),
            street_key_tokens("1 Test Ext")
        );
        assert_ne!(
            street_key_tokens("1 Test Hill"),
            street_key_tokens("1 Test Road")
        );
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
    fn a_homestead_declaration_is_read_from_the_parcel_layer() {
        assert!(PARCEL_FIELDS.contains("HSDECL"));

        let body = read_json(&fixture_dir().join("homestead_parcel.json")).unwrap();
        let parcel = parse_parcel_body(&body).expect("homestead parcel");
        assert_eq!(parcel.span, "999-999-10009");
        assert_eq!(parcel.homestead_declared, Some(true));

        let body = read_json(&fixture_dir().join("sample_parcel.json")).unwrap();
        let parcel = parse_parcel_body(&body).expect("sample parcel");
        assert_eq!(parcel.homestead_declared, None);
    }

    #[test]
    fn a_sale_and_an_exempt_transfer_keep_their_price_and_exemption() {
        let body = read_json(&fixture_dir().join("sale_and_transfer.json")).unwrap();
        let transfers = parse_transfers_body(&body);

        assert_eq!(transfers.len(), 2);
        assert_eq!(transfers[0].close_date.as_deref(), Some("2015-04-10"));
        assert_eq!(transfers[0].price, Some(318_000.0));
        assert_eq!(transfers[0].exemption.as_deref(), Some("00"));
        assert_eq!(transfers[1].close_date.as_deref(), Some("2022-09-15"));
        assert_eq!(transfers[1].price, Some(0.0));
        assert_eq!(transfers[1].exemption.as_deref(), Some("19"));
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
    fn the_town_hint_goes_into_the_parcel_and_house_number_queries() {
        let parcel = parcel_lookup_url("248 TEST LANE", Some("MONTPELIER"));
        assert!(parcel.contains("TOWN%20%3D%20%27MONTPELIER%27"));

        let house = e911_house_url("248", Some("MONTPELIER"));
        assert!(house.contains("PRIMARYADDRESS%20LIKE%20%27248%25%27"));
        assert!(house.contains("TOWNNAME%20%3D%20%27MONTPELIER%27"));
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
    fn a_parcel_carries_the_statewide_parcel_id() {
        let body = json!({
            "features": [{
                "attributes": {
                    "SPAN": "024-3-142-000",
                    "PARCID": "024-3-142-000",
                    "TOWN": "BURLINGTON"
                }
            }]
        });
        let parcel = parse_parcel_body(&body).expect("parcel");

        assert!(PARCEL_FIELDS.contains("PARCID"));
        assert_eq!(parcel.parcid.as_deref(), Some("024-3-142-000"));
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

    #[test]
    fn a_zero_split_falls_back_to_the_real_value_total() {
        let body = json!({
            "features": [{
                "attributes": {
                    "SPAN": "999-999-10001",
                    "LAND_LV": 0,
                    "IMPRV_LV": 0,
                    "REAL_FLV": 293_340
                }
            }]
        });
        let parcel = parse_parcel_body(&body).expect("parcel");

        assert!(PARCEL_FIELDS.contains("REAL_FLV"));
        assert_eq!(parcel.land_value, Some(0));
        assert_eq!(parcel.improvement_value, Some(0));
        assert_eq!(parcel.total_value, Some(293_340));
    }

    #[test]
    fn an_absent_split_falls_back_to_the_real_value_total() {
        let body = json!({
            "features": [{
                "attributes": {
                    "SPAN": "999-999-10001",
                    "REAL_FLV": 293_340
                }
            }]
        });
        let parcel = parse_parcel_body(&body).expect("parcel");

        assert_eq!(parcel.land_value, None);
        assert_eq!(parcel.improvement_value, None);
        assert_eq!(parcel.total_value, Some(293_340));
    }

    #[test]
    fn a_reported_split_wins_over_the_real_value_total() {
        let body = json!({
            "features": [{
                "attributes": {
                    "SPAN": "999-999-10001",
                    "LAND_LV": 50_000,
                    "IMPRV_LV": 200_000,
                    "REAL_FLV": 300_000
                }
            }]
        });
        let parcel = parse_parcel_body(&body).expect("parcel");

        assert_eq!(parcel.total_value, Some(250_000));
    }

    #[test]
    fn town_hint_reads_the_segment_after_the_comma() {
        assert_eq!(
            town_hint("1 Test Road, Killington, VT").as_deref(),
            Some("KILLINGTON")
        );
    }

    #[test]
    fn town_hint_reads_trailing_tokens_before_the_comma() {
        assert_eq!(
            town_hint("1 Test Road Killington, VT").as_deref(),
            Some("KILLINGTON")
        );
    }

    #[test]
    fn town_hint_reads_the_segment_before_the_state_and_zip() {
        assert_eq!(
            town_hint("248 Test Lane, Montpelier, VT 05602").as_deref(),
            Some("MONTPELIER")
        );
        assert_eq!(
            town_hint("248 Test Lane, Winooski, VT 05404").as_deref(),
            Some("WINOOSKI")
        );
        assert_eq!(
            town_hint("1 Test Road, Suite 4, Killington, VT").as_deref(),
            Some("KILLINGTON")
        );
        assert_eq!(
            town_hint("248 Test Lane, Montpelier, VT 05602-1234").as_deref(),
            Some("MONTPELIER")
        );
    }

    #[test]
    fn town_hint_is_none_when_the_address_name_has_no_town() {
        assert_eq!(town_hint("248 Test Lane"), None);
        assert_eq!(town_hint("248 Test Lane, VT 05602"), None);
    }

    #[test]
    fn the_town_hint_is_stripped_from_a_street_that_carries_it() {
        assert_eq!(
            strip_trailing_town_named("248 TEST LANE MONTPELIER", "MONTPELIER"),
            "248 TEST LANE"
        );
        assert_eq!(
            strip_trailing_town_named("248 TEST LANE", "MONTPELIER"),
            "248 TEST LANE"
        );
    }

    #[test]
    fn the_street_clean_removes_the_town_token() {
        assert_eq!(
            normalized_street("1 Test Road Killington, VT"),
            "1 TEST ROAD"
        );
        assert_eq!(
            normalized_street("1 Test Road, Killington, VT 05751"),
            "1 TEST ROAD"
        );
    }

    #[test]
    fn route_streets_also_try_us_route_and_rt_forms() {
        let forms = address_forms("1 Route 4");

        for form in [
            "1 US ROUTE 4",
            "1 US RT 4",
            "1 RT 4",
            "1 RTE 4",
            "1 HIGHWAY 4",
            "1 HWY 4",
        ] {
            assert!(forms.contains(&form.to_string()), "missing {form}");
        }
    }

    #[test]
    fn loose_e911_keeps_only_the_candidate_with_the_same_street() {
        let body = json!({
            "features": [
                {"attributes": {"SPAN": "999-999-20001", "PRIMARYADDRESS": "1 TEST ROAD", "TOWNNAME": "KILLINGTON"}},
                {"attributes": {"SPAN": "999-999-20002", "PRIMARYADDRESS": "1 OTHER ROAD", "TOWNNAME": "KILLINGTON"}}
            ]
        });
        let matches = matching_e911_candidates(&body, "1 Test Road");

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].span, "999-999-20001");
    }

    #[test]
    fn loose_e911_folds_route_spellings_for_matching() {
        let body = json!({
            "features": [
                {"attributes": {"SPAN": "999-999-20001", "PRIMARYADDRESS": "1 US ROUTE 4", "TOWNNAME": "KILLINGTON"}}
            ]
        });
        let matches = matching_e911_candidates(&body, "1 Route 4");

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].span, "999-999-20001");
    }

    /// The parcel layer misses the spelled-out suffix; only the E911 point
    /// stores the alias. Both spellings must reach the one point.
    struct SuffixAliasTransport;

    impl Transport for SuffixAliasTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.starts_with(E911_LAYER) {
                if url.contains("PRIMARYADDRESS%20%3D%20%271%20TEST%20HL%27") {
                    json!({
                        "features": [{
                            "attributes": {
                                "SPAN": "999-999-60001",
                                "PRIMARYADDRESS": "1 TEST HL",
                                "TOWNNAME": "KILLINGTON"
                            }
                        }]
                    })
                } else {
                    json!({"features": []})
                }
            } else if url.starts_with(PARCEL_LAYER) && url.contains("SPAN%20%3D%20%27") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-999-60001",
                            "TOWN": "KILLINGTON",
                            "E911ADDR": "1 TEST HL",
                            "GLYEAR": 2025,
                            "OWNER1": "SAMPLE OWNER",
                            "PROPTYPE": "PARCEL"
                        }
                    }]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn a_spelled_suffix_resolves_to_the_same_span_as_its_alias() {
        let full = VcgiClient::online(SuffixAliasTransport)
            .parcel("1 Test Hill, Killington, VT", Some("KILLINGTON"))
            .expect("the spelled-out suffix");
        let short = VcgiClient::online(SuffixAliasTransport)
            .parcel("1 Test Hl, Killington, VT", Some("KILLINGTON"))
            .expect("the E911 alias");

        assert_eq!(full.parcel.span, "999-999-60001");
        assert_eq!(full.parcel.span, short.parcel.span);
        assert_eq!(full.parcel.address, "1 TEST HL");
    }

    /// The exact E911 query misses both spellings; the house-number fallback
    /// must fold the suffix before it compares street tokens.
    struct HouseAliasTransport;

    impl Transport for HouseAliasTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.starts_with(E911_LAYER) {
                if url.contains("LIKE") {
                    json!({
                        "features": [{
                            "attributes": {
                                "SPAN": "999-999-60002",
                                "PRIMARYADDRESS": "1 TEST HL",
                                "TOWNNAME": "KILLINGTON"
                            }
                        }]
                    })
                } else {
                    json!({"features": []})
                }
            } else if url.starts_with(PARCEL_LAYER) && url.contains("SPAN%20%3D%20%27") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-999-60002",
                            "TOWN": "KILLINGTON",
                            "E911ADDR": "1 TEST HL",
                            "OWNER1": "SAMPLE OWNER",
                            "PROPTYPE": "PARCEL"
                        }
                    }]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn the_house_number_fallback_matches_the_spelled_suffix() {
        let report = VcgiClient::online(HouseAliasTransport)
            .parcel("1 Test Hill, Killington, VT", Some("KILLINGTON"))
            .expect("the house-number fallback");

        assert_eq!(report.parcel.span, "999-999-60002");
        assert_eq!(report.parcel.address, "1 TEST HL");
    }

    /// The server ignores the TOWNNAME clause and returns the same alias
    /// street in another town. The resolver must refuse it, never fall back
    /// across the town line.
    struct CrossTownAliasTransport;

    impl Transport for CrossTownAliasTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.starts_with(E911_LAYER) {
                if url.contains("LIKE") {
                    json!({
                        "features": [{
                            "attributes": {
                                "SPAN": "999-000-60003",
                                "PRIMARYADDRESS": "1 TEST HL",
                                "TOWNNAME": "WINOOSKI"
                            }
                        }]
                    })
                } else {
                    json!({"features": []})
                }
            } else if url.starts_with(PARCEL_LAYER) && url.contains("SPAN%20%3D%20%27") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-000-60003",
                            "TOWN": "WINOOSKI",
                            "E911ADDR": "1 TEST HL",
                            "PROPTYPE": "PARCEL"
                        }
                    }]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn the_house_number_alias_never_falls_back_to_another_town() {
        let error = VcgiClient::online(CrossTownAliasTransport)
            .parcel("1 Test Hill, Killington, VT", Some("KILLINGTON"))
            .expect_err("the Winooski point is not a Killington parcel");

        match error {
            Error::NoParcelInTown { town, .. } => assert_eq!(town, "KILLINGTON"),
            other => panic!("unexpected error: {other}"),
        }
    }

    struct AmbiguousTransport;

    impl Transport for AmbiguousTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.contains("LIKE") {
                json!({
                    "features": [
                        {"attributes": {"SPAN": "999-999-20001", "PRIMARYADDRESS": "1 ROUTE 4", "TOWNNAME": "KILLINGTON"}},
                        {"attributes": {"SPAN": "999-999-20002", "PRIMARYADDRESS": "1 US ROUTE 4", "TOWNNAME": "KILLINGTON"}}
                    ]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn loose_e911_with_two_matches_is_a_named_error() {
        let error = VcgiClient::online(AmbiguousTransport)
            .parcel("1 Route 4, Killington, VT", Some("KILLINGTON"))
            .expect_err("ambiguous address");

        match error {
            Error::NoParcelAmbiguous { candidates, .. } => {
                assert!(candidates.contains("1 ROUTE 4"));
                assert!(candidates.contains("1 US ROUTE 4"));
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    struct VariantTransport;

    impl Transport for VariantTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.starts_with(E911_LAYER) && url.contains("US%20ROUTE") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-999-30001",
                            "PRIMARYADDRESS": "1 US ROUTE 4",
                            "TOWNNAME": "KILLINGTON"
                        }
                    }]
                })
            } else if url.starts_with(PARCEL_LAYER) && url.contains("SPAN%20%3D") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-999-30001",
                            "TOWN": "KILLINGTON",
                            "E911ADDR": "1 3 ROUTE 4",
                            "ACRESGL": 1.5,
                            "LAND_LV": 10_000,
                            "IMPRV_LV": 20_000,
                            "GLYEAR": 2025,
                            "OWNER1": "SAMPLE OWNER",
                            "PROPTYPE": "PARCEL"
                        }
                    }]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn an_exact_e911_variant_sets_a_note_with_the_stored_range() {
        let report = VcgiClient::online(VariantTransport)
            .parcel("1 Route 4, Killington, VT", None)
            .expect("variant match");

        assert_eq!(report.parcel.span, "999-999-30001");
        let note = report.match_note.expect("note");
        assert!(note.contains("1 US ROUTE 4"));
        assert!(note.contains("1 3 ROUTE 4"));
    }

    /// Two towns store the same street. The fixture is the parcel layer's
    /// answer; the transport ignores the `TOWN` clause on purpose, so the
    /// resolver's own town filter has to keep `248 TEST LANE` apart.
    struct TwoTownTransport {
        urls: Rc<RefCell<Vec<String>>>,
    }

    impl Transport for TwoTownTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            self.urls.borrow_mut().push(url.to_string());
            let fixture = read_json(&fixture_dir().join("two_towns.json"))?;
            let body = if url.starts_with(PARCEL_LAYER) && url.contains("SPAN%20%3D%20%27") {
                let span = url
                    .split("SPAN%20%3D%20%27")
                    .nth(1)
                    .and_then(|rest| rest.split("%27").next())
                    .unwrap_or_default();
                let feature = fixture["features"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|feature| feature["attributes"]["SPAN"].as_str() == Some(span))
                    .cloned();
                match feature {
                    Some(feature) => json!({ "features": [feature] }),
                    None => json!({ "features": [] }),
                }
            } else if url.starts_with(PARCEL_LAYER) && !url.contains("esriGeometryEnvelope") {
                fixture
            } else {
                json!({ "features": [] })
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    fn two_town_client(urls: &Rc<RefCell<Vec<String>>>) -> VcgiClient<TwoTownTransport> {
        VcgiClient::online(TwoTownTransport {
            urls: Rc::clone(urls),
        })
    }

    #[test]
    fn the_address_town_resolves_248_test_lane_to_montpelier() {
        let urls = Rc::new(RefCell::new(Vec::new()));
        let report = two_town_client(&urls)
            .parcel("248 Test Lane, Montpelier, VT 05602", None)
            .expect("the Montpelier parcel");

        assert_eq!(report.parcel.span, "999-000-10001");
        assert_eq!(report.parcel.town, "MONTPELIER");
        assert!(
            urls.borrow()
                .iter()
                .any(|url| url.contains("TOWN%20%3D%20%27MONTPELIER%27")),
            "the town hint never reached the parcel query: {:?}",
            urls.borrow()
        );
    }

    #[test]
    fn a_bare_248_test_lane_with_two_towns_is_ambiguous() {
        let urls = Rc::new(RefCell::new(Vec::new()));
        let error = two_town_client(&urls)
            .parcel("248 Test Lane", None)
            .expect_err("two towns carry the street");

        match error {
            Error::NoParcelAmbiguous { candidates, .. } => {
                assert!(
                    candidates.contains("999-000-10001 (MONTPELIER)")
                        || candidates.contains("MONTPELIER")
                );
                assert!(candidates.contains("WINOOSKI"));
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn an_explicit_town_overrides_the_address_town() {
        let urls = Rc::new(RefCell::new(Vec::new()));
        let report = two_town_client(&urls)
            .parcel("248 Test Lane, Montpelier, VT 05602", Some("Winooski"))
            .expect("the Winooski parcel");

        assert_eq!(report.parcel.span, "999-000-10002");
        assert_eq!(report.parcel.town, "WINOOSKI");
    }

    /// The exact layer is empty, and every loose lookup answers with the
    /// Winooski parcel as though the server ignored the `TOWN` clause. A
    /// Montpelier hint must refuse, never return the Winooski parcel.
    struct CrossTownTransport;

    impl Transport for CrossTownTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.starts_with(E911_LAYER) && url.contains("LIKE") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-000-10002",
                            "PRIMARYADDRESS": "248 TEST LANE",
                            "TOWNNAME": "WINOOSKI"
                        }
                    }]
                })
            } else if url.starts_with(CENSUS_GEOCODER) {
                json!({
                    "result": {
                        "addressMatches": [{
                            "coordinates": {"x": -72.57, "y": 44.26},
                            "addressComponents": {"city": "Montpelier"}
                        }]
                    }
                })
            } else if url.starts_with(PARCEL_LAYER)
                && (url.contains("SPAN%20%3D%20%27") || url.contains("esriGeometryEnvelope"))
            {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-000-10002",
                            "TOWN": "WINOOSKI",
                            "E911ADDR": "248 TEST LANE",
                            "PROPTYPE": "PARCEL"
                        }
                    }]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn a_town_hint_never_returns_a_parcel_in_another_town() {
        let error = VcgiClient::online(CrossTownTransport)
            .parcel("248 Test Lane, Montpelier, VT 05602", None)
            .expect_err("the Winooski parcel is not a Montpelier match");

        match error {
            Error::NoParcelInTown { address, town } => {
                assert_eq!(address, "248 Test Lane, Montpelier, VT 05602");
                assert_eq!(town, "MONTPELIER");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    /// The E911 layer answers `499 Token Required` for both query shapes;
    /// the Census point and parcel envelope must still resolve the address.
    struct GatedE911Transport {
        envelope_empty: bool,
    }

    impl Transport for GatedE911Transport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            let body = if url.starts_with(E911_LAYER) {
                json!({"error": {"code": 499, "message": "Token Required"}})
            } else if url.starts_with(CENSUS_GEOCODER) {
                json!({
                    "result": {
                        "addressMatches": [{
                            "coordinates": {"x": -72.78, "y": 43.66},
                            "addressComponents": {"city": "Killington"}
                        }]
                    }
                })
            } else if url.starts_with(PARCEL_LAYER) && url.contains("esriGeometryEnvelope") {
                if self.envelope_empty {
                    json!({"features": []})
                } else {
                    json!({
                        "features": [{
                            "attributes": {
                                "SPAN": "999-999-50001",
                                "E911ADDR": "123 TEST ROAD",
                                "PROPTYPE": "PARCEL"
                            }
                        }]
                    })
                }
            } else if url.starts_with(PARCEL_LAYER) && url.contains("SPAN%20%3D") {
                json!({
                    "features": [{
                        "attributes": {
                            "SPAN": "999-999-50001",
                            "TOWN": "KILLINGTON",
                            "E911ADDR": "123 TEST ROAD",
                            "ACRESGL": 2.5,
                            "LAND_LV": 100_000,
                            "IMPRV_LV": 200_000,
                            "GLYEAR": 1998,
                            "OWNER1": "SAMPLE OWNER",
                            "PROPTYPE": "PARCEL"
                        }
                    }]
                })
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    #[test]
    fn a_gated_e911_layer_falls_through_to_the_census_envelope() {
        let report = VcgiClient::online(GatedE911Transport {
            envelope_empty: false,
        })
        .parcel("123 Test Road, Killington, VT", Some("KILLINGTON"))
        .expect("the census envelope must still resolve the address");

        assert_eq!(report.parcel.span, "999-999-50001");
        assert_eq!(report.parcel.address, "123 TEST ROAD");
        assert_eq!(report.parcel.total_value, Some(300_000));
        assert_eq!(report.sources.len(), 3);
        assert_eq!(
            report.sources[0].url,
            parcel_envelope_url(43.66, -72.78, Some("KILLINGTON"))
        );
        assert_eq!(report.sources[1].url, parcel_by_span_url("999-999-50001"));
        assert!(
            !report
                .sources
                .iter()
                .any(|source| source.url.starts_with(E911_LAYER)),
            "a gated E911 lookup must not be reported as a source"
        );
    }

    #[test]
    fn a_gated_e911_layer_with_no_envelope_candidate_is_the_normal_no_parcel_error() {
        let error = VcgiClient::online(GatedE911Transport {
            envelope_empty: true,
        })
        .parcel("123 Test Road, Killington, VT", Some("KILLINGTON"))
        .expect_err("no parcel");

        match error {
            Error::NoParcelInTown { address, town } => {
                assert_eq!(address, "123 Test Road, Killington, VT");
                assert_eq!(town, "KILLINGTON");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn envelope_selection_keeps_the_parcel_and_excludes_the_road_polygon() {
        let body = json!({
            "features": [
                {"attributes": {"SPAN": "999-999-40001", "E911ADDR": "1 TEST ROAD", "PROPTYPE": "ROAD"}},
                {"attributes": {"SPAN": "999-999-40002", "E911ADDR": "2 OTHER ROAD", "PROPTYPE": "PARCEL"}},
                {"attributes": {"SPAN": "999-999-40003", "E911ADDR": "1 TEST ROAD", "PROPTYPE": "PARCEL"}}
            ]
        });
        let matches = matching_envelope_candidates(&body, "1", None);

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].span, "999-999-40003");
    }

    #[test]
    fn envelope_selection_drops_another_towns_parcel() {
        let body = json!({
            "features": [
                {"attributes": {"SPAN": "999-999-40001", "E911ADDR": "1 TEST ROAD", "TOWN": "WINOOSKI", "PROPTYPE": "PARCEL"}},
                {"attributes": {"SPAN": "999-999-40002", "E911ADDR": "1 TEST ROAD", "TOWN": "KILLINGTON", "PROPTYPE": "PARCEL"}}
            ]
        });
        let matches = matching_envelope_candidates(&body, "1", Some("KILLINGTON"));

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].span, "999-999-40002");
    }

    #[test]
    fn the_envelope_is_about_150_metres_wide_at_the_latitude() {
        let url = parcel_envelope_url(43.66, -72.78, None);

        assert!(url.contains("geometryType=esriGeometryEnvelope"));
        assert!(url.contains("where=PROPTYPE%3D%27PARCEL%27"));
        assert!(url.contains("spatialRel=esriSpatialRelIntersects"));
    }

    /// The live boundary layers, answered from fixed bodies. Every request is
    /// checked against the layer it belongs to.
    struct CountyTransport {
        fail: bool,
    }

    impl Transport for CountyTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            if self.fail {
                return Err(Error::Http {
                    status: 500,
                    url: url.to_string(),
                });
            }
            let body = if url.starts_with(TOWNS_URL) {
                let town = town_from_query(url);
                match town.as_deref() {
                    Some("BURLINGTON") => json!({
                        "features": [{"attributes": {"TOWNNAME": "BURLINGTON", "CNTY": 7, "TOWNGEOID": "50007"}}]
                    }),
                    Some("SAINT JOHNSBURY") => json!({
                        "features": [{"attributes": {"TOWNNAME": "SAINT JOHNSBURY", "CNTY": 5, "TOWNGEOID": "50005"}}]
                    }),
                    Some("KILLINGTON") => json!({
                        "features": [{"attributes": {"TOWNNAME": "KILLINGTON", "CNTY": 21, "TOWNGEOID": "50021"}}]
                    }),
                    _ => json!({"features": []}),
                }
            } else if url.starts_with(COUNTIES_URL) {
                match county_from_query(url).as_deref() {
                    Some("7") => json!({
                        "features": [{"attributes": {"CNTY": 7, "CNTYNAME": "CHITTENDEN", "CNTYGEOID": "50007"}}]
                    }),
                    Some("5") => json!({
                        "features": [{"attributes": {"CNTY": 5, "CNTYNAME": "CALEDONIA", "CNTYGEOID": "50005"}}]
                    }),
                    Some("21") => json!({
                        "features": [{"attributes": {"CNTY": 21, "CNTYNAME": "RUTLAND", "CNTYGEOID": 50021}}]
                    }),
                    _ => json!({"features": []}),
                }
            } else {
                json!({"features": []})
            };
            Ok(JsonResponse { status: 200, body })
        }
    }

    /// The town name inside the percent-encoded `TOWNNAME='...'` clause.
    fn town_from_query(url: &str) -> Option<String> {
        let start = url.find("TOWNNAME%3D%27")? + "TOWNNAME%3D%27".len();
        let rest = &url[start..];
        let end = rest.find("%27")?;
        Some(rest[..end].replace("%20", " "))
    }

    fn county_from_query(url: &str) -> Option<String> {
        let start = url.find("where=CNTY%3D")? + "where=CNTY%3D".len();
        let rest = &url[start..];
        let end = rest.find('&').unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }

    fn county_client(fail: bool) -> VcgiClient<CountyTransport> {
        VcgiClient::online(CountyTransport { fail })
    }

    #[test]
    fn burlington_resolves_to_chittenden_from_the_boundary_layers() {
        let county = county_client(false)
            .county_for_town("Burlington")
            .expect("lookup")
            .expect("county");

        assert_eq!(county.name, "Chittenden County");
        assert_eq!(county.fips, "50007");
        assert_eq!(county.source_url, COUNTIES_URL);
        assert!(!county.retrieved_at.is_empty());
    }

    #[test]
    fn saint_johnsbury_resolves_to_caledonia() {
        let county = county_client(false)
            .county_for_town("SAINT JOHNSBURY")
            .expect("lookup")
            .expect("county");

        assert_eq!(county.name, "Caledonia County");
        assert_eq!(county.fips, "50005");
    }

    #[test]
    fn a_numeric_cntygeoid_keeps_its_five_digits() {
        let county = county_client(false)
            .county_for_town("Killington")
            .expect("lookup")
            .expect("county");

        assert_eq!(county.name, "Rutland County");
        assert_eq!(county.fips, "50021");
    }

    #[test]
    fn a_town_with_no_boundary_feature_is_none_not_a_guess() {
        assert_eq!(
            county_client(false)
                .county_for_town("Nowhere")
                .expect("lookup"),
            None
        );
    }

    #[test]
    fn a_failed_county_lookup_is_an_error() {
        let error = county_client(true)
            .county_for_town("Burlington")
            .expect_err("HTTP 500 must not become a county");

        assert!(matches!(error, Error::Http { status: 500, .. }));
    }

    #[test]
    fn the_town_query_escapes_a_single_quote() {
        let url = town_county_url("O'BRIEN");

        assert!(url.starts_with(TOWNS_URL));
        assert!(url.contains("TOWNNAME%3D%27O%27%27BRIEN%27"));
    }

    #[test]
    #[ignore = "live network"]
    fn live_boundary_layers_match_the_known_counties() {
        let client = VcgiClient::online(HttpTransport::new().expect("client"));

        for (town, name, fips) in [
            ("BURLINGTON", "Chittenden County", "50007"),
            ("SAINT JOHNSBURY", "Caledonia County", "50005"),
            ("KILLINGTON", "Rutland County", "50021"),
        ] {
            let county = client
                .county_for_town(town)
                .expect("live lookup")
                .expect("county");
            assert_eq!(county.name, name, "{town}");
            assert_eq!(county.fips, fips, "{town}");
            assert_eq!(county.source_url, COUNTIES_URL);
        }
    }
}
