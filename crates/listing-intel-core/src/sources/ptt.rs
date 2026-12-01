//! Vermont Property Transfer Tax (PTT) archive lookup.
//!
//! The VCGI transfer layer lags and misses sales. The Tax Department's yearly
//! archive is the authoritative free record. One year per call: download the
//! yearly zip, stream every XML entry, and keep the `<formData>` blocks whose
//! SPAN matches the subject.
//!
//! Two record schemas exist in the archive. Files through 2024 use the legacy
//! `formHeader`/`sellerList`/`buyerList` shape. The 2025 files use the e-filing
//! shape with flat seller and buyer fields plus a `buyerSellerList`. Both are
//! parsed here.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::NaiveDate;
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::error::{Error, Result};
use crate::types::Transfer;

const BLOB_BASE: &str = "https://taxpttrpublicblob.blob.core.usgovcloudapi.net/taxpttrpublic";
const ARCHIVE_PREFIX: &str = "property_transfer_files/Archive";

/// The canonical archive URL for a year. Most years use this exact shape.
/// Some years, such as 2025, use a different directory and file name, so the
/// caller falls back to a container listing when this URL is absent.
pub fn canonical_zip_url(year: u16) -> String {
    format!("{BLOB_BASE}/{ARCHIVE_PREFIX}/PT{year}/property_transfer_files.zip")
}

/// The public blob URL for a name returned by a container listing.
fn blob_url(name: &str) -> String {
    format!("{BLOB_BASE}/{name}")
}

/// Minimal HTTP surface for the archive so tests can stay offline.
pub trait PttTransport {
    fn head_status(&self, url: &str) -> Result<u16>;
    fn get_bytes(&self, url: &str) -> Result<Vec<u8>>;
    fn get_text(&self, url: &str) -> Result<String>;
}

/// Blocking HTTP transport for the PTT archive.
pub struct PttHttp {
    client: reqwest::blocking::Client,
}

impl PttHttp {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("listing-intel/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(Error::Client)?;
        Ok(Self { client })
    }
}

impl PttTransport for PttHttp {
    fn head_status(&self, url: &str) -> Result<u16> {
        let response = self
            .client
            .head(url)
            .send()
            .map_err(|source| Error::Network {
                url: url.to_string(),
                source,
            })?;
        Ok(response.status().as_u16())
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

    fn get_text(&self, url: &str) -> Result<String> {
        let bytes = self.get_bytes(url)?;
        String::from_utf8(bytes).map_err(|error| Error::BadResponse {
            url: url.to_string(),
            message: error.to_string(),
        })
    }
}

/// The yearly zip URL. Uses the canonical path when it exists; otherwise lists
/// the archive container and chooses the year's zip.
pub fn ptt_url(year: u16) -> Result<String> {
    let transport = PttHttp::new()?;
    ptt_url_with(&transport, year)
}

/// Testable form of [`ptt_url`].
pub fn ptt_url_with<T: PttTransport>(transport: &T, year: u16) -> Result<String> {
    let canonical = canonical_zip_url(year);
    match transport.head_status(&canonical)? {
        200..=299 => return Ok(canonical),
        404 => {}
        status => {
            return Err(Error::Http {
                status,
                url: canonical,
            });
        }
    }

    // Brief fallback: the year's own directory.
    let exact_prefix = format!("{ARCHIVE_PREFIX}/PT{year}/");
    if let Some(url) = choose_zip(&list_blob_names(transport, &exact_prefix)?, year) {
        return Ok(url);
    }

    // Some years live under a sibling directory such as PT2025_All.
    let all_prefix = format!("{ARCHIVE_PREFIX}/");
    if let Some(url) = choose_zip(&list_blob_names(transport, &all_prefix)?, year) {
        return Ok(url);
    }

    Err(Error::NoArchive(year))
}

fn list_blob_names<T: PttTransport>(transport: &T, prefix: &str) -> Result<Vec<String>> {
    let url = format!("{BLOB_BASE}?restype=container&comp=list&prefix={prefix}");
    parse_blob_names(&transport.get_text(&url)?)
}

fn choose_zip(names: &[String], year: u16) -> Option<String> {
    let directory = format!("PT{year}");
    let directory_prefix = format!("PT{year}_");
    let mut candidates: Vec<&String> = names
        .iter()
        .filter(|name| name.to_ascii_lowercase().ends_with(".zip"))
        .filter(|name| {
            name.rsplit_once('/')
                .map(|(parent, _)| {
                    let parent = parent.rsplit('/').next().unwrap_or(parent);
                    parent == directory || parent.starts_with(&directory_prefix)
                })
                .unwrap_or(false)
        })
        .collect();
    candidates.sort();

    let annual = format!("PT{year}.zip");
    candidates
        .iter()
        .find(|name| {
            name.rsplit('/')
                .next()
                .is_some_and(|file| file.eq_ignore_ascii_case(&annual))
        })
        .or_else(|| candidates.first())
        .map(|name| blob_url(name))
}

fn parse_blob_names(xml: &str) -> Result<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut names = Vec::new();
    let mut in_name = false;
    let mut text = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                in_name = event.name().into_inner() == "Name";
                text.clear();
            }
            Ok(Event::Text(event)) => {
                if in_name {
                    text.push_str(&decode_text(&event)?);
                }
            }
            Ok(Event::End(event)) => {
                if event.name().into_inner() == "Name" && !text.trim().is_empty() {
                    names.push(text.trim().to_string());
                }
                text.clear();
                in_name = false;
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(Error::Xml(error.to_string())),
        }
        buf.clear();
    }

    Ok(names)
}

