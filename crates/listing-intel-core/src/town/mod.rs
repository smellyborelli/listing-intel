//! The town's own record: grand list assessment, prior year, and tax rates.

pub mod assessor;
pub mod deed;
pub mod grand_list;
pub mod permits;
pub mod tax;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::report::{money, trim_number};
use crate::sources::vcgi::DoctorCheck;
use crate::types::Parcel;
use grand_list::{GrandListMatch, GrandListRow};
use tax::TaxRates;

const TOWNS_TOML: &str = include_str!("../../data/towns.toml");
const TOWN_SOURCES_TOML: &str = include_str!("../../data/town_sources.toml");

/// The Killington VGSI instance.
pub const VGSI_SEARCH_URL: &str = "https://gis.vgsi.com/KillingtonVT/Search.aspx";
/// The state wastewater permit search.
pub const WWDOCS_SEARCH_URL: &str = "https://anrweb.vt.gov/DEC/WWDocs/Default.aspx";
/// The Killington deed tenant. `KillngtonVT` is Cott's spelling, not a typo.
pub const DEED_SEARCH_URL: &str =
    "https://recordhub.cottsystems.com/KillngtonVT/Portal/SearchSites/Home?OrganizationId=178";
/// The statewide parcel viewer. It has no documented deep link; a person
/// searches the SPAN there.
pub const PARCEL_VIEWER_URL: &str = "https://maps.vcgi.vermont.gov/parcelviewer";
/// The statewide directory of town land records, for a town with no tenant.
pub const VMCTA_LAND_RECORDS_URL: &str = "https://vmcta.org/Vermont_Land_Records_Online";
/// The state survey archive.
pub const LAND_SURVEY_URL: &str = "https://landsurvey.vermont.gov/";
/// The statewide town highway map set. It shows the road class.
pub const TOWN_HIGHWAY_MAP_URL: &str = "https://vtrans.vermont.gov/planning/maps/town-maps";

/// One configured town adapter.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TownConfig {
    pub name: String,
    pub listers_url: String,
    pub tax_url: String,
    /// First date the town's door-to-door index covers.
    #[serde(default = "default_deed_index_from")]
    pub deed_index_from: String,
    /// Newest recording the portal's index publishes. This date lags today.
    #[serde(default = "default_deed_index_thru")]
    pub deed_index_thru: String,
    /// The town's online permit portal, when one is configured.
    #[serde(default)]
    pub permit_portal_url: Option<String>,
}

fn default_deed_index_from() -> String {
    "1980-01-01".to_string()
}

fn default_deed_index_thru() -> String {
    "2026-10-07".to_string()
}

#[derive(Debug, Deserialize)]
struct TownsFile {
    towns: Vec<TownConfig>,
}

/// A town's semistatic record links, from `data/town_sources.toml`.
///
/// An empty URL means the town has no known source; the report prints a plain
/// label. The labels default so a later town can add a URL alone.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TownSources {
    pub name: String,
    #[serde(default)]
    pub assessor_url: String,
    #[serde(default = "default_assessor_label")]
    pub assessor_label: String,
    #[serde(default)]
    pub property_cards_url: String,
    #[serde(default = "default_property_cards_label")]
    pub property_cards_label: String,
    #[serde(default)]
    pub grand_list_url: String,
    #[serde(default = "default_grand_list_label")]
    pub grand_list_label: String,
    /// The grand list year the town publishes. It overrides the year the VCGI
    /// parcel layer carries, which lags a town's reappraisal.
    #[serde(default)]
    pub grand_list_year: Option<i32>,
    #[serde(default)]
    pub rate_card_url: String,
    #[serde(default = "default_rate_card_label")]
    pub rate_card_label: String,
    #[serde(default)]
    pub land_records_url: String,
    #[serde(default = "default_land_records_label")]
    pub land_records_label: String,
    #[serde(default)]
    pub tax_url: String,
    #[serde(default = "default_tax_label")]
    pub tax_label: String,
    #[serde(default)]
    pub permit_portal_url: String,
    #[serde(default = "default_permit_portal_label")]
    pub permit_portal_label: String,
}

fn default_assessor_label() -> String {
    "town lister".to_string()
}

fn default_property_cards_label() -> String {
    "property cards".to_string()
}

fn default_grand_list_label() -> String {
    "grand list".to_string()
}

fn default_rate_card_label() -> String {
    "tax rate card".to_string()
}

fn default_land_records_label() -> String {
    "town clerk".to_string()
}

fn default_tax_label() -> String {
    "town office".to_string()
}

