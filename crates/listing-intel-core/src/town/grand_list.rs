//! Killington grand list: link discovery, download, workbook parse, and match.
//!
//! The 2026 workbook and the 2025 workbook do not share a column layout. Every
//! column is located by header text, never by a fixed index. The parcel match
//! uses the five-digit SPAN suffix, then checks that the owner surname or house
//! number appears in the row.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use calamine::{Data, Reader, open_workbook_auto};

use super::TownTransport;
use crate::error::{Error, Result};

/// One parsed grand list row.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GrandListRow {
    pub year: i32,
    pub owner: String,
    pub address: String,
    pub parcel_no: String,
    /// The five-digit SPAN suffix used as the join key.
    pub span_suffix: String,
    pub acres: Option<f64>,
    pub assessed: Option<i64>,
    pub homestead: Option<i64>,
    pub cat: Option<i64>,
    pub total_tax: Option<f64>,
    pub source_url: String,
    pub retrieved_at: String,
}

/// One grand list link found on the listers page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrandListLink {
    pub year: i32,
    pub url: String,
}

/// The latest and prior year links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrandListLinks {
    pub latest: GrandListLink,
    pub prior: Option<GrandListLink>,
}

/// A suffix match plus any sanity-check conflict.
#[derive(Debug, Clone, PartialEq)]
pub struct MatchedRow {
    pub row: GrandListRow,
    pub conflict: Option<String>,
}

/// The result of looking for one SPAN suffix in a parsed workbook.
#[derive(Debug, Clone, PartialEq)]
pub enum GrandListMatch {
    Matched(Box<MatchedRow>),
    Missing(String),
}

#[derive(Debug, Clone, Copy)]
struct Columns {
    owners1: usize,
    owners2: Option<usize>,
    number: usize,
    street: usize,
    parcel: Option<usize>,
    span: usize,
    cat: Option<usize>,
    acres: Option<usize>,
    assessed: Option<usize>,
    homestead: Option<usize>,
    total_tax: Option<usize>,
}

/// Find every grand list anchor with a four-digit year, keeping the latest and
/// the prior year. Relative hrefs are resolved against the listers page.
pub fn parse_grand_list_links(html: &str, base_url: &str) -> Result<GrandListLinks> {
    let mut by_year: BTreeMap<i32, String> = BTreeMap::new();
    for (href, text) in anchors(html) {
        let upper = text.to_ascii_uppercase();
        if !upper.contains("GRAND LIST") {
            continue;
        }
        if !href.to_ascii_lowercase().ends_with(".xlsx") {
            continue;
        }
        let Some(year) = find_year(&text) else {
            continue;
        };
        by_year
            .entry(year)
            .or_insert_with(|| resolve_url(base_url, &href));
    }

    let mut rows: Vec<GrandListLink> = by_year
        .into_iter()
        .map(|(year, url)| GrandListLink { year, url })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.year));

    let mut iter = rows.into_iter();
    let latest = iter.next().ok_or_else(|| Error::BadResponse {
        url: base_url.to_string(),
        message: "no GRAND LIST .xlsx link with a four-digit year".to_string(),
    })?;
    Ok(GrandListLinks {
        latest,
        prior: iter.next(),
    })
}

/// Download one workbook unless the cache already holds a non-empty file.
pub fn ensure_download<T: TownTransport>(
    transport: &T,
    cache_dir: &Path,
    year: i32,
    url: &str,
) -> Result<PathBuf> {
    std::fs::create_dir_all(cache_dir)?;
    let path = cache_dir.join(format!("grand-list-{year}.xlsx"));
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 0) {
        return Ok(path);
    }
    let bytes = transport.get_bytes(url)?;
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// Parse the first worksheet, mapping columns by header text in row 0.
pub fn parse_workbook(
    path: &Path,
    year: i32,
    source_url: &str,
    retrieved_at: &str,
) -> Result<Vec<GrandListRow>> {
    let mut workbook = open_workbook_auto(path)?;
    let range = workbook
        .worksheet_range_at(0)
        .transpose()?
        .ok_or_else(|| Error::BadResponse {
            url: path.display().to_string(),
            message: "workbook has no worksheets".to_string(),
        })?;

    let mut rows = range.rows();
    let header: Vec<String> = rows
        .next()
        .ok_or_else(|| Error::BadResponse {
            url: path.display().to_string(),
            message: "worksheet is empty".to_string(),
        })?
        .iter()
        .map(|cell| normalize_header(&cell_text(cell)))
        .collect();
    let columns = map_columns(&header).ok_or_else(|| Error::BadResponse {
        url: path.display().to_string(),
        message: "grand list headers do not match a known layout".to_string(),
    })?;

    let mut parsed = Vec::new();
    for row in rows {
        if let Some(record) = parse_row(row, columns, year, source_url, retrieved_at) {
            parsed.push(record);
        }
    }
    Ok(parsed)
}