/// One downloaded archive and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedArchive {
    pub path: PathBuf,
    pub from_cache: bool,
}

/// The default cache root: `$HOME/.cache/listing-intel/ptt`, or a temp path
/// when `HOME` is unavailable. Never inside the repository.
pub fn default_cache_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".cache/listing-intel/ptt"),
        None => std::env::temp_dir().join("listing-intel/ptt"),
    }
}

/// Download `PT{year}.zip` unless it is already in the cache directory.
pub fn fetch_year(year: u16, cache_dir: &Path) -> Result<FetchedArchive> {
    std::fs::create_dir_all(cache_dir)?;
    let path = cache_dir.join(format!("PT{year}.zip"));
    if path.is_file() {
        return Ok(FetchedArchive {
            path,
            from_cache: true,
        });
    }

    let transport = PttHttp::new()?;
    let url = ptt_url_with(&transport, year)?;
    let bytes = transport.get_bytes(&url)?;
    std::fs::write(&path, bytes)?;
    Ok(FetchedArchive {
        path,
        from_cache: false,
    })
}

/// One year's matches plus the archive they came from.
#[derive(Debug, Clone, PartialEq)]
pub struct PttLookup {
    pub archive: FetchedArchive,
    pub transfers: Vec<Transfer>,
}

/// Find every transfer for `span` in the archive for `year`.
pub fn transfers_for_span(year: u16, span: &str, cache_dir: &Path) -> Result<PttLookup> {
    let archive = fetch_year(year, cache_dir)?;
    let target = normalize_span(span);
    if target.is_empty() {
        return Err(Error::BadInput("SPAN is empty".to_string()));
    }

    let file = File::open(&archive.path)?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut transfers = Vec::new();
    let mut seen = HashSet::new();

    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let name = entry.name().map_err(Error::Zip)?.to_string();
        if !name.to_ascii_lowercase().ends_with(".xml") {
            continue;
        }
        let reader = BufReader::new(&mut entry);
        for transfer in transfers_from_xml(reader, &target)? {
            let key = identity_key(&transfer);
            if seen.insert(key) {
                transfers.push(transfer);
            }
        }
    }

    Ok(PttLookup { archive, transfers })
}

fn identity_key(transfer: &Transfer) -> String {
    format!(
        "{}|{:?}|{:?}|{:?}|{:?}",
        transfer.span,
        transfer.dln,
        transfer.close_date,
        transfer
            .price
            .map(|price| (price * 10_000.0).round() as i64),
        transfer.street
    )
}

/// Parse a single PTT XML document and keep the formData blocks for `span`.
fn transfers_from_xml<R: BufRead>(reader: R, span: &str) -> Result<Vec<Transfer>> {
    let target = normalize_span(span);
    let mut reader = Reader::from_reader(reader);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut text = String::new();
    let mut form: Option<Form> = None;
    let mut party: Option<PartyState> = None;
    let mut transfers = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(event)) => {
                let name = event.name().into_inner().as_bytes().to_vec();
                text.clear();
                match name.as_slice() {
                    b"formData" => {
                        form = Some(Form::default());
                        party = None;
                    }
                    b"seller" if form.is_some() => {
                        party = Some(PartyState {
                            kind: Some(PartyKind::Seller),
                            party: Party::default(),
                        });
                    }
                    b"buyer" if form.is_some() => {
                        party = Some(PartyState {
                            kind: Some(PartyKind::Buyer),
                            party: Party::default(),
                        });
                    }
                    b"buyerSeller" if form.is_some() => {
                        party = Some(PartyState {
                            kind: None,
                            party: Party::default(),
                        });
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(event)) => {
                text.push_str(&decode_text(&event)?);
            }
            Ok(Event::End(event)) => {
                let name = event.name().into_inner().as_bytes().to_vec();
                if name == b"formData" {
                    if let Some(done) = form.take() {
                        if normalize_span(done.span.as_deref().unwrap_or_default()) == target {
                            transfers.push(done.into_transfer());
                        }
                    }
                    party = None;
                } else if let Some(current) = form.as_mut() {
                    match name.as_slice() {
                        b"seller" | b"buyer" | b"buyerSeller" => {
                            if let Some(state) = party.take()
                                && let Some(kind) = state.kind
                            {
                                current.parties.push((kind, state.party));
                            }
                        }
                        _ => apply_leaf(current, &mut party, &name, text.trim()),
                    }
                }
                text.clear();
            }
            Ok(Event::Empty(event)) => {
                let name = event.name().into_inner().as_bytes().to_vec();
                if let Some(current) = form.as_mut() {
                    apply_leaf(current, &mut party, &name, "");
                }
                text.clear();
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(error) => return Err(Error::Xml(error.to_string())),
        }
        buf.clear();
    }

    Ok(transfers)
}

