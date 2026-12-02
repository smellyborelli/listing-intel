//! Facts read from saved records when the live lookups miss.
//!
//! The report reads the extracted `.txt` files under `records/`, never a PDF.
//! The parsers are label-driven and town-agnostic: a value is taken only when
//! the text names it. A field the text does not carry stays `None`.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::town::tax::annual_estimate;

/// The source label for an assessor-card figure.
pub const ASSESSOR_RECORD_SOURCE: &str = "records/assessor-card.pdf";
/// The source label for a grand-list figure.
pub const GRAND_LIST_RECORD_SOURCE: &str = "records/town/grand-list.pdf";

/// The most bytes read from one text file.
const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;

/// Facts the deal sheet can use when VCGI or the assessor card is empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordFacts {
    pub address: Option<String>,
    pub owner: Option<String>,
    pub span: Option<String>,
    pub assessed: Option<i64>,
    pub building_value: Option<i64>,
    pub land_value: Option<i64>,
    pub beds: Option<f64>,
    pub baths: Option<f64>,
    pub living_area_sqft: Option<i64>,
    pub year_built: Option<i64>,
    pub acres: Option<f64>,
    pub tax_map: Option<String>,
    /// The tax computed from the assessment and the town rate, or the total tax
    /// the grand list prints when the rate is not in the pack.
    pub tax: Option<f64>,
    pub tax_rate: Option<f64>,
    /// The non-resident rate when the rate document lists both classes.
    pub tax_rate_nonresident: Option<f64>,
    pub tax_class: Option<String>,
    pub tax_fy: Option<i32>,
    /// The tax column on the grand-list row, used only when no rate is known.
    pub grand_list_tax: Option<f64>,
    pub last_sale_date: Option<String>,
    pub last_sale_price: Option<i64>,
    pub book: Option<String>,
    pub page: Option<String>,
    /// True when at least one value came from the assessor-card text.
    #[serde(default)]
    pub assessor_source: bool,
    /// True when at least one value came from the grand-list text.
    #[serde(default)]
    pub grand_list_source: bool,
}

impl RecordFacts {
    pub fn is_empty(&self) -> bool {
        self.address.is_none()
            && self.owner.is_none()
            && self.span.is_none()
            && self.assessed.is_none()
            && self.building_value.is_none()
            && self.land_value.is_none()
            && self.beds.is_none()
            && self.baths.is_none()
            && self.living_area_sqft.is_none()
            && self.year_built.is_none()
            && self.acres.is_none()
            && self.tax_map.is_none()
            && self.tax.is_none()
            && self.last_sale_date.is_none()
            && self.last_sale_price.is_none()
    }

    /// The source label for an assessor-card figure.
    pub fn assessor_source_label(&self) -> &'static str {
        ASSESSOR_RECORD_SOURCE
    }

    /// The source label for a grand-list figure.
    pub fn grand_list_source_label(&self) -> &'static str {
        GRAND_LIST_RECORD_SOURCE
    }

    /// The address, owner, SPAN, and assessment come from the grand-list group
    /// when it was read; the assessor card supplies them otherwise.
    pub fn parcel_source(&self) -> &'static str {
        if self.grand_list_source {
            GRAND_LIST_RECORD_SOURCE
        } else {
            ASSESSOR_RECORD_SOURCE
        }
    }

    pub fn building_source(&self) -> &'static str {
        ASSESSOR_RECORD_SOURCE
    }

    pub fn tax_source(&self) -> &'static str {
        self.parcel_source()
    }

    pub fn last_sale_source(&self) -> &'static str {
        ASSESSOR_RECORD_SOURCE
    }

    /// Fill every field this record does not already carry. A value already
    /// read from a document wins over a later document.
    fn fill_missing(&mut self, other: &RecordFacts) {
        fill(&mut self.address, &other.address);
        fill(&mut self.owner, &other.owner);
        fill(&mut self.span, &other.span);
        fill(&mut self.assessed, &other.assessed);
        fill(&mut self.building_value, &other.building_value);
        fill(&mut self.land_value, &other.land_value);
        fill(&mut self.beds, &other.beds);
        fill(&mut self.baths, &other.baths);
        fill(&mut self.living_area_sqft, &other.living_area_sqft);
        fill(&mut self.year_built, &other.year_built);
        fill(&mut self.acres, &other.acres);
        fill(&mut self.tax_map, &other.tax_map);
        fill(&mut self.tax, &other.tax);
        fill(&mut self.tax_rate, &other.tax_rate);
        fill(&mut self.tax_class, &other.tax_class);
        fill(&mut self.grand_list_tax, &other.grand_list_tax);
        fill(&mut self.last_sale_date, &other.last_sale_date);
        fill(&mut self.last_sale_price, &other.last_sale_price);
        fill(&mut self.book, &other.book);
        fill(&mut self.page, &other.page);
        self.assessor_source |= other.assessor_source;
        self.grand_list_source |= other.grand_list_source;
    }
}

fn fill<T: Clone>(target: &mut Option<T>, source: &Option<T>) {
    if target.is_none() {
        *target = source.clone();
    }
}