fn default_permit_portal_label() -> String {
    "permit portal".to_string()
}

#[derive(Debug, Deserialize)]
struct TownSourcesFile {
    towns: Vec<TownSources>,
}

/// One town source and the date it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownSource {
    pub name: String,
    pub url: String,
    pub retrieved_at: String,
}

/// The assembled town record for one parcel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TownRecord {
    pub town: String,
    pub current: GrandListRow,
    pub prior: Option<GrandListRow>,
    /// VCGI's `HSDECL` flag for the subject: `Some(true)` is a homestead
    /// declaration, `Some(false)` an explicit non-homestead parcel, and `None`
    /// when the layer did not report it. The class below was read from it when
    /// present; otherwise the prior grand list's CAT decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homestead_declared: Option<bool>,
    pub rates: TaxRates,
    pub class: String,
    pub resident_estimate: Option<f64>,
    pub nonresident_estimate: Option<f64>,
    pub prior_tax: Option<f64>,
    pub tax_delta_pct: Option<f64>,
    pub assessed_delta_pct: Option<f64>,
    pub conflicts: Vec<String>,
    pub sources: Vec<TownSource>,
}

/// Minimal HTTP surface for the town pages and workbooks.
pub trait TownTransport {
    fn get_text(&self, url: &str) -> Result<String>;
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>>;
}

/// Production transport with a plain client user agent.
pub struct TownHttp {
    client: reqwest::blocking::Client,
}

impl TownHttp {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("listing-intel/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(Error::Client)?;
        Ok(Self { client })
    }
}

impl TownTransport for TownHttp {
    fn get_text(&self, url: &str) -> Result<String> {
        let bytes = self.get_bytes(url)?;
        String::from_utf8(bytes).map_err(|error| Error::BadResponse {
            url: url.to_string(),
            message: error.to_string(),
        })
    }

    fn get_bytes(&self, url: &str) -> Result<Vec<u8>> {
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
        response
            .bytes()
            .map(|bytes| bytes.to_vec())
            .map_err(|source| Error::Network {
                url: url.to_string(),
                source,
            })
    }
}

/// The configured town names, used to find a town inside an address.
pub fn configured_town_names() -> Vec<String> {
    toml::from_str::<TownsFile>(TOWNS_TOML)
        .map(|file| file.towns.into_iter().map(|town| town.name).collect())
        .unwrap_or_default()
}

/// The configured adapter for a town, matched without case.
pub fn town_config(name: &str) -> Option<TownConfig> {
    let file: TownsFile = toml::from_str(TOWNS_TOML).ok()?;
    file.towns
        .into_iter()
        .find(|town| town.name.eq_ignore_ascii_case(name.trim()))
}

/// The semistatic record sources for a town, matched without case.
pub fn town_sources(name: &str) -> Option<TownSources> {
    let file: TownSourcesFile = toml::from_str(TOWN_SOURCES_TOML).ok()?;
    file.towns
        .into_iter()
        .find(|town| town.name.eq_ignore_ascii_case(name.trim()))
}