fn decode_text(event: &quick_xml::events::BytesText<'_>) -> Result<String> {
    let content = event.xml10_content();
    let unescaped =
        quick_xml::escape::unescape(&content).map_err(|error| Error::Xml(error.to_string()))?;
    Ok(unescaped.into_owned())
}

fn apply_leaf(form: &mut Form, party: &mut Option<PartyState>, name: &[u8], value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    let owned = || value.to_string();

    if let Some(state) = party.as_mut() {
        match name {
            b"lastName" => state.party.last = Some(owned()),
            b"firstName" => state.party.first = Some(owned()),
            b"initial" => state.party.initial = Some(owned()),
            b"buyerOrSeller" => {
                state.kind = match value.to_ascii_lowercase().as_str() {
                    "seller" => Some(PartyKind::Seller),
                    "buyer" => Some(PartyKind::Buyer),
                    _ => state.kind,
                };
            }
            _ => {}
        }
        return;
    }

    match name {
        b"receivedDate" => form.received_date = normalize_date(value),
        b"postedDate" => form.posted_date = normalize_date(value),
        b"DLN" | b"returnID" if form.dln.is_none() => form.dln = Some(owned()),
        b"propertyLocationStreet" => form.street = Some(owned()),
        b"propertyLocationCity" => form.town = Some(owned()),
        b"closingDate" => form.close_date = normalize_date(value),
        b"landSize" => form.acres = value.parse().ok(),
        b"totalPricePaid" | b"valuePaidOrTransferred" => form.price = value.parse().ok(),
        b"realPropertyPricePaid" | b"realPropValuePaidOrTrans" => {
            form.real_property_price = value.parse().ok();
        }
        b"span" => form.span = Some(owned()),
        b"townCode" => form.town_code = Some(owned()),
        b"parcelIDNo" | b"townParcelIDNo" => form.parcel_id = Some(owned()),
        b"grandListCategory" | b"townGrandListCategory" => form.category = Some(owned()),
        b"sellerLastName" => form.inline_seller.last = Some(owned()),
        b"sellerFirstName" => form.inline_seller.first = Some(owned()),
        b"sellerEntityName" => form.inline_seller.entity = Some(owned()),
        b"buyerLastName" => form.inline_buyer.last = Some(owned()),
        b"buyerFirstName" => form.inline_buyer.first = Some(owned()),
        b"buyerEntityName" => form.inline_buyer.entity = Some(owned()),
        _ => {}
    }
}

fn normalize_date(value: &str) -> Option<String> {
    let value = value.trim();
    for format in ["%Y-%m-%d", "%m/%d/%Y"] {
        if let Ok(date) = NaiveDate::parse_from_str(value, format) {
            return Some(date.to_string());
        }
    }
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// Strip hyphens and whitespace. Both `999-999-10001` and `99999910001` map here.
pub fn normalize_span(span: &str) -> String {
    span.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_uppercase())
        .collect()
}

