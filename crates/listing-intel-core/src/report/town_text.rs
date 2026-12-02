//! Town document excerpts: the useful lines from the town text files.
//!
//! The rules are town-agnostic. A line is selected by the parcel owner words
//! or the parcel address words, never by a town name or a fixed column.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Folder that holds the extracted town text, relative to the pack.
pub const TOWN_TEXT_DIR: &str = "records/town/text";

/// The most bytes read from one text file.
const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// Owner words that do not name the parcel owner.
const OWNER_STOP_WORDS: [&str; 5] = ["TRUSTEES", "TRUST", "ESTATE", "REVOCABLE", "LIVING"];

/// One town document and the lines the report shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownText {
    /// For example `Grand list` or `Tax warrant book142-pg18`.
    pub label: String,
    /// Relative to the pack, for example `records/town/text/grand-list.txt`.
    pub file: String,
    /// The selected lines.
    pub excerpt: String,
    /// True when an owner or address token matched.
    pub matched: bool,
    /// Total lines in the file that was read.
    pub lines: usize,
}

/// The document type, from the file stem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DocumentKind {
    GrandList,
    TaxRates,
    TaxWarrant,
    Other,
}

/// Read every `.txt` file under `records/town/text/` and select an excerpt.
pub fn collect_town_text(
    out_dir: &Path,
    owner: Option<&str>,
    address: Option<&str>,
) -> Vec<TownText> {
    let tokens = match_tokens(owner, address);
    let mut paths = Vec::new();
    collect_text_paths(&out_dir.join(TOWN_TEXT_DIR), &mut paths);
    paths.sort();

    let mut documents = Vec::new();
    for path in paths {
        let Some(bytes) = read_capped(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "record".to_string());
        let lines: Vec<&str> = text.lines().collect();
        let (excerpt, matched) = excerpt_for(kind_for_stem(&stem), &lines, &tokens);
        let relative = path.strip_prefix(out_dir).unwrap_or(&path);
        documents.push(TownText {
            label: label_for_stem(&stem),
            file: slash_path(relative),
            excerpt,
            matched,
            lines: lines.len(),
        });
    }
    documents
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

/// The path with `/` separators, for a report that is the same on every host.
fn slash_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// The owner words and address words that can select a document line.
#[derive(Debug, Default)]
struct MatchTokens {
    owner: Vec<String>,
    address: Vec<String>,
    /// The first owner word: the surname that names the parcel owner. A
    /// middle name is not a surname and can belong to another parcel.
    strong_owner: Option<String>,
    /// The address house number.
    strong_address: Option<String>,
}

fn match_tokens(owner: Option<&str>, address: Option<&str>) -> MatchTokens {
    let mut tokens = MatchTokens::default();
    if let Some(owner) = owner {
        for word in words(owner) {
            if word.chars().count() > 3
                && !OWNER_STOP_WORDS
                    .iter()
                    .any(|stop| stop.eq_ignore_ascii_case(word))
            {
                if tokens.strong_owner.is_none() {
                    tokens.strong_owner = Some(word.to_lowercase());
                }
                push_token(&mut tokens.owner, word);
            }
        }
    }
    if let Some(address) = address {
        let street = address.split(',').next().unwrap_or(address);
        let mut house_number_seen = false;
        for word in words(street) {
            if !house_number_seen && word.chars().all(|character| character.is_ascii_digit()) {
                if tokens.strong_address.is_none() {
                    tokens.strong_address = Some(word.to_lowercase());
                }
                push_token(&mut tokens.address, word);
                house_number_seen = true;
            } else if word.chars().count() > 3 {
                push_token(&mut tokens.address, word);
            }
        }
    }
    tokens
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn push_token(tokens: &mut Vec<String>, word: &str) {
    let token = word.to_lowercase();
    if !tokens.contains(&token) {
        tokens.push(token);
    }
}

fn label_for_stem(stem: &str) -> String {
    let lower = stem.to_ascii_lowercase();
    if lower.contains("grandlist") || lower.contains("grand-list") {
        "Grand list".to_string()
    } else if lower.contains("tax-rate") || lower.contains("taxrate") || lower.starts_with("rate") {
        "Tax rates".to_string()
    } else if lower.contains("warrant") || lower.contains("delinq") || is_book_page(&lower) {
        format!("Tax warrant {stem}")
    } else {
        format!("Town document {stem}")
    }
}

/// `book142-pg18` and `book100-page2` name a warrant page.
fn is_book_page(lower: &str) -> bool {
    let Some(rest) = lower.strip_prefix("book") else {
        return false;
    };
    let digits = rest
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .count();
    digits > 0 && rest[digits..].contains("pg")
}

fn kind_for_stem(stem: &str) -> DocumentKind {
    let lower = stem.to_ascii_lowercase();
    if lower.contains("grandlist") || lower.contains("grand-list") {
        DocumentKind::GrandList
    } else if lower.contains("tax-rate") || lower.contains("taxrate") || lower.starts_with("rate") {
        DocumentKind::TaxRates
    } else if lower.contains("warrant") || lower.contains("delinq") || is_book_page(&lower) {
        DocumentKind::TaxWarrant
    } else {
        DocumentKind::Other
    }
}

fn excerpt_for(kind: DocumentKind, lines: &[&str], tokens: &MatchTokens) -> (String, bool) {
    // The surname and the house number name this parcel. A middle name or a
    // street word can select another parcel, so the strong tokens win when
    // the file carries one.
    let mut matches = strong_matching_lines(lines, tokens);
    if matches.is_empty() {
        matches = matching_lines(lines, &tokens.owner);
        matches.extend(matching_address_lines(lines, &tokens.address));
    }
    matches.sort_unstable();
    matches.dedup();

    if matches.is_empty() {
        return (String::new(), false);
    }

    let (before, after, cap) = match kind {
        DocumentKind::GrandList => (6, 6, 24),
        DocumentKind::TaxRates => (1, 3, 24),
        DocumentKind::TaxWarrant => (2, 2, 24),
        DocumentKind::Other => (1, 2, 12),
    };
    // A block-form document marks each parcel with a dashed separator. The
    // excerpt keeps the whole block and stops at the separators, so a
    // neighbour's lines never enter the window.
    let windows = if lines.iter().any(|line| is_block_separator(line)) {
        block_windows(&matches, lines)
    } else {
        merge_windows(&matches, before, after, usize::MAX, lines.len())
    };
    (lines_from_windows(lines, &windows, cap), true)
}

/// A line of dashes, equals signs, or underscores that divides parcel blocks.
fn is_block_separator(line: &str) -> bool {
    let trimmed = line.trim();
    let dashes = trimmed
        .chars()
        .filter(|&character| character == '-')
        .count();
    dashes >= 3
        && trimmed
            .chars()
            .all(|character| matches!(character, '-' | '=' | '_'))
}

/// The parcel block that holds a matched line. The block starts after the
/// previous separator and ends at the next separator.
fn block_bounds(lines: &[&str], index: usize) -> Option<(usize, usize)> {
    let start = lines[..index]
        .iter()
        .rposition(|line| is_block_separator(line))
        .map_or(0, |separator| separator + 1);
    let end = lines[index..]
        .iter()
        .position(|line| is_block_separator(line))
        .map_or(lines.len(), |offset| index + offset);
    (start < end).then_some((start, end))
}

/// The merged parcel blocks that hold the matched lines.
fn block_windows(matches: &[usize], lines: &[&str]) -> Vec<(usize, usize)> {
    let mut blocks: Vec<(usize, usize)> = matches
        .iter()
        .filter_map(|&index| block_bounds(lines, index))
        .collect();
    blocks.sort_unstable();

    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in blocks {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// The lines that carry the surname or the house number: the two tokens that
/// name this parcel and not its neighbours.
fn strong_matching_lines(lines: &[&str], tokens: &MatchTokens) -> Vec<usize> {
    let owner = tokens.strong_owner.iter().cloned().collect::<Vec<_>>();
    let mut matches = matching_lines(lines, &owner);
    if let Some(number) = &tokens.strong_address {
        matches.extend(matching_lines(lines, std::slice::from_ref(number)));
    }
    matches
}

fn matching_lines(lines: &[&str], tokens: &[String]) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| contains_token(line, tokens))
        .map(|(index, _)| index)
        .collect()
}

/// An address line carries the house number and a street word. A line that
/// only names the town, such as a page header or a mailing city, is not a
/// match. When the address has no house number, any address word will do.
fn matching_address_lines(lines: &[&str], tokens: &[String]) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| contains_address_token(line, tokens))
        .map(|(index, _)| index)
        .collect()
}