/// `KILLINGTON` becomes `Killington`; `SOUTH BURLINGTON` becomes
/// `South Burlington`. Report labels use this so they do not shout.
pub fn title_case_town(name: &str) -> String {
    name.split_whitespace()
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => {
                    let rest = characters.as_str().to_ascii_lowercase();
                    format!("{}{rest}", first.to_uppercase())
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The named gap used when a town has no adapter. The record is `None`; this
/// sentence keeps the report honest about why without claiming the pack has no
/// tax or sale facts, which may have come from the town record the caller
/// supplied.
pub fn not_configured_gap(town: &str, town_record_supplied: bool) -> String {
    if town_record_supplied {
        format!(
            "No town adapter is configured for {town}. The tax and sale facts come from the town record supplied with this run."
        )
    } else {
        format!(
            "No town adapter is configured for {town}. No town record was fetched for this parcel."
        )
    }
}

/// `$HOME/.cache/listing-intel/town/{slug}`, never inside the repository.
pub fn default_town_cache_dir(town: &str) -> PathBuf {
    let slug = town
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let root = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    root.join(".cache/listing-intel/town").join(slug)
}

/// Fetch the configured town record. An unconfigured town returns `Ok(None)`.
/// A fetch or parse failure returns an error that the report turns into a gap.
pub fn lookup_town<T: TownTransport>(
    transport: &T,
    town: &str,
    parcel: &Parcel,
    cache_dir: &Path,
    retrieved_at: &str,
) -> Result<Option<TownRecord>> {
    let Some(config) = town_config(town) else {
        return Ok(None);
    };

    let suffix = grand_list::normalize_suffix(&parcel.span)
        .ok_or_else(|| Error::TownGap(format!("SPAN {} has no five-digit suffix", parcel.span)))?;
    let owner_hint = parcel.owner.as_deref();
    let house_hint = house_number(&parcel.address);

    let listers = transport.get_text(&config.listers_url)?;
    let links = grand_list::parse_grand_list_links(&listers, &config.listers_url)?;

    let current_path =
        grand_list::ensure_download(transport, cache_dir, links.latest.year, &links.latest.url)?;
    let current_rows = grand_list::parse_workbook(
        &current_path,
        links.latest.year,
        &links.latest.url,
        retrieved_at,
    )?;
    let (current, mut conflicts) =
        match grand_list::find_by_suffix(&current_rows, &suffix, owner_hint, house_hint.as_deref())
        {
            GrandListMatch::Matched(matched) => {
                let mut conflicts = Vec::new();
                if let Some(conflict) = matched.conflict {
                    conflicts.push(conflict);
                }
                (matched.row, conflicts)
            }
            GrandListMatch::Missing(message) => {
                return Err(Error::TownGap(format!(
                    "{} grand list: {message}",
                    links.latest.year
                )));
            }
        };

    let prior = match &links.prior {
        Some(link) => match load_prior(
            transport,
            cache_dir,
            link,
            &suffix,
            owner_hint,
            house_hint.as_deref(),
            retrieved_at,
        ) {
            Ok(Some((row, conflict))) => {
                if let Some(conflict) = conflict {
                    conflicts.push(conflict);
                }
                Some(row)
            }
            Ok(None) => None,
            Err(error) => {
                conflicts.push(format!(
                    "{} grand list could not be read: {error}",
                    link.year
                ));
                None
            }
        },
        None => None,
    };

    conflicts.extend(vcgi_conflicts(parcel, &current));

    let tax_html = transport.get_text(&config.tax_url)?;
    let rates = tax::parse_rates(&tax_html, &config.tax_url)?;

    let resident_estimate = current
        .assessed
        .map(|assessed| tax::annual_estimate(assessed, rates.resident));
    let nonresident_estimate = current
        .assessed
        .map(|assessed| tax::annual_estimate(assessed, rates.nonresident));
    let prior_tax = prior.as_ref().and_then(|row| row.total_tax);
    let class = class_for(
        parcel.homestead_declared,
        prior.as_ref().and_then(|row| row.cat),
    )
    .to_string();
    let tax_delta_pct = match class.as_str() {
        "resident" => percent_delta(resident_estimate, prior_tax),
        "nonresident" => percent_delta(nonresident_estimate, prior_tax),
        _ => None,
    };
    let assessed_delta_pct = match (
        current.assessed,
        prior.as_ref().and_then(|row| row.assessed),
    ) {
        (Some(new), Some(old)) => percent_delta(Some(new as f64), Some(old as f64)),
        _ => None,
    };

    let mut sources = vec![TownSource {
        name: format!("Killington grand list {}", current.year),
        url: current.source_url.clone(),
        retrieved_at: current.retrieved_at.clone(),
    }];
    if let Some(prior) = &prior {
        sources.push(TownSource {
            name: format!("Killington grand list {}", prior.year),
            url: prior.source_url.clone(),
            retrieved_at: prior.retrieved_at.clone(),
        });
    }
    sources.push(TownSource {
        name: "Killington tax rates".to_string(),
        url: rates.source_url.clone(),
        retrieved_at: retrieved_at.to_string(),
    });

    Ok(Some(TownRecord {
        town: config.name,
        current,
        prior,
        homestead_declared: parcel.homestead_declared,
        rates,
        class,
        resident_estimate,
        nonresident_estimate,
        prior_tax,
        tax_delta_pct,
        assessed_delta_pct,
        conflicts,
        sources,
    }))
}

fn load_prior<T: TownTransport>(
    transport: &T,
    cache_dir: &Path,
    link: &grand_list::GrandListLink,
    suffix: &str,
    owner_hint: Option<&str>,
    house_hint: Option<&str>,
    retrieved_at: &str,
) -> Result<Option<(GrandListRow, Option<String>)>> {
    let path = grand_list::ensure_download(transport, cache_dir, link.year, &link.url)?;
    let rows = grand_list::parse_workbook(&path, link.year, &link.url, retrieved_at)?;
    match grand_list::find_by_suffix(&rows, suffix, owner_hint, house_hint) {
        GrandListMatch::Matched(matched) => Ok(Some((matched.row, matched.conflict))),
        GrandListMatch::Missing(message) => Err(Error::TownGap(message)),
    }
}

fn vcgi_conflicts(parcel: &Parcel, current: &GrandListRow) -> Vec<String> {
    let mut conflicts = Vec::new();
    if let (Some(vcgi), Some(town)) = (parcel.acres, current.acres)
        && (vcgi - town).abs() > 0.01
    {
        conflicts.push(format!(
            "Acreage mismatch: VCGI {} ac, town {} ac",
            trim_number(vcgi),
            trim_number(town)
        ));
    }
    if let Some(assessed) = current.assessed.filter(|value| *value != 0) {
        let town_value = money(assessed);
        let vcgi_year = parcel
            .vcgi_year()
            .map(|year| year.to_string())
            .unwrap_or_else(|| "year not reported".to_string());
        match parcel.total_value {
            Some(total) if total != 0 => {
                // A reported split explains the total. A zero or absent
                // split means the layer reported only `REAL_FLV`, so the
                // comparison uses that total, never a component zero.
                let split_missing = parcel.land_value.unwrap_or(0) == 0
                    || parcel.improvement_value.unwrap_or(0) == 0;
                if split_missing && total != assessed {
                    conflicts.push(format!(
                        "VCGI {vcgi_year} total value ${} vs town {} assessment ${town_value}",
                        money(total),
                        current.year
                    ));
                }
            }
            _ => conflicts.push(format!(
                "VCGI {vcgi_year} total value not reported; town {} assessment is ${town_value}",
                current.year
            )),
        }
    }
    conflicts
}

fn house_number(address: &str) -> Option<String> {
    address
        .split_whitespace()
        .next()
        .filter(|token| token.chars().all(|character| character.is_ascii_digit()))
        .map(str::to_string)
}

/// The tax class the annual estimate uses.
///
/// VCGI's `HSDECL` is the current-year homestead declaration, so it decides
/// first: `Y` is the homestead (resident) rate, `N` the non-resident rate. When
/// the parcel layer does not report the flag, the prior grand list's CAT is the
/// fallback (CAT 1 nonresident, CAT 2 resident). With neither marker the class
/// is unknown, and the report shows both estimates.
fn class_for(homestead_declared: Option<bool>, prior_cat: Option<i64>) -> &'static str {
    match homestead_declared {
        Some(true) => "resident",
        Some(false) => "nonresident",
        None => match prior_cat {
            Some(1) => "nonresident",
            Some(2) => "resident",
            _ => "unknown",
        },
    }
}

fn percent_delta(current: Option<f64>, prior: Option<f64>) -> Option<f64> {
    let current = current?;
    let prior = prior?;
    if prior == 0.0 {
        return None;
    }
    Some(((current - prior) / prior * 1000.0).round() / 10.0)
}

// -- Saved-page HTML helpers -------------------------------------------------
//
// The paste-assisted sources are ASP.NET WebForms pages. Their element IDs are
// stable, so a small tag scanner is enough. No HTTP client lives in this
// module, and none of these helpers knows a source URL.

/// Strip tags, decode the entities the pages use, and collapse whitespace.
pub(crate) fn clean_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_tag = false;
    for character in raw.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            other if !in_tag => out.push(other),
            _ => {}
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text inside the element whose `id` attribute is exactly `id`.
pub(crate) fn element_text(html: &str, id: &str) -> Option<String> {
    let marker = format!("id=\"{id}\"");
    let start = html.find(&marker)?;
    let after = &html[start + marker.len()..];
    let open_end = after.find('>')?;
    let content = &after[open_end + 1..];
    let close = content
        .find("</span>")
        .or_else(|| content.find("</td>"))
        .or_else(|| content.find('<'))?;
    non_empty(clean_text(&content[..close]))
}

/// The slice from the opening tag of `id` through its closing `</table>`.
fn table_slice<'a>(html: &'a str, id: &str) -> Option<&'a str> {
    let marker = format!("id=\"{id}\"");
    let start = html.find(&marker)?;
    let after = &html[start..];
    let end = after.find("</table>")?;
    Some(&after[..end])
}