/// Render an eleven-character SPAN in the parcel layer's `999-999-10001` form.
pub fn format_span(span: &str) -> String {
    let normalized = normalize_span(span);
    if normalized.len() == 11 {
        format!(
            "{}-{}-{}",
            &normalized[..3],
            &normalized[3..6],
            &normalized[6..]
        )
    } else {
        normalized
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartyKind {
    Seller,
    Buyer,
}

#[derive(Debug, Default, Clone)]
struct Party {
    entity: Option<String>,
    last: Option<String>,
    first: Option<String>,
    initial: Option<String>,
}

impl Party {
    fn is_empty(&self) -> bool {
        self.entity.is_none()
            && self.last.is_none()
            && self.first.is_none()
            && self.initial.is_none()
    }

    fn render(&self) -> Option<String> {
        if let Some(entity) = self.entity.as_deref() {
            let entity = entity.trim();
            if !entity.is_empty() {
                return Some(entity.to_string());
            }
        }
        let joined = [
            self.first.as_deref(),
            self.initial.as_deref(),
            self.last.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
        (!joined.is_empty()).then_some(joined)
    }
}

#[derive(Debug, Clone)]
struct PartyState {
    kind: Option<PartyKind>,
    party: Party,
}

#[derive(Debug, Default)]
struct Form {
    span: Option<String>,
    close_date: Option<String>,
    price: Option<f64>,
    real_property_price: Option<f64>,
    acres: Option<f64>,
    dln: Option<String>,
    received_date: Option<String>,
    posted_date: Option<String>,
    street: Option<String>,
    town: Option<String>,
    town_code: Option<String>,
    parcel_id: Option<String>,
    category: Option<String>,
    inline_seller: Party,
    inline_buyer: Party,
    parties: Vec<(PartyKind, Party)>,
}

impl Form {
    fn into_transfer(self) -> Transfer {
        let mut sellers = Vec::new();
        let mut buyers = Vec::new();

        if let Some(name) = self.inline_seller.render() {
            sellers.push(name);
        }
        if let Some(name) = self.inline_buyer.render() {
            buyers.push(name);
        }
        for (kind, party) in self.parties {
            if party.is_empty() {
                continue;
            }
            if let Some(name) = party.render() {
                match kind {
                    PartyKind::Seller => sellers.push(name),
                    PartyKind::Buyer => buyers.push(name),
                }
            }
        }

        Transfer {
            span: format_span(self.span.as_deref().unwrap_or_default()),
            close_date: self.close_date,
            price: self.price,
            deed_book: None,
            deed_page: None,
            exemption: None,
            property_category: self.category,
            acres: self.acres,
            source: "ptt".to_string(),
            dln: self.dln,
            received_date: self.received_date,
            posted_date: self.posted_date,
            street: self.street,
            town: self.town,
            real_property_price_paid: self.real_property_price,
            town_code: self.town_code,
            parcel_id: self.parcel_id,
            seller: sellers.first().cloned(),
            buyer: buyers.first().cloned(),
            sellers,
            buyers,
        }
    }
}

/// Parse one XML document from a string. Used by the offline fixture test.
#[cfg(test)]
fn parse_transfers_xml(xml: &str, span: &str) -> Result<Vec<Transfer>> {
    transfers_from_xml(std::io::Cursor::new(xml.as_bytes()), span)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    struct FakeTransport {
        head: u16,
        listing: RefCell<Vec<(String, String)>>,
    }

    impl FakeTransport {
        fn new(head: u16, listing: Vec<(String, String)>) -> Self {
            Self {
                head,
                listing: RefCell::new(listing),
            }
        }
    }

    impl PttTransport for FakeTransport {
        fn head_status(&self, _url: &str) -> Result<u16> {
            Ok(self.head)
        }

        fn get_bytes(&self, _url: &str) -> Result<Vec<u8>> {
            Err(Error::BadInput("network disabled in test".to_string()))
        }

        fn get_text(&self, url: &str) -> Result<String> {
            self.listing
                .borrow()
                .iter()
                .find(|(needle, _)| url.contains(needle))
                .map(|(_, body)| body.clone())
                .ok_or_else(|| Error::BadInput("unexpected listing URL".to_string()))
        }
    }

    fn sample_xml() -> &'static str {
        include_str!("../../../../fixtures/ptt/sample.xml")
    }

    #[test]
    fn parses_synthetic_form_data() {
        let transfers = parse_transfers_xml(sample_xml(), "99999910001").unwrap();

        assert_eq!(transfers.len(), 1);
        let transfer = &transfers[0];
        assert_eq!(transfer.source, "ptt");
        assert_eq!(transfer.span, "999-999-10001");
        assert_eq!(transfer.close_date.as_deref(), Some("2020-11-18"));
        assert_eq!(transfer.price, Some(95_000.0));
        assert_eq!(transfer.street.as_deref(), Some("1 SAMPLE ROAD"));
        assert_eq!(transfer.town.as_deref(), Some("Exampleville"));
        assert_eq!(transfer.dln.as_deref(), Some("DK 000000001"));
        assert_eq!(transfer.seller.as_deref(), Some("ALEX L EXAMPLE"));
        assert_eq!(transfer.buyer.as_deref(), Some("JAMIE SAMPLE"));
    }

    #[test]
    fn parses_newer_efiling_shape() {
        let xml = r#"
            <root><formData><formHeader>
              <receivedDate>02/05/2025</receivedDate>
              <postedDate>02/05/2025</postedDate>
              <returnID>571265216</returnID>
              <sellerLastName>EXAMPLE</sellerLastName>
              <sellerFirstName>ALEX</sellerFirstName>
              <buyerLastName>SAMPLE</buyerLastName>
              <buyerFirstName>JAMIE</buyerFirstName>
              <propertyLocationStreet>1 SAMPLE ROAD</propertyLocationStreet>
              <propertyLocationCity>Exampleville</propertyLocationCity>
              <landSize>2.04</landSize>
              <span>99999910001</span>
              <townCode>999</townCode>
              <closingDate>01/03/2025</closingDate>
              <valuePaidOrTransferred>200000.0000</valuePaidOrTransferred>
              <realPropValuePaidOrTrans>200000.0000</realPropValuePaidOrTrans>
              <townParcelIDNo>00-000</townParcelIDNo>
              <townGrandListCategory>02</townGrandListCategory>
            </formHeader><buyerSellerList><buyerSeller>
              <buyerOrSeller>Seller</buyerOrSeller>
              <lastName>PARTNER</lastName>
              <firstName>ROBIN</firstName>
            </buyerSeller></buyerSellerList></formData></root>
        "#;

        let transfers = parse_transfers_xml(xml, "999-999-10001").unwrap();

        assert_eq!(transfers.len(), 1);
        let transfer = &transfers[0];
        assert_eq!(transfer.close_date.as_deref(), Some("2025-01-03"));
        assert_eq!(transfer.price, Some(200_000.0));
        assert_eq!(transfer.sellers, vec!["ALEX EXAMPLE", "ROBIN PARTNER"]);
        assert_eq!(transfer.buyers, vec!["JAMIE SAMPLE"]);
        assert_eq!(transfer.dln.as_deref(), Some("571265216"));
    }

    #[test]
    fn span_normalizes_spotted_and_unspotted_forms() {
        assert_eq!(normalize_span("999-999-10001"), "99999910001");
        assert_eq!(normalize_span(" 999 999 10001 "), "99999910001");
        assert_eq!(
            normalize_span("999-999-10001"),
            normalize_span("99999910001")
        );
        assert_eq!(format_span("99999910001"), "999-999-10001");
    }

    #[test]
    fn canonical_year_url_has_the_expected_shape() {
        assert_eq!(
            canonical_zip_url(2020),
            "https://taxpttrpublicblob.blob.core.usgovcloudapi.net/taxpttrpublic/property_transfer_files/Archive/PT2020/property_transfer_files.zip"
        );
    }

    #[test]
    fn missing_year_archive_returns_a_clear_error() {
        let empty = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
            <EnumerationResults><Blobs /><NextMarker /></EnumerationResults>";
        let transport = FakeTransport::new(
            404,
            vec![
                (
                    "prefix=property_transfer_files/Archive/PT1999/".to_string(),
                    empty.to_string(),
                ),
                (
                    "prefix=property_transfer_files/Archive/".to_string(),
                    empty.to_string(),
                ),
            ],
        );

        let error = ptt_url_with(&transport, 1999).unwrap_err();
        assert!(matches!(error, Error::NoArchive(1999)));
        assert!(error.to_string().contains("1999"));
    }

    #[test]
    fn falls_back_to_sibling_year_directory() {
        let empty = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
            <EnumerationResults><Blobs /><NextMarker /></EnumerationResults>";
        let listing = "<?xml version=\"1.0\" encoding=\"utf-8\"?><EnumerationResults><Blobs>\
            <Blob><Name>property_transfer_files/Archive/PT2025_All/PT20250101_20251231.zip</Name></Blob>\
            </Blobs></EnumerationResults>";
        let transport = FakeTransport::new(
            404,
            vec![
                (
                    "prefix=property_transfer_files/Archive/PT2025/".to_string(),
                    empty.to_string(),
                ),
                (
                    "prefix=property_transfer_files/Archive/".to_string(),
                    listing.to_string(),
                ),
            ],
        );

        let url = ptt_url_with(&transport, 2025).unwrap();
        assert!(url.ends_with("PT2025_All/PT20250101_20251231.zip"));
    }

    #[test]
    fn canonical_url_wins_when_it_exists() {
        let transport = FakeTransport::new(200, Vec::new());
        assert_eq!(
            ptt_url_with(&transport, 2020).unwrap(),
            canonical_zip_url(2020)
        );
    }
}