/// Normalize the SPAN suffix: last segment of a full SPAN, trim, drop a trailing
/// `.0`, keep digits, then left-pad to five characters.
pub fn normalize_suffix(raw: &str) -> Option<String> {
    let text = raw.trim();
    let text = text.rsplit('-').next().unwrap_or(text).trim();
    let text = text.strip_suffix(".0").unwrap_or(text);
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    Some(format!("{digits:0>5}"))
}

/// Find a row by suffix. A suffix match with no owner or house-number token is
/// returned with a conflict, never treated as a miss.
pub fn find_by_suffix(
    rows: &[GrandListRow],
    raw_suffix: &str,
    owner_hint: Option<&str>,
    house_hint: Option<&str>,
) -> GrandListMatch {
    let suffix = normalize_suffix(raw_suffix).unwrap_or_else(|| raw_suffix.trim().to_string());
    let Some(row) = rows.iter().find(|row| row.span_suffix == suffix) else {
        return GrandListMatch::Missing(format!("no grand list row carries SPAN suffix {suffix}"));
    };

    let owner_matches = owner_hint
        .and_then(surname_token)
        .is_some_and(|token| row.owner.to_ascii_uppercase().contains(&token));
    let house_matches = house_hint.is_some_and(|house| {
        row.address
            .split_whitespace()
            .any(|token| token.trim_matches(|c: char| !c.is_ascii_digit()) == house)
    });
    let has_hint = owner_hint.and_then(surname_token).is_some() || house_hint.is_some();
    let conflict = (has_hint && !owner_matches && !house_matches).then(|| {
        format!(
            "SPAN {suffix} matched, but neither the owner surname nor the house number appears in the row"
        )
    });

    GrandListMatch::Matched(Box::new(MatchedRow {
        row: row.clone(),
        conflict,
    }))
}

fn parse_row(
    row: &[Data],
    columns: Columns,
    year: i32,
    source_url: &str,
    retrieved_at: &str,
) -> Option<GrandListRow> {
    let span_raw = cell_text(row.get(columns.span)?);
    let span_suffix = normalize_suffix(&span_raw)?;

    let owners1 = cell_text(row.get(columns.owners1)?);
    let owners2 = columns
        .owners2
        .and_then(|index| row.get(index))
        .map(cell_text)
        .unwrap_or_default();
    let owner = match (owners1.is_empty(), owners2.is_empty()) {
        (true, true) => String::new(),
        (true, false) => owners2,
        (false, true) => owners1,
        (false, false) => format!("{owners1} & {owners2}"),
    };

    let number = cell_text(row.get(columns.number)?);
    let street = cell_text(row.get(columns.street)?);
    let address = [number, street]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");

    let parcel_no = columns
        .parcel
        .and_then(|index| row.get(index))
        .map(cell_text)
        .unwrap_or_default();

    Some(GrandListRow {
        year,
        owner,
        address,
        parcel_no,
        span_suffix,
        acres: columns
            .acres
            .and_then(|index| row.get(index))
            .and_then(|cell| parse_number(&cell_text(cell))),
        assessed: columns
            .assessed
            .and_then(|index| row.get(index))
            .and_then(|cell| parse_number(&cell_text(cell)))
            .map(|value| value as i64),
        homestead: columns
            .homestead
            .and_then(|index| row.get(index))
            .and_then(|cell| parse_number(&cell_text(cell)))
            .map(|value| value as i64),
        cat: columns
            .cat
            .and_then(|index| row.get(index))
            .and_then(|cell| parse_number(&cell_text(cell)))
            .map(|value| value as i64),
        total_tax: columns
            .total_tax
            .and_then(|index| row.get(index))
            .and_then(|cell| parse_number(&cell_text(cell))),
        source_url: source_url.to_string(),
        retrieved_at: retrieved_at.to_string(),
    })
}

fn map_columns(header: &[String]) -> Option<Columns> {
    let find = |needle: &str| header.iter().position(|text| text.contains(needle));
    let number = find("E-911 ADDRESS")?;
    let street = if header.get(number + 1).is_some_and(|text| text.is_empty()) {
        number + 1
    } else {
        find("STREET").unwrap_or(number + 1)
    };
    Some(Columns {
        owners1: find("OWNERS(1)")?,
        owners2: find("OWNERS(2)"),
        number,
        street,
        parcel: find("TAX MAP/PARCEL"),
        span: find("SPAN")?,
        cat: find("CAT"),
        acres: find("TOTAL ACRES"),
        assessed: find("ASSESSED VALUE"),
        homestead: find("HOMESTEAD VALUE"),
        total_tax: find("TOTAL TAX"),
    })
}