/// Read every `.txt` file under `dir` and assemble the facts.
///
/// `address_hint` is the address on the command line. It selects the right
/// grand-list line when the file carries every parcel in the town.
pub fn collect_record_facts(dir: &Path, address_hint: Option<&str>) -> Option<RecordFacts> {
    let texts = read_text_files(dir);
    if texts.is_empty() {
        return None;
    }

    let mut assessor = RecordFacts::default();
    for (path, text) in &texts {
        if text_kind(path) == TextKind::Assessor {
            let facts = parse_assessor_text(text);
            assessor.fill_missing(&facts);
        }
    }

    let mut facts = assessor.clone();
    for (path, text) in &texts {
        if text_kind(path) == TextKind::GrandList {
            let grand = parse_grand_list_text(
                text,
                address_hint,
                facts.owner.as_deref(),
                facts.span.as_deref(),
            );
            if let Some(grand) = grand {
                // The grand-list group is the precise parcel row, so its
                // address, owner, SPAN, and assessment win.
                if grand.address.is_some() {
                    facts.address = grand.address.clone();
                }
                if grand.owner.is_some() {
                    facts.owner = grand.owner.clone();
                }
                if grand.span.is_some() {
                    facts.span = grand.span.clone();
                }
                if grand.assessed.is_some() {
                    facts.assessed = grand.assessed;
                }
                facts.fill_missing(&grand);
                facts.grand_list_source = true;
            }
        }
    }

    let mut best_rate = None;
    for (path, text) in &texts {
        if text_kind(path) == TextKind::TaxRate
            && let Some(rate) = parse_tax_rate_text(text)
            && best_rate
                .as_ref()
                .is_none_or(|current: &ParsedRate| rate.fy.unwrap_or(0) > current.fy.unwrap_or(0))
        {
            best_rate = Some(rate);
        }
    }
    if let Some(rate) = best_rate {
        facts.tax_rate = rate.rate;
        facts.tax_rate_nonresident = rate.nonresident;
        // The rate document names a rate, not the parcel. The class comes only
        // from a grand-list CAT or HMSTD marker, so it stays whatever the
        // grand-list text set.
        facts.tax_fy = rate.fy;
        if let Some(assessed) = facts.assessed.filter(|value| *value > 0)
            && let Some(rate_value) = facts.tax_rate
        {
            facts.tax = Some(annual_estimate(assessed, rate_value));
        }
    }

    if facts.tax.is_none()
        && let Some(total) = facts.grand_list_tax
    {
        // The column is a tax, not a class: leave `tax_class` to a CAT or
        // HMSTD marker.
        facts.tax = Some(total);
    }

    if facts.is_empty() { None } else { Some(facts) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextKind {
    Assessor,
    GrandList,
    TaxRate,
    Other,
}

fn text_kind(path: &str) -> TextKind {
    let lower = path.to_ascii_lowercase();
    if lower.contains("assessor") || lower.contains("property-card") || lower.contains("vgsi") {
        TextKind::Assessor
    } else if lower.contains("grand-list") || lower.contains("grandlist") {
        TextKind::GrandList
    } else if lower.contains("rate") {
        TextKind::TaxRate
    } else {
        TextKind::Other
    }
}

fn read_text_files(dir: &Path) -> Vec<(String, String)> {
    let mut paths = Vec::new();
    collect_text_paths(dir, &mut paths);
    paths.sort();

    let mut texts = Vec::new();
    for path in paths {
        let Some(bytes) = read_capped(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let relative = path
            .strip_prefix(dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        texts.push((relative, text));
    }
    texts
}

fn collect_text_paths(dir: &Path, paths: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        items.push(entry);
    }
    items.sort_by_key(|entry| entry.file_name());

    for entry in items {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_text_paths(&entry.path(), paths);
        } else if kind.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("txt"))
        {
            paths.push(entry.path());
        }
    }
}

fn read_capped(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_TEXT_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Parse one assessor-card text into the fields the deal sheet uses.
pub fn parse_assessor_text(text: &str) -> RecordFacts {
    let lines = text_lines(text);
    let mut facts = RecordFacts {
        assessor_source: true,
        ..RecordFacts::default()
    };

    facts.address = labelled_value(
        &lines,
        &[
            "property address",
            "911 address",
            "location",
            "situs",
            "address",
        ],
    );
    facts.owner = labelled_value(
        &lines,
        &["owner name", "taxpayer", "owner of record", "owner"],
    );
    facts.span = labelled_value(&lines, &["span", "mblu", "parcel id"])
        .and_then(|value| normalize_span(&value));
    facts.assessed = labelled_money(
        &lines,
        &[
            "total assessed value",
            "assessed value",
            "total assessed",
            "total value",
            "total real",
            "appraised value",
            "assessed",
        ],
    );
    facts.building_value = labelled_money(
        &lines,
        &[
            "building value",
            "improvement value",
            "improvements",
            "building",
        ],
    );
    facts.land_value = labelled_money(&lines, &["land value", "land"]);
    facts.beds = labelled_number(&lines, &["bedrooms", "bedroom", "beds", "beds count"])
        .or_else(|| labelled_number(&lines, &["br"]));
    facts.baths = parse_baths(&lines);
    facts.living_area_sqft = labelled_number(
        &lines,
        &[
            "living area",
            "bld area",
            "building area",
            "finished area",
            "square feet",
            "sq ft",
            "sqft",
        ],
    )
    .map(|value| value as i64);
    facts.year_built = labelled_number(&lines, &["year built", "built"])
        .filter(|year| (1700.0..=2100.0).contains(year))
        .map(|year| year as i64);
    facts.acres = labelled_number(&lines, &["total acres", "acres", "lot size"]);
    facts.tax_map = labelled_value(&lines, &["tax map"]);

    let (book, page) = labelled_book_page(&lines);
    facts.book = book;
    facts.page = page;

    if let Some(sale) = find_last_sale(&lines) {
        facts.last_sale_date = sale.date;
        facts.last_sale_price = sale.price;
        if facts.book.is_none() {
            facts.book = sale.book;
        }
        if facts.page.is_none() {
            facts.page = sale.page;
        }
    }

    facts
}

/// Parse a grand-list text and return the line group for the parcel.
///
/// The group is found by a SPAN line, then scored by the address house number
/// and street, the owner surname, and the full SPAN. A town file can hold
/// thousands of rows; only the matching group becomes facts.
pub fn parse_grand_list_text(
    text: &str,
    address_hint: Option<&str>,
    owner_hint: Option<&str>,
    span_hint: Option<&str>,
) -> Option<RecordFacts> {
    let lines = text_lines(text);
    let mut best: Option<(i32, RecordFacts)> = None;

    for (index, line) in lines.iter().enumerate() {
        if !line.to_ascii_lowercase().contains("span:") {
            continue;
        }
        let start = block_start(&lines, index);
        let end = block_end(&lines, index);
        let group = &lines[start..end];
        let anchor = index - start;
        let score = group_score(group, anchor, address_hint, owner_hint, span_hint);
        if score <= 0 && (address_hint.is_some() || owner_hint.is_some() || span_hint.is_some()) {
            continue;
        }
        let facts = facts_from_group(group, anchor);
        if facts.span.is_none() && facts.assessed.is_none() {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|(best_score, _)| score > *best_score)
        {
            best = Some((score, facts));
        }
    }

    best.map(|(_, facts)| facts)
}

/// A dashed rule between parcels in a printed grand list.
fn is_block_separator(line: &str) -> bool {
    line.trim()
        .chars()
        .filter(|character| *character == '-')
        .count()
        >= 10
}

/// The parcel block starts after the last separator above the SPAN line.
///
/// A block is one parcel: the owner and total value sit above the SPAN, the
/// acreage tail below it. A short block is only a few lines, so the old fixed
/// look-back reached into the parcel above; the separator keeps the block to
/// its own rows.
fn block_start(lines: &[String], span_index: usize) -> usize {
    let lookback = span_index.saturating_sub(30);
    for index in (lookback..span_index).rev() {
        if is_block_separator(&lines[index]) {
            return index + 1;
        }
    }
    span_index.saturating_sub(12)
}

/// The block ends at the first separator at or after the SPAN line.
fn block_end(lines: &[String], span_index: usize) -> usize {
    lines
        .iter()
        .enumerate()
        .skip(span_index)
        .find(|(_, line)| is_block_separator(line))
        .map(|(index, _)| index)
        .unwrap_or_else(|| (span_index + 8).min(lines.len()))
}

/// A tax rate read from the town rate text.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRate {
    /// The resident rate when the document lists one, else the single rate.
    pub rate: Option<f64>,
    /// The non-resident rate when the document lists both classes.
    pub nonresident: Option<f64>,
    pub class: &'static str,
    pub fy: Option<i32>,
}

/// Labels for the non-resident class. `non-resident` contains `resident`,
/// so these are stripped before a line is tested for the resident label.
const NONRESIDENT_LABELS: [&str; 5] = [
    "non-resident",
    "non resident",
    "nonresident",
    "non-res",
    "nonres",
];

/// Parse the first or resident rate on the town rate text.
pub fn parse_tax_rate_text(text: &str) -> Option<ParsedRate> {
    let lines = text_lines(text);
    let fy = find_fy(&lines);
    let mut resident = None;
    let mut nonresident = None;
    let mut generic = None;

    for (index, line) in lines.iter().enumerate() {
        let lower = line.to_ascii_lowercase();
        let has_nonresident = NONRESIDENT_LABELS.iter().any(|label| lower.contains(label));
        let mut resident_text = lower.clone();
        for label in NONRESIDENT_LABELS {
            resident_text = resident_text.replace(label, " ");
        }
        let has_resident =
            resident_text.contains("resident") || resident_text.contains("homestead");
        if !(has_nonresident
            || has_resident
            || lower.contains("total") && lower.contains("rate")
            || lower.contains("tax rate"))
        {
            continue;
        }
        let mut numbers = rate_numbers(line);
        // A minutes sentence can wrap before its number, so a labelled line
        // takes the missing rate from the next one or two lines.
        let needed = match (has_nonresident, has_resident) {
            (true, true) => 2,
            (true, false) | (false, true) => 1,
            (false, false) => 0,
        };
        if numbers.len() < needed {
            numbers.extend(lookahead_rate_numbers(
                &lines,
                index + 1,
                needed - numbers.len(),
            ));
        }
        let Some(first) = numbers.first().copied() else {
            continue;
        };
        if has_nonresident && has_resident {
            // One sentence carries both labels, so the first rate is the
            // resident rate and the second is the non-resident rate.
            if resident.is_none() {
                resident = Some(first);
            }
            if nonresident.is_none() {
                nonresident = numbers.get(1).copied();
            }
        } else if has_nonresident {
            if nonresident.is_none() {
                nonresident = Some(first);
            }
        } else if has_resident {
            if resident.is_none() {
                resident = Some(first);
            }
        } else if lower.contains("total") && lower.contains("rate") {
            if generic.is_none() {
                generic = Some(first);
            }
        } else if lower.contains("tax rate") && generic.is_none() {
            generic = Some(first);
        }
    }

    // A bare block such as "FY2026 Tax Rates" followed by two numbers keeps
    // the first as resident and the second as non-resident.
    if resident.is_none() && nonresident.is_none() {
        for line in &lines {
            let numbers = rate_numbers(line);
            if numbers.len() >= 2 {
                resident = Some(numbers[0]);
                nonresident = Some(numbers[1]);
                break;
            }
        }
    }

    let (rate, class) = match (resident, nonresident, generic) {
        (Some(value), _, _) => (Some(value), "resident"),
        (None, Some(value), _) => (Some(value), "nonresident"),
        (None, None, Some(value)) => (Some(value), "unknown"),
        (None, None, None) => return None,
    };
    // The second rate is exposed only when the document lists both classes;
    // a lone non-resident rate already fills `rate`.
    let nonresident = if resident.is_some() {
        nonresident
    } else {
        None
    };
    Some(ParsedRate {
        rate,
        nonresident,
        class,
        fy,
    })
}

/// Read the parcel fields from one block. `anchor` is the SPAN line inside the
/// block; the fields above it and the tail below it belong to that parcel only.
fn facts_from_group(group: &[String], anchor: usize) -> RecordFacts {
    let mut facts = RecordFacts {
        grand_list_source: true,
        ..RecordFacts::default()
    };
    let Some(span_line) = group.get(anchor) else {
        return facts;
    };
    if !span_line.to_ascii_lowercase().contains("span:") {
        return facts;
    }

    facts.span = value_after_colon(span_line, "span").and_then(|value| normalize_span(&value));

    // The parcel fields sit above the SPAN line; the tax and acreage columns
    // sit on or below it. The nearest line to the anchor wins.
    facts.address = group[..=anchor]
        .iter()
        .rev()
        .find(|line| is_address_line(line))
        .and_then(|line| {
            value_after_colon(line, "addr").or_else(|| value_after_colon(line, "address"))
        });
    facts.tax_map = group[..=anchor]
        .iter()
        .rev()
        .find(|line| line.to_ascii_lowercase().contains("tax map"))
        .and_then(|line| value_after_colon(line, "tax map"));
    facts.owner = owner_before(group, anchor);
    facts.assessed = group[..=anchor]
        .iter()
        .rev()
        .find_map(|line| group_money(std::slice::from_ref(line), &ASSESSED_LABELS));

    facts.acres = group[anchor..]
        .iter()
        .find_map(|line| group_number(std::slice::from_ref(line), "acres:"))
        .or_else(|| group_number(group, "acres:"));
    facts.grand_list_tax = group[anchor..]
        .iter()
        .find_map(|line| grand_list_tax(std::slice::from_ref(line)))
        .or_else(|| grand_list_tax(group));
    facts.tax_class = group_class(group);

    facts
}

const ASSESSED_LABELS: [&str; 4] = ["total real", "assessed value", "assessed", "total value"];

fn is_address_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("911 addr") || lower.contains("911 address")
}