fn contains_address_token(line: &str, tokens: &[String]) -> bool {
    if tokens.is_empty() {
        return false;
    }
    let lower = line.to_lowercase();
    let number = tokens.iter().find(|token| is_number(token));
    let words: Vec<&str> = words(&lower).collect();
    let Some(number) = number else {
        return tokens.iter().any(|token| lower.contains(token));
    };
    if !words.iter().any(|word| word == number) {
        return false;
    }
    let street_words: Vec<&String> = tokens.iter().filter(|token| !is_number(token)).collect();
    street_words.is_empty()
        || street_words
            .iter()
            .any(|token| lower.contains(token.as_str()))
}

fn is_number(token: &str) -> bool {
    !token.is_empty() && token.chars().all(|character| character.is_ascii_digit())
}

fn contains_token(line: &str, tokens: &[String]) -> bool {
    let lower = line.to_lowercase();
    tokens.iter().any(|token| {
        if token.chars().all(|character| character.is_ascii_digit()) {
            words(&lower).any(|word| word == token)
        } else {
            lower.contains(token)
        }
    })
}

/// Merge line windows that touch or overlap. The order is the line order.
fn merge_windows(
    matches: &[usize],
    before: usize,
    after: usize,
    limit: usize,
    line_count: usize,
) -> Vec<(usize, usize)> {
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for &index in matches {
        let start = index.saturating_sub(before);
        let end = (index + after + 1).min(line_count);
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged.truncate(limit);
    merged
}

fn lines_from_windows(lines: &[&str], windows: &[(usize, usize)], cap: usize) -> String {
    let mut selected = Vec::new();
    for &(start, end) in windows {
        for line in &lines[start..end] {
            if line.trim().is_empty() {
                continue;
            }
            selected.push(line.trim_end());
            if selected.len() == cap {
                return selected.join("\n");
            }
        }
    }
    selected.join("\n")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn excerpt(
        kind: DocumentKind,
        text: &str,
        owner: Option<&str>,
        address: Option<&str>,
    ) -> (String, bool) {
        let lines: Vec<&str> = text.lines().collect();
        let tokens = match_tokens(owner, address);
        excerpt_for(kind, &lines, &tokens)
    }

    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-town-text-test-{}-{test}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_owner_match_selects_the_grand_list_line() {
        let text = "\
Grand list 2026
ROW 01
ROW 02
SMITH JOHN 1 TEST ROAD 250000
ROW 05
ROW 06
ROW 07
ROW 08
";

        let (excerpt, matched) = excerpt(DocumentKind::GrandList, text, Some("SMITH JOHN"), None);

        assert!(matched);
        assert!(excerpt.contains("SMITH JOHN 1 TEST ROAD 250000"));
    }

    #[test]
    fn an_address_match_selects_the_line() {
        let text = "\
Grand list
ROW 01
ROW 02
40 TEST ROAD 250000
ROW 05
";

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            text,
            Some("OTHER OWNER"),
            Some("40 Test Road, Sample, VT"),
        );

        assert!(matched);
        assert!(excerpt.contains("40 TEST ROAD 250000"));
    }

    #[test]
    fn an_owner_match_beats_the_house_number_inside_an_amount() {
        let mut rows: Vec<String> = (1..=20)
            .map(|index| format!("ROW {index:02} TOTAL 1048,700"))
            .collect();
        rows.push("TEST OWNER 40 TEST ROAD 250000".to_string());
        rows.extend((1..=5).map(|index| format!("TAIL {index:02} 1048,700")));
        let text = rows.join("\n");

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            &text,
            Some("TEST OWNER"),
            Some("40 TEST ROAD"),
        );

        assert!(matched);
        assert!(excerpt.contains("TEST OWNER"));
    }

    #[test]
    fn a_common_middle_name_does_not_select_another_parcel() {
        // The subject owner carries NORTHGATE as a middle name. The earlier
        // parcel's owner is NORTHGATE too, so an any-token match selects the
        // wrong parcel and the earlier window fills the cap.
        let text = "\
Grand list 2026
ROW 01
ROW 02
NORTHGATE E FAMILY TRUST 1200 SAMPLE HOLLOW ROAD 111000
ROW 04
ROW 05
ROW 06
ROW 07
ROW 08
ROW 09
ROW 10
ROW 11
ROW 12
ROW 13
QUARRY LILLA M NORTHGATE & STORM & LUCINDA MILNE 4088 SAMPLE ROAD 250000
ROW 15
ROW 16
";

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            text,
            Some("QUARRY LILLA M NORTHGATE & STORM & LUCINDA MILNE"),
            Some("4088 Sample Road, Sample, VT 05068"),
        );

        assert!(matched);
        assert!(excerpt.contains("QUARRY LILLA M NORTHGATE"));
        assert!(excerpt.contains("4088 SAMPLE ROAD"));
        assert!(!excerpt.contains("NORTHGATE E FAMILY TRUST"));
        assert!(!excerpt.contains("1200 SAMPLE HOLLOW ROAD"));
    }

    #[test]
    fn a_middle_name_matches_when_the_surname_is_absent() {
        // No surname and no house number in the file: the any-token fallback
        // still finds the document, so a misspelled surname is not a blank.
        let text = "\
Grand list 2026
ROW 01
ROW 02
LILLA M NORTHGATE 99 OTHER ROAD 111000
ROW 04
ROW 05
";

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            text,
            Some("QUARRY LILLA M NORTHGATE"),
            Some("4088 Sample Road"),
        );

        assert!(matched);
        assert!(excerpt.contains("LILLA M NORTHGATE"));
    }

    #[test]
    fn the_parcel_owner_and_address_lines_are_in_the_excerpt() {
        let text = "\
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

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            text,
            None,
            Some("1224 Marsh Family Rd Hartford, VT 05001"),
        );

        assert!(matched);
        assert!(excerpt.contains("GAUDET JESSICA A"));
        assert!(excerpt.contains("911 ADDR: 1224 MARSH FAMILY ROAD"));
        assert!(!excerpt.contains("--- page 366 ---"));
    }

    #[test]
    fn a_grand_list_excerpt_stops_at_the_parcel_boundary() {
        // Two adjacent parcels in the printed block layout. The subject block
        // follows the Litchfield block, so a window that reaches back six
        // lines picks up the neighbour.
        let text = "\
--- page 262 ---
SAMPLE TOWN 2026 GRAND LIST
----------------------------------------------------------------
WOOD, THANE & LYNN | MUNICIPAL HOMESTEAD NONHOMESTEAD
|LAND 185,600
153 TRACY DR |BUILDING 0
|TOTAL REAL 185,600 185,600
BURLINGTON VT 05408 |SPEC EXEMPTION 0
LOCA A: LITCHFIELD LN |
PROP DESC: 98 Acres |
PARCEL ID: E--698~ SPAN: 534-168-11305 |
HOUSESITE: 0 ACRES: 98.00 W S |GRAND LIST 1,856.00 1,856.00
----------------------------------------------------------------
WOODARD, LILLA M, STANLEY & STORM | MUNICIPAL HOMESTEAD NONHOMESTEAD
LUCINDA MILNE |LAND 86,000
4088 VT RT 14 |BUILDING 183,600
|TOTAL REAL 269,600 269,600
SOUTH ROYALTON VT 05068 |SPEC EXEMPTION 0
LOCA A: VT RT 14 |
PROP DESC: 0.53 AC & DWELLING |
PARCEL ID: S--420~ SPAN: 534-168-11266 |
HOUSESITE: 269,600 ACRES: 0.53 R1 T |GRAND LIST 2,696.00 2,696.00
----------------------------------------------------------------
WOODCHUCK VENTURES LLC | MUNICIPAL HOMESTEAD NONHOMESTEAD
|LAND 140,400
1358 DAVIS ROAD |BUILDING 517,900
|TOTAL REAL 658,300 658,300
SOUTH ROYALTON VT 05068 |SPEC EXEMPTION 0
LOCA A: DAVIS RD |
PROP DESC: 22.0 AC & HORSE BARNS WITH TWO APTS. |
PARCEL ID: X--135~ SPAN: 534-168-10967 |
HOUSESITE: 0 ACRES: 22.00 C C |GRAND LIST 6,583.00 6,583.00
----------------------------------------------------------------
";

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            text,
            Some("WOODARD, LILLA M, STANLEY & STORM"),
            Some("4088 VT RT 14, South Royalton, VT 05068"),
        );

        assert!(matched);
        assert!(excerpt.starts_with("WOODARD, LILLA M, STANLEY & STORM"));
        assert!(excerpt.contains("PARCEL ID: S--420~ SPAN: 534-168-11266"));
        assert!(excerpt.ends_with("GRAND LIST 2,696.00 2,696.00"));
        assert!(!excerpt.contains("LOCA A: LITCHFIELD LN"));
        assert!(!excerpt.contains("534-168-11305"));
        assert!(!excerpt.contains("WOOD, THANE"));
        assert!(!excerpt.contains("WOODCHUCK VENTURES LLC"));
    }

    #[test]
    fn the_house_number_matches_only_as_a_word() {
        let lines = ["TOTAL 1048,700", "40 TEST ROAD"];
        let tokens = match_tokens(None, Some("40 TEST ROAD"));

        assert_eq!(matching_address_lines(&lines, &tokens.address), vec![1]);
    }

    #[test]
    fn no_match_yields_no_excerpt() {
        let text = (1..=30)
            .map(|index| format!("ROW {index:02}"))
            .collect::<Vec<_>>()
            .join("\n");

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            &text,
            Some("ZZZ QQQQ"),
            Some("999 NOPE LN"),
        );

        assert!(!matched);
        assert!(excerpt.is_empty());
    }

    #[test]
    fn tax_rates_without_a_token_yield_no_excerpt() {
        let text = (1..=30)
            .map(|index| format!("RATE {index:02}"))
            .collect::<Vec<_>>()
            .join("\n");

        let (excerpt, matched) = excerpt(
            DocumentKind::TaxRates,
            &text,
            Some("ZZZ QQQQ"),
            Some("999 NOPE LN"),
        );

        assert!(!matched);
        assert!(excerpt.is_empty());
    }

    #[test]
    fn warrant_without_a_token_yields_no_excerpt() {
        let text = "\
Book 142 Page 18
NOTICE
Alpha
$1,234.56
Beta
Gamma
";

        let (excerpt, matched) = excerpt(
            DocumentKind::TaxWarrant,
            text,
            Some("ZZZ QQQQ"),
            Some("999 NOPE LN"),
        );

        assert!(!matched);
        assert!(excerpt.is_empty());
    }

    #[test]
    fn overlapping_windows_are_deduplicated_and_ordered() {
        let text = "\
ROW 01
ROW 02
ROW 03
ROW 04
SMITH ONE
SMITH TWO
ROW 07
ROW 08
ROW 09
ROW 10
ROW 11
ROW 12
";

        let (excerpt, matched) = excerpt(DocumentKind::GrandList, text, Some("SMITH"), None);

        assert!(matched);
        assert_eq!(
            excerpt,
            "ROW 01\nROW 02\nROW 03\nROW 04\nSMITH ONE\nSMITH TWO\nROW 07\nROW 08\nROW 09\nROW 10\nROW 11\nROW 12"
        );
    }

    #[test]
    fn file_stems_give_the_labels() {
        assert_eq!(label_for_stem("grandlist2026"), "Grand list");
        assert_eq!(label_for_stem("grand-list"), "Grand list");
        assert_eq!(label_for_stem("tax-rates"), "Tax rates");
        assert_eq!(label_for_stem("rate2024"), "Tax rates");
        assert_eq!(label_for_stem("book142-pg18"), "Tax warrant book142-pg18");
        assert_eq!(
            label_for_stem("delinquent-warrant"),
            "Tax warrant delinquent-warrant"
        );
        assert_eq!(label_for_stem("zoning"), "Town document zoning");
    }

    #[test]
    fn collect_reads_nested_text_files_and_counts_lines() {
        let dir = temp_dir("collect");
        let text_dir = dir.join(TOWN_TEXT_DIR);
        fs::create_dir_all(text_dir.join("warrant")).unwrap();
        fs::write(text_dir.join("grand-list.txt"), "one\ntwo\n").unwrap();
        fs::write(text_dir.join("warrant/book142-pg18.txt"), "a\nb\nc\n").unwrap();

        let documents = collect_town_text(&dir, None, None);

        assert_eq!(documents.len(), 2);
        assert!(documents.iter().any(|document| {
            document.label == "Grand list"
                && document.file == "records/town/text/grand-list.txt"
                && document.lines == 2
                && !document.matched
        }));
        assert!(documents.iter().any(|document| {
            document.label == "Tax warrant book142-pg18"
                && document.file == "records/town/text/warrant/book142-pg18.txt"
                && document.lines == 3
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_code_names_no_town() {
        let source = include_str!("town_text.rs");
        let town = ["killing", "ton"].concat();

        assert!(!source.to_ascii_lowercase().contains(&town));
    }
}