fn normalize_header(text: &str) -> String {
    text.to_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(value) => value.trim().to_string(),
        Data::Float(value) => format_number(*value),
        Data::Int(value) => value.to_string(),
        Data::Bool(value) => value.to_string(),
        Data::DateTime(value) => value.to_string(),
        Data::DateTimeIso(value) => value.clone(),
        Data::DurationIso(value) => value.clone(),
        Data::Error(value) => format!("{value:?}"),
    }
}

fn format_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn parse_number(text: &str) -> Option<f64> {
    let cleaned: String = text
        .chars()
        .filter(|character| character.is_ascii_digit() || *character == '.' || *character == '-')
        .collect();
    if cleaned.is_empty() || cleaned == "-" || cleaned == "." {
        None
    } else {
        cleaned.parse().ok()
    }
}

fn surname_token(owner: &str) -> Option<String> {
    const STOP: [&str; 8] = ["LLC", "INC", "TRUST", "THE", "AND", "ESTATE", "OF", "C/O"];
    owner
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.len() >= 3)
        .map(str::to_ascii_uppercase)
        .find(|token| !STOP.contains(&token.as_str()))
}

fn anchors(html: &str) -> Vec<(String, String)> {
    let lower = html.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut index = 0;
    while let Some(offset) = lower[index..].find("<a") {
        let start = index + offset;
        let after = start + 2;
        let boundary = lower[after..].chars().next();
        if !matches!(boundary, Some(character) if character.is_ascii_whitespace() || character == '>')
        {
            index = after;
            continue;
        }
        let Some(tag_end) = lower[after..].find('>').map(|offset| after + offset) else {
            break;
        };
        let tag = &html[start..=tag_end];
        let href = attr(tag, "href");
        let close = lower[tag_end..]
            .find("</a>")
            .map(|offset| tag_end + offset)
            .unwrap_or(html.len());
        if let Some(href) = href {
            found.push((
                decode_entities(&href).trim().to_string(),
                plain_text(&html[tag_end + 1..close]),
            ));
        }
        index = (close + 4).min(html.len());
        if index == html.len() {
            break;
        }
    }
    found
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(offset) = lower[search..].find(name) {
        let start = search + offset;
        let after = start + name.len();
        let preceded = start == 0 || tag.as_bytes()[start - 1].is_ascii_whitespace();
        if preceded {
            let rest = tag[after..].trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim_start();
                let quote = rest.as_bytes().first().copied()?;
                if quote == b'"' || quote == b'\'' {
                    let value = &rest[1..];
                    let end = value.find(quote as char)?;
                    return Some(value[..end].to_string());
                }
            }
        }
        search = after;
    }
    None
}