fn group_score(
    group: &[String],
    anchor: usize,
    address_hint: Option<&str>,
    owner_hint: Option<&str>,
    span_hint: Option<&str>,
) -> i32 {
    let mut score = 0;
    let joined = group.join("\n");
    if let Some(span) = span_hint
        && let Some(group_span) = group
            .get(anchor)
            .and_then(|line| value_after_colon(line, "span"))
            .and_then(|value| normalize_span(&value))
        && normalize_span(span).as_deref() == Some(group_span.as_str())
    {
        score += 5;
    }
    if let Some(address) = address_hint
        && address_matches(&joined, address)
    {
        score += 4;
    }
    if let Some(owner) = owner_hint
        && let Some(token) = surname_token(owner)
        && joined.to_ascii_uppercase().contains(&token)
    {
        score += 2;
    }
    if group_money(group, &["total real", "assessed value", "assessed"]).is_some() {
        score += 1;
    }
    score
}

/// The owner line nearest above the SPAN line.
///
/// A two-line owner is one name split across lines, so the run of consecutive
/// name-like lines wins from its first line: the trailing fragment alone must
/// not replace the name above it.
fn owner_before(group: &[String], span_index: usize) -> Option<String> {
    let nearest = group[..=span_index]
        .iter()
        .rposition(|line| owner_candidate(line).is_some())?;
    let mut first = nearest;
    while first > 0 && owner_candidate(&group[first - 1]).is_some() {
        first -= 1;
    }
    owner_candidate(&group[first])
}