/// Every table row as text cells. Header and footer rows are included.
pub(crate) fn table_rows(html: &str, id: &str) -> Vec<Vec<String>> {
    table_row_html(html, id)
        .into_iter()
        .map(table_cells)
        .collect()
}

/// Every table row as its raw inner HTML. Header and footer rows are included.
pub(crate) fn table_row_html<'a>(html: &'a str, id: &str) -> Vec<&'a str> {
    let Some(slice) = table_slice(html, id) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    let mut rest = slice;
    while let Some(start) = rest.find("<tr") {
        let after = &rest[start..];
        let Some(open_end) = after.find('>') else {
            break;
        };
        let row_html = &after[open_end + 1..];
        let Some(close) = row_html.find("</tr>") else {
            break;
        };
        rows.push(&row_html[..close]);
        rest = &row_html[close + "</tr>".len()..];
    }
    rows
}

pub(crate) fn table_cells(row: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut rest = row;
    loop {
        let next_td = rest.find("<td").map(|index| (index, "</td>"));
        let next_th = rest.find("<th").map(|index| (index, "</th>"));
        let (start, close) = match (next_td, next_th) {
            (Some(td), Some(th)) => {
                if td.0 <= th.0 {
                    td
                } else {
                    th
                }
            }
            (Some(td), None) => td,
            (None, Some(th)) => th,
            (None, None) => break,
        };
        let after = &rest[start..];
        let Some(open_end) = after.find('>') else {
            break;
        };
        let content = &after[open_end + 1..];
        let Some(close_at) = content.find(close) else {
            break;
        };
        cells.push(clean_text(&content[..close_at]));
        rest = &content[close_at + close.len()..];
    }
    cells
}