fn plain_text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(character),
            _ => {}
        }
    }
    decode_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_year(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    (0..bytes.len().saturating_sub(3)).find_map(|index| {
        let slice = &bytes[index..index + 4];
        let digits = slice.iter().all(u8::is_ascii_digit);
        let before = index == 0 || !bytes[index - 1].is_ascii_digit();
        let after = index + 4 == bytes.len() || !bytes[index + 4].is_ascii_digit();
        if digits && before && after {
            let year: i32 = text[index..index + 4].parse().ok()?;
            (1900..=2100).contains(&year).then_some(year)
        } else {
            None
        }
    })
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        if let Some(end) = tail.find(';') {
            if let Some(character) = entity_char(&tail[1..end]) {
                out.push(character);
                rest = &tail[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

fn entity_char(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ if name.starts_with("#x") || name.starts_with("#X") => {
            u32::from_str_radix(&name[2..], 16)
                .ok()
                .and_then(char::from_u32)
        }
        _ if name.starts_with('#') => name[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

/// Resolve an href against an absolute base URL.
pub fn resolve_url(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    if let Some(rest) = href.strip_prefix("//") {
        return format!("https://{rest}");
    }
    if href.starts_with('/') {
        if let Some(scheme_end) = base.find("://") {
            let host_start = scheme_end + 3;
            let host_end = base[host_start..]
                .find('/')
                .map(|offset| host_start + offset)
                .unwrap_or(base.len());
            return format!("{}{}", &base[..host_end], href);
        }
    }
    let directory = base.rsplit_once('/').map(|(dir, _)| dir).unwrap_or(base);
    format!("{directory}/{href}")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/town")
            .join(name)
    }

    #[test]
    fn extracts_latest_and_prior_links() {
        let html = r#"
            <a href="&#xA; /uploads/2026_Grand_List.xlsx">2026 As Billed GRAND LIST</a>
            <a href="/uploads/2025_Grand_List.xlsx">2025 Killington Grand List</a>
            <a href="/uploads/notes.docx">2024 notes</a>
        "#;
        let links = parse_grand_list_links(html, "https://www.killingtontown.com/listers").unwrap();

        assert_eq!(links.latest.year, 2026);
        assert_eq!(
            links.latest.url,
            "https://www.killingtontown.com/uploads/2026_Grand_List.xlsx"
        );
        let prior = links.prior.expect("prior link");
        assert_eq!(prior.year, 2025);
        assert_eq!(
            prior.url,
            "https://www.killingtontown.com/uploads/2025_Grand_List.xlsx"
        );
    }

    #[test]
    fn header_mapping_handles_both_layouts() {
        let rows_2026 = parse_workbook(
            &fixture("grand-list-2026.xlsx"),
            2026,
            "https://example.test/2026.xlsx",
            "2026-12-01",
        )
        .unwrap();
        let rows_2025 = parse_workbook(
            &fixture("grand-list-2025.xlsx"),
            2025,
            "https://example.test/2025.xlsx",
            "2026-12-01",
        )
        .unwrap();

        let first_2026 = rows_2026
            .iter()
            .find(|row| row.span_suffix == "10001")
            .unwrap();
        assert_eq!(first_2026.parcel_no, "99-001");
        assert_eq!(first_2026.assessed, Some(250_000));
        assert_eq!(first_2026.acres, Some(1.0));
        assert_eq!(first_2026.homestead, Some(250_000));
        assert_eq!(first_2026.cat, None);
        assert_eq!(first_2026.total_tax, None);
        assert_eq!(first_2026.address, "1 TEST ROAD");

        let first_2025 = rows_2025
            .iter()
            .find(|row| row.span_suffix == "10001")
            .unwrap();
        assert_eq!(first_2025.parcel_no, "99-001");
        assert_eq!(first_2025.assessed, Some(100_000));
        assert_eq!(first_2025.acres, Some(1.0));
        assert_eq!(first_2025.cat, Some(1));
        assert_eq!(first_2025.total_tax, Some(2_000.0));
    }

    #[test]
    fn span_suffix_normalizes_integer_padded_text_and_full_span() {
        assert_eq!(normalize_suffix("10001").as_deref(), Some("10001"));
        assert_eq!(normalize_suffix("     10001").as_deref(), Some("10001"));
        assert_eq!(normalize_suffix("999-999-10001").as_deref(), Some("10001"));
        assert_eq!(normalize_suffix("10001.0").as_deref(), Some("10001"));
        assert_eq!(normalize_suffix("  42 ").as_deref(), Some("00042"));
        assert_eq!(normalize_suffix("   "), None);
    }

    #[test]
    fn finds_parcel_by_suffix() {
        let rows = parse_workbook(
            &fixture("grand-list-2026.xlsx"),
            2026,
            "https://example.test/2026.xlsx",
            "2026-12-01",
        )
        .unwrap();

        let found = find_by_suffix(&rows, "10002", Some("SAMPLE OWNER TWO"), Some("2"));
        match found {
            GrandListMatch::Matched(matched) => {
                assert_eq!(matched.row.owner, "SAMPLE OWNER TWO");
                assert_eq!(matched.row.assessed, Some(400_000));
                assert_eq!(matched.conflict, None);
            }
            GrandListMatch::Missing(message) => panic!("unexpected miss: {message}"),
        }
    }

    #[test]
    fn missing_suffix_is_a_named_gap() {
        let rows = parse_workbook(
            &fixture("grand-list-2026.xlsx"),
            2026,
            "https://example.test/2026.xlsx",
            "2026-12-01",
        )
        .unwrap();

        match find_by_suffix(&rows, "99999", Some("NOBODY"), Some("999")) {
            GrandListMatch::Missing(message) => {
                assert!(message.contains("99999"));
                assert!(message.contains("SPAN suffix"));
            }
            GrandListMatch::Matched(_) => panic!("unexpected match"),
        }
    }

    #[test]
    fn suffix_match_without_a_token_is_a_conflict_not_a_miss() {
        let rows = parse_workbook(
            &fixture("grand-list-2026.xlsx"),
            2026,
            "https://example.test/2026.xlsx",
            "2026-12-01",
        )
        .unwrap();

        match find_by_suffix(&rows, "10001", Some("UNRELATED"), Some("123")) {
            GrandListMatch::Matched(matched) => {
                assert_eq!(matched.row.assessed, Some(250_000));
                assert!(matched.conflict.unwrap().contains("neither"));
            }
            GrandListMatch::Missing(_) => panic!("unexpected miss"),
        }
    }
}