fn owner_candidate(line: &str) -> Option<String> {
    let head = line.split('|').next()?.trim();
    if head.len() < 4 {
        return None;
    }
    if head.chars().any(|character| character.is_ascii_digit()) {
        return None;
    }
    if head.contains(':') {
        return None;
    }
    let letters = head.chars().filter(char::is_ascii_alphabetic).count();
    if letters < 3 {
        return None;
    }
    let upper = head.chars().filter(char::is_ascii_uppercase).count();
    if upper * 2 < letters {
        return None;
    }
    const NOT_OWNER: [&str; 13] = [
        "total real",
        "tax map",
        "prop desc",
        "parcel id",
        "grand list",
        "page",
        "address",
        "town of",
        "municipal",
        "homestead",
        "span",
        "acres",
        "housesite",
    ];
    let lower = head.to_ascii_lowercase();
    if NOT_OWNER.iter().any(|word| lower.contains(word)) {
        return None;
    }
    Some(head.to_string())
}

fn group_money(group: &[String], labels: &[&str]) -> Option<i64> {
    for line in group {
        let lower = line.to_ascii_lowercase();
        for label in labels {
            if lower.contains(label) {
                return first_money(line);
            }
        }
    }
    None
}

fn group_number(group: &[String], label: &str) -> Option<f64> {
    for line in group {
        let lower = line.to_ascii_lowercase();
        if let Some(position) = lower.find(label) {
            let after = &line[position + label.len()..];
            if let Some(value) = first_decimal(after) {
                return Some(value);
            }
        }
    }
    None
}

fn grand_list_tax(group: &[String]) -> Option<f64> {
    for line in group {
        let lower = line.to_ascii_lowercase();
        if lower.contains("grand list") {
            let after = &line[lower.find("grand list")? + "grand list".len()..];
            let values = decimal_numbers(after);
            if let Some(value) = values.first() {
                return Some(*value);
            }
        }
    }
    None
}

/// The parcel class from the grand-list row, when the row marks it.
///
/// Only an explicit `CAT 1`/`CAT 2` or `HMSTD FILED` counts. The column header
/// `HOMESTEAD NONHOMESTEAD` sits on every row and says nothing about the
/// parcel, and the 2026 state file drops the CAT column.
fn group_class(group: &[String]) -> Option<String> {
    for line in group {
        let lower = line.to_ascii_lowercase();
        if lower.contains("hmstd") {
            return Some("resident".to_string());
        }
        let words: Vec<&str> = lower
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        for (index, word) in words.iter().enumerate() {
            let Some(value) = word.strip_prefix("cat") else {
                continue;
            };
            match value {
                "1" => return Some("nonresident".to_string()),
                "2" => return Some("resident".to_string()),
                "" => match words.get(index + 1).copied() {
                    Some("1") => return Some("nonresident".to_string()),
                    Some("2") => return Some("resident".to_string()),
                    _ => {}
                },
                _ => {}
            }
        }
    }
    None
}

fn value_after_colon(line: &str, label: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let position = lower.find(label)?;
    let after = &line[position + label.len()..];
    let after = after.trim_start_matches(|character: char| {
        character == ':' || character == '|' || character == '-' || character.is_whitespace()
    });
    let value = after.split('|').next().unwrap_or(after).trim();
    clean_optional(value)
}

fn labelled_value(lines: &[String], labels: &[&str]) -> Option<String> {
    for line in lines {
        let lower = line.to_ascii_lowercase();
        for label in labels {
            let Some(position) = find_label(&lower, label) else {
                continue;
            };
            let after = &line[position + label.len()..];
            if let Some(value) = clean_value(after) {
                return Some(value);
            }
        }
    }
    None
}

fn labelled_money(lines: &[String], labels: &[&str]) -> Option<i64> {
    for line in lines {
        let lower = line.to_ascii_lowercase();
        for label in labels {
            let Some(position) = find_label(&lower, label) else {
                continue;
            };
            let after = &line[position + label.len()..];
            if let Some(value) = first_money(after) {
                return Some(value);
            }
        }
    }
    None
}

fn labelled_number(lines: &[String], labels: &[&str]) -> Option<f64> {
    for line in lines {
        let lower = line.to_ascii_lowercase();
        for label in labels {
            let Some(position) = find_label(&lower, label) else {
                continue;
            };
            let after = &line[position + label.len()..];
            if let Some(value) = first_decimal(after) {
                return Some(value);
            }
        }
    }
    None
}