/// Parse the value of the `value` attribute on the input named `name`.
pub(crate) fn input_value(html: &str, name: &str) -> Option<String> {
    let marker = format!("name=\"{name}\"");
    let start = html.find(&marker)?;
    let after = &html[start + marker.len()..];
    let value_start = after.find("value=\"")?;
    let value = &after[value_start + "value=\"".len()..];
    let end = value.find('"')?;
    Some(value[..end].to_string())
}

/// Parse the first run of digits. `3 Bedrooms` becomes `3`.
pub(crate) fn first_int(value: &str) -> Option<i64> {
    let digits: String = value
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(|character| character.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Parse a dollar figure. A leading `$` and thousands separators are allowed.
pub(crate) fn parse_money(value: &str) -> Option<i64> {
    let digits: String = value
        .chars()
        .filter(|character| character.is_ascii_digit() || *character == '-')
        .collect();
    if digits.is_empty() || digits == "-" {
        None
    } else {
        digits.parse().ok()
    }
}

/// Parse a decimal number with optional thousands separators.
pub(crate) fn parse_number(value: &str) -> Option<f64> {
    let cleaned: String = value
        .chars()
        .filter(|character| character.is_ascii_digit() || *character == '.' || *character == '-')
        .collect();
    if cleaned.is_empty() || cleaned == "-" || cleaned == "." {
        None
    } else {
        cleaned.parse().ok()
    }
}

/// `999/999 10001` or `999-999-10001` becomes `999-999-10001`.
pub(crate) fn normalize_span(value: &str) -> Option<String> {
    let parts: Vec<&str> = value
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    Some(format!("{}-{}-{:0>5}", parts[0], parts[1], parts[2]))
}

/// `11/01/2019` becomes `2019-11-01`; ISO input is returned unchanged.
pub(crate) fn normalize_date(value: &str) -> Option<String> {
    let parts: Vec<&str> = value.split('/').collect();
    if parts.len() == 3 && parts[0].len() <= 2 && parts[1].len() <= 2 && parts[2].len() == 4 {
        let month = parts[0].parse::<u32>().ok()?;
        let day = parts[1].parse::<u32>().ok()?;
        return Some(format!("{}-{month:02}-{day:02}", parts[2]));
    }
    if parts.len() == 1 && value.len() == 10 && value.as_bytes()[4] == b'-' {
        return Some(value.to_string());
    }
    None
}

fn non_empty(value: String) -> Option<String> {
    if value.is_empty() { None } else { Some(value) }
}

/// Two `doctor --full` checks: the listers page carries a workbook link and the
/// tax page parses into a rate block.
pub fn doctor_town<T: TownTransport>(transport: &T) -> Vec<DoctorCheck> {
    let Some(config) = town_config("KILLINGTON") else {
        return Vec::new();
    };
    vec![
        text_check(
            "Killington grand list",
            transport,
            &config.listers_url,
            |text| grand_list::parse_grand_list_links(text, &config.listers_url).map(|_| ()),
        ),
        text_check("Killington tax rates", transport, &config.tax_url, |text| {
            tax::parse_rates(text, &config.tax_url).map(|_| ())
        }),
    ]
}

fn text_check<T, F>(name: &str, transport: &T, url: &str, check: F) -> DoctorCheck
where
    T: TownTransport,
    F: Fn(&str) -> Result<()>,
{
    match transport.get_text(url) {
        Ok(text) => match check(&text) {
            Ok(()) => DoctorCheck {
                name: name.to_string(),
                status: Some(200),
                ok: true,
                error: None,
            },
            Err(error) => DoctorCheck {
                name: name.to_string(),
                status: Some(200),
                ok: false,
                error: Some(error.to_string()),
            },
        },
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::PathBuf;

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/town")
            .join(name)
    }

    struct FakeTown {
        listers: String,
        tax: String,
        downloads: Cell<usize>,
    }

    impl TownTransport for FakeTown {
        fn get_text(&self, url: &str) -> Result<String> {
            if url.contains("listers") {
                Ok(self.listers.clone())
            } else {
                Ok(self.tax.clone())
            }
        }

        fn get_bytes(&self, _url: &str) -> Result<Vec<u8>> {
            self.downloads.set(self.downloads.get() + 1);
            Err(Error::BadInput("download disabled in test".to_string()))
        }
    }

    fn fake() -> FakeTown {
        FakeTown {
            listers: r#"
                <a href="https://example.test/2026.xlsx">2026 As Billed GRAND LIST</a>
                <a href="https://example.test/2025.xlsx">2025 Killington Grand List</a>
            "#
            .to_string(),
            tax: std::fs::read_to_string(fixture("tax-rates.html")).unwrap(),
            downloads: Cell::new(0),
        }
    }

    fn cache_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-town-test-{}-{test}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(
            fixture("grand-list-2026.xlsx"),
            dir.join("grand-list-2026.xlsx"),
        )
        .unwrap();
        std::fs::copy(
            fixture("grand-list-2025.xlsx"),
            dir.join("grand-list-2025.xlsx"),
        )
        .unwrap();
        dir
    }

    fn parcel(span: &str, address: &str, owner: &str, acres: f64) -> Parcel {
        Parcel {
            span: span.to_string(),
            parcid: None,
            town: "KILLINGTON".to_string(),
            address: address.to_string(),
            owner: Some(owner.to_string()),
            homestead_declared: None,
            acres: Some(acres),
            land_value: Some(0),
            improvement_value: Some(0),
            total_value: Some(0),
            gl_year: Some(2025),
            vcgi_gl_year: None,
        }
    }

    #[test]
    fn killington_is_configured_and_another_town_is_a_named_gap() {
        assert_eq!(town_config("killington").unwrap().name, "KILLINGTON");
        assert!(town_config("EXAMPLE").is_none());
        assert!(not_configured_gap("EXAMPLE", false).contains("No town adapter"));
        assert!(
            !not_configured_gap("EXAMPLE", false).contains("contains no town assessment or tax")
        );
        assert!(not_configured_gap("EXAMPLE", true).contains("come from the town record"));
        assert!(default_town_cache_dir("KILLINGTON").ends_with("town/killington"));
    }

    #[test]
    fn the_registry_reads_burlington_without_case() {
        let sources = town_sources("burlington").expect("registry entry");

        assert_eq!(sources.name, "BURLINGTON");
        assert_eq!(sources.assessor_url, "https://property.burlingtonvt.gov/");
        assert_eq!(sources.assessor_label, "City assessor record");
        assert_eq!(
            sources.land_records_url,
            "https://www.burlingtonvt.gov/211/Land-Records"
        );
        assert_eq!(sources.land_records_label, "City land records");
        assert_eq!(
            sources.tax_url,
            "https://www.burlingtonvt.gov/429/Property-Tax-Calculator"
        );
        assert_eq!(sources.tax_label, "City tax page");
        assert_eq!(
            sources.permit_portal_url,
            "https://burlingtonvt.portal.opengov.com/"
        );
        assert!(sources.grand_list_year.is_none());
        assert!(town_sources("EXAMPLE").is_none());
    }

    #[test]
    fn montpelier_publishes_each_record_link_and_its_grand_list_year() {
        let sources = town_sources("Montpelier").expect("Montpelier registry entry");

        assert_eq!(sources.name, "MONTPELIER");
        assert_eq!(
            sources.assessor_url,
            "https://www.montpelier-vt.org/149/Assessor"
        );
        assert_eq!(sources.assessor_label, "City assessor");
        assert_eq!(
            sources.property_cards_url,
            "http://montpeliervt.patriotproperties.com/default.asp"
        );
        assert_eq!(
            sources.grand_list_url,
            "https://www.montpelier-vt.org/DocumentCenter/View/12867"
        );
        assert_eq!(sources.grand_list_year, Some(2026));
        assert_eq!(
            sources.rate_card_url,
            "https://www.montpelier-vt.org/DocumentCenter/View/12904"
        );
        assert_eq!(
            sources.land_records_url,
            "https://www.montpelier-vt.org/162/City-Clerk"
        );
        assert_eq!(
            sources.tax_url,
            "https://www.montpelier-vt.org/303/Property-Tax-Information"
        );
        assert_eq!(
            sources.permit_portal_url,
            "https://www.montpelier-vt.org/228/Planning-Community-Development"
        );
    }

    #[test]
    fn brattleboro_publishes_its_records_and_the_2026_as_billed_grand_list() {
        let sources = town_sources("brattleboro").expect("Brattleboro registry entry");

        assert_eq!(sources.name, "BRATTLEBORO");
        assert_eq!(
            sources.assessor_url,
            "https://brattleboro.gov/assessors-listers"
        );
        assert_eq!(sources.assessor_label, "Town assessor");
        assert_eq!(
            sources.property_cards_url,
            "https://www.axisgis.com/BrattleboroVT/"
        );
        assert_eq!(sources.property_cards_label, "AxisGIS property cards");
        assert_eq!(
            sources.grand_list_url,
            "https://drive.google.com/file/d/1OwqdHxZ8PyQJfJ5UCFkS-OxWEEy3veHE/view"
        );
        assert_eq!(sources.grand_list_label, "2026 As Billed grand list");
        assert_eq!(sources.grand_list_year, Some(2026));
        assert_eq!(
            sources.land_records_url,
            "https://brattleboro.gov/land-records"
        );
        assert_eq!(sources.land_records_label, "Town clerk land records");
        assert_eq!(
            sources.tax_url,
            "https://brattleboro.gov/tax-rates-and-tax-bills"
        );
        assert_eq!(sources.tax_label, "Town office");
        assert_eq!(
            sources.permit_portal_url,
            "https://brattleboro.gov/planning-services"
        );
        assert_eq!(sources.permit_portal_label, "Planning and ZBA");
        assert!(!sources.assessor_label.to_lowercase().contains("lister"));
        assert!(!sources.assessor_label.contains("VGSI"));
        assert!(!sources.property_cards_label.contains("VGSI"));
    }

    #[test]
    fn a_registry_entry_may_add_one_url_and_keep_the_default_labels() {
        let sources: TownSources = toml::from_str(
            "name = \"EXAMPLE\"\nassessor_url = \"https://example.test/assessor\"\n",
        )
        .expect("town sources");

        assert_eq!(sources.assessor_label, "town lister");
        assert!(sources.land_records_url.is_empty());
        assert_eq!(sources.land_records_label, "town clerk");
        assert_eq!(sources.tax_label, "town office");
        assert_eq!(sources.property_cards_label, "property cards");
        assert_eq!(sources.grand_list_label, "grand list");
        assert_eq!(sources.rate_card_label, "tax rate card");
        assert_eq!(sources.permit_portal_label, "permit portal");
        assert!(sources.grand_list_year.is_none());
    }

    #[test]
    fn town_names_title_case_for_report_labels() {
        assert_eq!(title_case_town("KILLINGTON"), "Killington");
        assert_eq!(title_case_town("SOUTH BURLINGTON"), "South Burlington");
        assert_eq!(title_case_town(""), "");
    }

    #[test]
    fn assembles_parcel_a_with_prior_tax_and_the_nonresident_class() {
        let dir = cache_dir("parcel-a");
        let transport = fake();
        let record = lookup_town(
            &transport,
            "KILLINGTON",
            &parcel("999-999-10001", "1 TEST ROAD", "SAMPLE OWNER ONE", 1.0),
            &dir,
            "2026-12-01",
        )
        .unwrap()
        .expect("record");

        assert_eq!(record.current.year, 2026);
        assert_eq!(record.current.assessed, Some(250_000));
        assert_eq!(record.prior.as_ref().unwrap().assessed, Some(100_000));
        assert_eq!(record.assessed_delta_pct, Some(150.0));
        assert_eq!(record.resident_estimate, Some(2_500.0));
        assert_eq!(record.nonresident_estimate, Some(2_250.0));
        assert_eq!(record.prior_tax, Some(2_000.0));
        assert_eq!(record.class, "nonresident");
        assert_eq!(record.tax_delta_pct, Some(12.5));
        assert_eq!(record.rates.fy, 2027);
        assert!(
            record
                .conflicts
                .iter()
                .any(|conflict| conflict.contains("VCGI 2025 total value not reported")),
            "conflicts: {:?}",
            record.conflicts
        );
        assert!(
            !record
                .conflicts
                .iter()
                .any(|conflict| conflict.contains("$0"))
        );
        assert_eq!(transport.downloads.get(), 0);
        assert_eq!(record.sources.len(), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn assembles_parcel_b_with_the_resident_class() {
        let dir = cache_dir("parcel-b");
        let transport = fake();
        let record = lookup_town(
            &transport,
            "KILLINGTON",
            &parcel("999-999-10002", "2 TEST ROAD", "SAMPLE OWNER TWO", 2.0),
            &dir,
            "2026-12-01",
        )
        .unwrap()
        .expect("record");

        assert_eq!(record.current.assessed, Some(400_000));
        assert_eq!(record.prior.as_ref().unwrap().assessed, Some(200_000));
        assert_eq!(record.assessed_delta_pct, Some(100.0));
        assert_eq!(record.resident_estimate, Some(4_000.0));
        assert_eq!(record.nonresident_estimate, Some(3_600.0));
        assert_eq!(record.prior_tax, Some(4_000.0));
        assert_eq!(record.class, "resident");
        assert_eq!(record.tax_delta_pct, Some(0.0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_homestead_declared_parcel_uses_the_homestead_rate_over_prior_cat_one() {
        let dir = cache_dir("homestead-declared");
        let transport = fake();
        let mut subject = parcel("999-999-10001", "1 TEST ROAD", "SAMPLE OWNER ONE", 1.0);
        subject.homestead_declared = Some(true);
        let record = lookup_town(&transport, "KILLINGTON", &subject, &dir, "2026-12-01")
            .unwrap()
            .expect("record");

        // The prior row still says CAT 1 (nonresident); HSDECL=Y is the newer
        // current-year fact, so the estimate uses the homestead rate.
        assert_eq!(record.prior.as_ref().unwrap().cat, Some(1));
        assert_eq!(record.homestead_declared, Some(true));
        assert_eq!(record.class, "resident");
        assert_eq!(record.resident_estimate, Some(2_500.0));
        assert_eq!(record.nonresident_estimate, Some(2_250.0));
        // $2,500 against the $2,000 resident prior bill is +25.0%; the old
        // nonresident path produced +12.5%.
        assert_eq!(record.tax_delta_pct, Some(25.0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_class_reads_hsdecl_first_and_falls_back_to_prior_cat() {
        assert_eq!(class_for(Some(true), Some(1)), "resident");
        assert_eq!(class_for(Some(false), Some(2)), "nonresident");
        assert_eq!(class_for(None, Some(1)), "nonresident");
        assert_eq!(class_for(None, Some(2)), "resident");
        assert_eq!(class_for(None, None), "unknown");
    }

    #[test]
    fn a_missing_span_suffix_is_a_named_town_gap() {
        let dir = cache_dir("missing");
        let transport = fake();
        let error = lookup_town(
            &transport,
            "KILLINGTON",
            &parcel("999-999-99999", "999 NOWHERE", "NOBODY", 0.1),
            &dir,
            "2026-12-01",
        )
        .unwrap_err();

        assert!(matches!(error, Error::TownGap(_)));
        assert!(error.to_string().contains("99999"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_zero_split_compares_the_real_flv_total_with_the_town_assessment() {
        let current = GrandListRow {
            year: 2026,
            owner: "SAMPLE".to_string(),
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
        };
        let mut subject = parcel("999-999-10001", "1 TEST ROAD", "SAMPLE OWNER ONE", 1.0);
        subject.land_value = Some(0);
        subject.improvement_value = Some(0);
        subject.total_value = Some(293_340);
        subject.gl_year = Some(2025);

        let conflicts = vcgi_conflicts(&subject, &current);

        assert_eq!(
            conflicts,
            vec!["VCGI 2025 total value $293,340 vs town 2026 assessment $250,000".to_string()]
        );
        assert!(!conflicts.iter().any(|conflict| conflict.contains("$0")));
    }

    #[test]
    fn acreage_above_a_hundredth_is_a_conflict() {
        let current = GrandListRow {
            year: 2026,
            owner: "SAMPLE".to_string(),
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
        };
        let conflicts = vcgi_conflicts(
            &parcel("999-999-10001", "1 TEST ROAD", "SAMPLE OWNER ONE", 2.0),
            &current,
        );

        assert!(
            conflicts
                .iter()
                .any(|conflict| conflict.contains("Acreage mismatch"))
        );
    }
}