fn find_label(lower: &str, label: &str) -> Option<usize> {
    let mut search = 0;
    while let Some(offset) = lower[search..].find(label) {
        let position = search + offset;
        let end = position + label.len();
        let before_ok = position == 0 || !lower.as_bytes()[position - 1].is_ascii_alphanumeric();
        let after_ok = end == lower.len() || !lower.as_bytes()[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return Some(position);
        }
        search = end;
    }
    None
}

fn clean_value(after: &str) -> Option<String> {
    let value = after.trim_start_matches(|character: char| {
        character == ':'
            || character == '|'
            || character == '-'
            || character == '='
            || character.is_whitespace()
    });
    let value = value.split('|').next().unwrap_or(value).trim();
    clean_optional(value)
}

fn clean_optional(value: &str) -> Option<String> {
    let value = value
        .trim()
        .trim_matches(|character: char| character == ',' || character == ';')
        .trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn parse_baths(lines: &[String]) -> Option<f64> {
    let full = labelled_number(lines, &["full baths", "full bath"]);
    let half = labelled_number(lines, &["half baths", "half bath"]);
    if full.is_some() || half.is_some() {
        return Some(full.unwrap_or(0.0) + half.unwrap_or(0.0) * 0.5);
    }
    labelled_number(
        lines,
        &["bathrooms", "bathroom", "total baths", "baths", "bath"],
    )
}

fn normalize_span(value: &str) -> Option<String> {
    let parts: Vec<&str> = value
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() < 3 {
        return None;
    }
    Some(format!("{}-{}-{:0>5}", parts[0], parts[1], parts[2]))
}

fn text_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn first_money(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        let mut end = index;
        while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b',') {
            end += 1;
        }
        let before = start.checked_sub(1).and_then(|i| bytes.get(i)).copied();
        let after = bytes.get(end).copied();
        let in_date = matches!(before, Some(b'/') | Some(b'-'))
            || matches!(after, Some(b'/')) && end + 1 < bytes.len();
        let has_currency = before == Some(b'$');
        let has_comma = text[start..end].contains(',');
        let digits = text[start..end]
            .bytes()
            .filter(|byte| byte.is_ascii_digit())
            .count();
        if !in_date && (has_currency || has_comma || digits >= 4) {
            let value: String = text[start..end]
                .chars()
                .filter(|character| *character != ',')
                .collect();
            return value.parse().ok();
        }
        index = end.max(index + 1);
    }
    None
}

fn first_decimal(text: &str) -> Option<f64> {
    let start = text.find(|character: char| character.is_ascii_digit())?;
    let tail = &text[start..];
    let mut value = String::new();
    let mut dot_seen = false;
    for character in tail.chars() {
        if character.is_ascii_digit() {
            value.push(character);
        } else if character == '.' && !dot_seen {
            dot_seen = true;
            value.push(character);
        } else if character == ',' {
            continue;
        } else {
            break;
        }
    }
    value.parse().ok()
}

fn decimal_numbers(text: &str) -> Vec<f64> {
    let mut values = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(|character: char| character.is_ascii_digit()) {
        let tail = &rest[start..];
        let mut value = String::new();
        let mut dot_seen = false;
        for character in tail.chars() {
            if character.is_ascii_digit() {
                value.push(character);
            } else if character == '.' && !dot_seen {
                dot_seen = true;
                value.push(character);
            } else if character == ',' {
                continue;
            } else {
                break;
            }
        }
        if let Ok(number) = value.parse::<f64>() {
            values.push(number);
        }
        let consumed = value.len();
        if consumed == 0 {
            break;
        }
        rest = &tail[consumed..];
    }
    values
}

fn rate_numbers(line: &str) -> Vec<f64> {
    decimal_numbers(line)
        .into_iter()
        .filter(|value| (0.01..=20.0).contains(value))
        .collect()
}

/// The first `limit` rate numbers on the next two lines. A minutes sentence
/// can put the label on one line and its rate on the next.
fn lookahead_rate_numbers(lines: &[String], from: usize, limit: usize) -> Vec<f64> {
    let mut values = Vec::new();
    for line in lines.iter().skip(from).take(2) {
        for value in rate_numbers(line) {
            values.push(value);
            if values.len() == limit {
                return values;
            }
        }
    }
    values
}

fn find_fy(lines: &[String]) -> Option<i32> {
    let mut best = None;
    for line in lines {
        let lower = line.to_ascii_lowercase();
        if !lower.contains("fy") && !lower.contains("tax rate") {
            continue;
        }
        let values = decimal_numbers(line);
        for value in values {
            let year = value as i32;
            if (2000..=2100).contains(&year) && best.is_none_or(|current| year > current) {
                best = Some(year);
            }
        }
    }
    best
}

fn address_matches(text: &str, address: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    // The town after the comma is not a street word.
    let street = address.split(',').next().unwrap_or(address);
    let words: Vec<String> = street
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_ascii_uppercase())
        .collect();
    let Some(number) = words
        .iter()
        .find(|word| word.chars().all(|c| c.is_ascii_digit()))
    else {
        return false;
    };
    if !upper
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| word == number)
    {
        return false;
    }
    const SUFFIXES: [&str; 12] = [
        "ROAD", "RD", "STREET", "ST", "LANE", "LN", "DRIVE", "DR", "AVENUE", "AVE", "ROUTE", "RT",
    ];
    let distinctive: Vec<&String> = words
        .iter()
        .filter(|word| !word.chars().all(|character| character.is_ascii_digit()))
        .filter(|word| word.len() >= 4 && !SUFFIXES.contains(&word.as_str()))
        .collect();
    // A route address such as `4088 VT RT 14` leaves no street word to test;
    // the whole-token house number alone names the parcel. A street word that
    // does remain must still match, so the number cannot select another road.
    distinctive.is_empty() || distinctive.iter().any(|word| upper.contains(word.as_str()))
}

fn surname_token(owner: &str) -> Option<String> {
    const STOP: [&str; 8] = ["LLC", "INC", "TRUST", "THE", "AND", "ESTATE", "OF", "C/O"];
    owner
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.len() >= 3)
        .map(str::to_ascii_uppercase)
        .find(|token| !STOP.contains(&token.as_str()))
}

#[derive(Debug, Default)]
struct SaleCandidate {
    date: Option<String>,
    price: Option<i64>,
    book: Option<String>,
    page: Option<String>,
}

fn find_last_sale(lines: &[String]) -> Option<SaleCandidate> {
    let mut candidates: Vec<SaleCandidate> = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        let Some(date) = find_date(line) else {
            continue;
        };
        let price =
            first_money(line).or_else(|| lines.get(index + 1).and_then(|next| first_money(next)));
        let (book, page) = book_page_in_line(line);
        if price.is_some() || book.is_some() {
            candidates.push(SaleCandidate {
                date: Some(date),
                price,
                book,
                page,
            });
        }
    }

    if candidates.is_empty() {
        let mut date = None;
        let mut price = None;
        for (index, line) in lines.iter().enumerate() {
            let lower = line.to_ascii_lowercase();
            if date.is_none()
                && (lower.contains("last sale date")
                    || lower.contains("date sold")
                    || lower.contains("sold date")
                    || lower.contains("sale date"))
            {
                date = find_date(line)
                    .or_else(|| lines.get(index + 1).and_then(|next| find_date(next)));
            }
            if price.is_none()
                && (lower.contains("last sale price")
                    || lower.contains("sold price")
                    || lower.contains("sale price"))
            {
                price = first_money(line)
                    .or_else(|| lines.get(index + 1).and_then(|next| first_money(next)));
            }
        }
        if date.is_none() && price.is_none() {
            return None;
        }
        let (book, page) = labelled_book_page(lines);
        return Some(SaleCandidate {
            date,
            price,
            book,
            page,
        });
    }

    candidates.sort_by(|left, right| left.date.cmp(&right.date));
    candidates.pop()
}

fn labelled_book_page(lines: &[String]) -> (Option<String>, Option<String>) {
    let book = labelled_value(lines, &["deed book", "book"]);
    let page = labelled_value(lines, &["deed page", "page"]);
    (book, page)
}

fn book_page_in_line(line: &str) -> (Option<String>, Option<String>) {
    let lower = line.to_ascii_lowercase();
    if !(lower.contains("book") || lower.contains("deed") || lower.contains("bk")) {
        return (None, None);
    }
    let book = value_after_colon(line, "book")
        .or_else(|| value_after_colon(line, "bk"))
        .and_then(|value| first_money(&value))
        .map(|value| value.to_string());
    let page = value_after_colon(line, "page")
        .or_else(|| value_after_colon(line, "pg"))
        .and_then(|value| first_money(&value))
        .map(|value| value.to_string());
    (book, page)
}

fn find_date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    for index in 0..bytes.len() {
        if index + 10 > bytes.len() {
            break;
        }
        // A byte offset from the loop may fall inside a UTF-8 character.
        let Some(slice) = text.get(index..index + 10) else {
            continue;
        };
        if let Some(date) = normalize_date(slice) {
            let before_ok = index == 0 || !bytes[index - 1].is_ascii_digit();
            if before_ok {
                return Some(date);
            }
        }
    }
    None
}

fn normalize_date(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 {
        return None;
    }
    let (year, month, day) = if bytes[4] == b'-' && bytes[7] == b'-' {
        (
            value[0..4].parse::<u32>().ok()?,
            value[5..7].parse::<u32>().ok()?,
            value[8..10].parse::<u32>().ok()?,
        )
    } else if (bytes[2] == b'/' || bytes[2] == b'-') && (bytes[5] == b'/' || bytes[5] == b'-') {
        (
            value[6..10].parse::<u32>().ok()?,
            value[0..2].parse::<u32>().ok()?,
            value[3..5].parse::<u32>().ok()?,
        )
    } else {
        return None;
    };
    if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-record-facts-test-{}-{test}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const ASSESSOR: &str = "\
Vision Government Solutions
Property Address: 1224 MARSH FAMILY ROAD
Owner Name: GAUDET JESSICA A
Mblu: 285/090 11592
Total Value: $277,700
Building Value: $210,000
Land Value: $67,700
Bedrooms: 4
Full Baths: 2
Half Baths: 1
Living Area: 2,287
Year Built: 1979
Book: 145
Page: 322
Owner                Price       Certificate   Book/Page   Instrument   Sale Date
GAUDET JESSICA A     250,000     2021-0123     145/322     WARRANTY     06/15/2021
";

    const GRAND_LIST: &str = "\
--- page 366 ---
05/01/2025 Town of Hartford Grand List Page 366 of 1123
----------------------------------------------------------------
GAUDET JESSICA A | MUNICIPAL HOMESTEAD NONHOMESTEAD
PO BOX 311 |
|TOTAL REAL 277,700 277,700
WILDER VT 05088-0311 |SPEC EXEMPTION 0
TAX MAP: 12-7177 |
PROP DESC: 101 1 FAMILY |
911 ADDR: 1224 MARSH FAMILY ROAD |
PARCEL ID: 11592/ SPAN: 285-090-11592 |
HOUSESITE: 275,600 ACRES: 0.98 R1 NS |GRAND LIST 2,777.00 2,777.00
----------------------------------------------------------------
GAUDETTE CATHERINE T | MUNICIPAL HOMESTEAD NONHOMESTEAD
";

    /// Two synthetic parcels on a route: an unrelated owner first, then the
    /// subject at `4088 VT RT 14`.
    const GRAND_LIST_ROUTE: &str = "\
--- page 1 ---
SAMPLE TOWN 2026 GRAND LIST
----------------------------------------------------------------
NORTHGATE E FAMILY TRUST | MUNICIPAL HOMESTEAD NONHOMESTEAD
PO BOX 9 |
|TOTAL REAL 111,000 111,000
SAMPLE VT 05068-0009 |SPEC EXEMPTION 0
TAX MAP: 01-1001 |
PROP DESC: 101 1 FAMILY |
911 ADDR: 1200 SAMPLE HOLLOW ROAD |
PARCEL ID: 1001/ SPAN: 999-999-10001 |
HOUSESITE: 100,000 ACRES: 2.00 R1 NS |GRAND LIST 1,110.00 1,110.00
OWNER MAIL: PO BOX 9 SAMPLE VT |
DEED: BOOK 100 PAGE 10 |
SALE DATE: 01/02/2020 |
SALE PRICE: 90,000 |
----------------------------------------------------------------
QUARRY LILLA M NORTHGATE & STORM & LUCINDA MILNE | MUNICIPAL HOMESTEAD NONHOMESTEAD
PO BOX 44 |
|TOTAL REAL 250,000 250,000
SAMPLE VT 05068-0044 |SPEC EXEMPTION 0
TAX MAP: 02-2002 |
PROP DESC: 101 1 FAMILY |
911 ADDR: 4088 VT RT 14 |
PARCEL ID: 2002/ SPAN: 999-999-10002 |
HOUSESITE: 240,000 ACRES: 3.00 R1 NS |GRAND LIST 2,500.00 2,500.00
OWNER MAIL: PO BOX 44 SAMPLE VT |
DEED: BOOK 200 PAGE 20 |
SALE DATE: 02/03/2021 |
SALE PRICE: 200,000 |
----------------------------------------------------------------
";

    /// The short block layout of a printed grand list: owner lines, street,
    /// total, city, LOCA, description, SPAN, housesite, dashed rule.
    const GRAND_LIST_SHORT_BLOCKS: &str = "\
--- page 1 ---
SAMPLE TOWN 2026 GRAND LIST
----------------------------------------------------------------
NORTHGATE E FAMILY TRUST
NORTHGATE CLARK E
1200 SAMPLE HOLLOW ROAD
TOTAL REAL 185,600
SAMPLE VT 05068
LOCA: 01-1001
PROP DESC: 101 1 FAMILY
PARCEL ID: 1001/ SPAN: 999-999-10001
HOUSESITE: 100,000 ACRES: 2.00
----------------------------------------------------------------
QUARRY LILLA M NORTHGATE
QUARRY LUCINDA MILNE
4088 VT RT 14
TOTAL REAL 269,600
SAMPLE VT 05068
LOCA: 02-2002
PROP DESC: 101 1 FAMILY
PARCEL ID: 2002/ SPAN: 999-999-10002
HOUSESITE: 240,000 ACRES: 3.00
----------------------------------------------------------------
";

    const GRAND_LIST_CLASS: &str = "\
----------------------------------------------------------------
SAMPLE OWNER ONE
1 TEST ROAD
TOTAL REAL 250,000
SAMPLE VT 05068
CAT 2
PROP DESC: 101 1 FAMILY
PARCEL ID: 1001/ SPAN: 999-999-10001
HOUSESITE: 200,000 ACRES: 1.00
----------------------------------------------------------------
";

    const TAX_RATES: &str = "\
FY2026 Tax Rates
Resident: 1.0000
Non-Resident: 0.9000
";

    #[test]
    fn an_assessor_card_text_parses_the_labelled_fields() {
        let facts = parse_assessor_text(ASSESSOR);

        assert_eq!(facts.address.as_deref(), Some("1224 MARSH FAMILY ROAD"));
        assert_eq!(facts.owner.as_deref(), Some("GAUDET JESSICA A"));
        assert_eq!(facts.span.as_deref(), Some("285-090-11592"));
        assert_eq!(facts.assessed, Some(277_700));
        assert_eq!(facts.building_value, Some(210_000));
        assert_eq!(facts.land_value, Some(67_700));
        assert_eq!(facts.beds, Some(4.0));
        assert_eq!(facts.baths, Some(2.5));
        assert_eq!(facts.living_area_sqft, Some(2_287));
        assert_eq!(facts.year_built, Some(1979));
        assert_eq!(facts.last_sale_date.as_deref(), Some("2021-06-15"));
        assert_eq!(facts.last_sale_price, Some(250_000));
        assert_eq!(facts.book.as_deref(), Some("145"));
        assert_eq!(facts.page.as_deref(), Some("322"));
    }

    #[test]
    fn the_grand_list_group_is_selected_by_address() {
        let facts = parse_grand_list_text(
            GRAND_LIST,
            Some("1224 Marsh Family Rd Hartford, VT 05001"),
            None,
            None,
        )
        .expect("grand list facts");

        assert_eq!(facts.owner.as_deref(), Some("GAUDET JESSICA A"));
        assert_eq!(facts.span.as_deref(), Some("285-090-11592"));
        assert_eq!(facts.address.as_deref(), Some("1224 MARSH FAMILY ROAD"));
        assert_eq!(facts.assessed, Some(277_700));
        assert_eq!(facts.tax_map.as_deref(), Some("12-7177"));
        assert_eq!(facts.acres, Some(0.98));
    }

    #[test]
    fn a_route_address_selects_the_subject_grand_list_group() {
        let facts = parse_grand_list_text(
            GRAND_LIST_ROUTE,
            Some("4088 VT Route 14, Millbrook, VT 05068"),
            None,
            None,
        )
        .expect("grand list facts");

        assert_eq!(
            facts.owner.as_deref(),
            Some("QUARRY LILLA M NORTHGATE & STORM & LUCINDA MILNE")
        );
        assert_eq!(facts.address.as_deref(), Some("4088 VT RT 14"));
        assert_eq!(facts.span.as_deref(), Some("999-999-10002"));
        assert_eq!(facts.assessed, Some(250_000));
    }

    #[test]
    fn a_route_address_matches_on_the_house_number_alone() {
        // `VT RT 14` leaves no street word after the suffix, so the house
        // number is the only token that can match.
        assert!(address_matches(
            "911 ADDR: 40 VT RT 14 |",
            "40 VT Route 14, Sample, VT 05068"
        ));
        assert!(!address_matches(
            "911 ADDR: 4088 VT RT 14 |",
            "40 VT Route 14, Sample, VT 05068"
        ));
    }

    #[test]
    fn a_street_word_still_guards_the_house_number() {
        assert!(address_matches(
            "911 ADDR: 40 SAMPLE ROAD |",
            "40 Sample Road, Sample, VT 05068"
        ));
        assert!(!address_matches(
            "911 ADDR: 40 SAMPLE ROAD |",
            "40 Other Road, Sample, VT 05068"
        ));
    }

    #[test]
    fn a_sentence_with_both_rate_labels_keeps_the_first_rate_resident() {
        let text = "FY2026 Tax Rates\n\
set the homestead tax rates at $1.7372 and the non-resident tax rate at $1.9333\n";

        let rate = parse_tax_rate_text(text).expect("rate");

        assert_eq!(rate.rate, Some(1.7372));
        assert_eq!(rate.class, "resident");
        assert_eq!(rate.fy, Some(2026));
    }

    #[test]
    fn a_short_grand_list_block_reads_only_its_own_parcel() {
        let facts = parse_grand_list_text(
            GRAND_LIST_SHORT_BLOCKS,
            Some("4088 VT Route 14, Sample, VT 05068"),
            None,
            None,
        )
        .expect("grand list facts");

        // The first line of the owner run, not the parcel above.
        assert_eq!(facts.owner.as_deref(), Some("QUARRY LILLA M NORTHGATE"));
        assert_eq!(facts.span.as_deref(), Some("999-999-10002"));
        assert_eq!(facts.assessed, Some(269_600));
    }

    #[test]
    fn a_wrapped_rate_sentence_keeps_the_nonresident_rate() {
        let text = "\
FY2026 Tax Rates
New Tax Rate: a motion to set the homestead tax rates at $1.7372 and the non-resident tax rate at
$1.9333 and a second followed.
";

        let rate = parse_tax_rate_text(text).expect("rate");

        assert_eq!(rate.rate, Some(1.7372));
        assert_eq!(rate.nonresident, Some(1.9333));
        assert_eq!(rate.class, "resident");
    }

    #[test]
    fn a_two_line_owner_keeps_the_first_line() {
        let text = "\
----------------------------------------------------------------
QUARRY, LILLA M, NORTHGATE & STORM | MUNICIPAL HOMESTEAD NONHOMESTEAD
LUCINDA MILNE |LAND 86,000
4088 VT RT 14
TOTAL REAL 269,600
SAMPLE VT 05068
LOCA: 02-2002
PROP DESC: 101 1 FAMILY
PARCEL ID: 2002/ SPAN: 999-999-10002
HOUSESITE: 240,000 ACRES: 3.00
----------------------------------------------------------------
";

        let facts =
            parse_grand_list_text(text, Some("4088 VT Route 14"), None, None).expect("facts");

        assert_eq!(
            facts.owner.as_deref(),
            Some("QUARRY, LILLA M, NORTHGATE & STORM")
        );
        assert_eq!(facts.span.as_deref(), Some("999-999-10002"));
    }

    #[test]
    fn the_class_comes_only_from_a_grand_list_cat_or_hmstd_marker() {
        let cat_two = parse_grand_list_text(GRAND_LIST_CLASS, None, None, None).expect("facts");
        assert_eq!(cat_two.tax_class.as_deref(), Some("resident"));

        let cat_one = GRAND_LIST_CLASS.replace("CAT 2", "CAT 1");
        let cat_one = parse_grand_list_text(&cat_one, None, None, None).expect("facts");
        assert_eq!(cat_one.tax_class.as_deref(), Some("nonresident"));

        let hmstd = GRAND_LIST_CLASS.replace("CAT 2", "HMSTD FILED");
        let hmstd = parse_grand_list_text(&hmstd, None, None, None).expect("facts");
        assert_eq!(hmstd.tax_class.as_deref(), Some("resident"));

        // The column header alone is not a class.
        let header = GRAND_LIST_CLASS.replace("CAT 2", "MUNICIPAL HOMESTEAD NONHOMESTEAD");
        let header = parse_grand_list_text(&header, None, None, None).expect("facts");
        assert_eq!(header.tax_class, None);
    }

    #[test]
    fn the_rate_document_does_not_set_the_parcel_class() {
        let dir = temp_dir("rate-class");
        fs::create_dir_all(dir.join("town/text")).unwrap();
        fs::write(dir.join("town/text/grand-list.txt"), GRAND_LIST).unwrap();
        fs::write(dir.join("town/text/tax-rates.txt"), TAX_RATES).unwrap();

        let facts = collect_record_facts(&dir, None).expect("facts");

        assert_eq!(facts.tax_class, None);
        assert_eq!(facts.tax_rate, Some(1.0));
        assert_eq!(facts.tax_rate_nonresident, Some(0.9));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_grand_list_group_scores_the_span_and_owner() {
        let facts = parse_grand_list_text(
            GRAND_LIST,
            None,
            Some("GAUDET JESSICA A"),
            Some("285-090-11592"),
        )
        .expect("grand list facts");

        assert_eq!(facts.owner.as_deref(), Some("GAUDET JESSICA A"));
        assert_eq!(facts.assessed, Some(277_700));
    }

    #[test]
    fn the_town_rate_computes_the_tax() {
        let dir = temp_dir("computed-tax");
        fs::create_dir_all(dir.join("assessor/text")).unwrap();
        fs::create_dir_all(dir.join("town/text")).unwrap();
        fs::write(dir.join("assessor/text/assessor-card.txt"), ASSESSOR).unwrap();
        fs::write(dir.join("town/text/grand-list.txt"), GRAND_LIST).unwrap();
        fs::write(dir.join("town/text/tax-rates.txt"), TAX_RATES).unwrap();

        let facts = collect_record_facts(&dir, Some("1224 Marsh Family Rd Hartford, VT 05001"))
            .expect("facts");

        assert_eq!(facts.assessed, Some(277_700));
        assert_eq!(facts.tax_rate, Some(1.0));
        assert_eq!(facts.tax_rate_nonresident, Some(0.9));
        assert_eq!(facts.tax, Some(2_777.0));
        // The rate document names rates, not the parcel's class.
        assert_eq!(facts.tax_class, None);
        assert_eq!(facts.last_sale_price, Some(250_000));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_rate_uses_the_grand_list_tax_column() {
        let dir = temp_dir("grand-list-tax");
        fs::create_dir_all(dir.join("town/text")).unwrap();
        fs::write(dir.join("town/text/grand-list.txt"), GRAND_LIST).unwrap();

        let facts = collect_record_facts(&dir, None).expect("facts");

        assert_eq!(facts.tax, Some(2_777.0));
        // The row's HOMESTEAD column header is not a class marker.
        assert_eq!(facts.tax_class, None);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn no_text_yields_none() {
        let dir = temp_dir("empty");
        assert!(collect_record_facts(&dir, None).is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_nonresident_rate_is_used_when_no_resident_rate_exists() {
        let rate = parse_tax_rate_text("FY2026\nNon-Resident: 0.9000\n").expect("rate");
        assert_eq!(rate.rate, Some(0.9));
        assert_eq!(rate.class, "nonresident");
    }

    #[test]
    fn a_date_and_price_on_different_lines_is_one_sale() {
        let text = "Sale Date\n06/15/2021\nSold Price\n$250,000\n";
        let facts = parse_assessor_text(text);

        assert_eq!(facts.last_sale_date.as_deref(), Some("2021-06-15"));
        assert_eq!(facts.last_sale_price, Some(250_000));
    }
}
