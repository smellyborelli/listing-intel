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
                push_token(&mut tokens.owner, word);
            }
        }
    }
    if let Some(address) = address {
        let street = address.split(',').next().unwrap_or(address);
        let mut house_number_seen = false;
        for word in words(street) {
            if !house_number_seen && word.chars().all(|character| character.is_ascii_digit()) {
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
    let owner = matching_lines(lines, &tokens.owner);
    let address = matching_lines(lines, &tokens.address);
    let matches = if owner.is_empty() { address } else { owner };

    match kind {
        DocumentKind::GrandList => {
            if matches.is_empty() {
                (first_lines(lines, 20), false)
            } else {
                let windows = merge_windows(&matches, 2, 3, 3, lines.len());
                (lines_from_windows(lines, &windows, 24), true)
            }
        }
        DocumentKind::TaxRates => (first_lines(lines, 24), true),
        DocumentKind::TaxWarrant => warrant_excerpt(lines, &matches),
        DocumentKind::Other => (first_lines(lines, 12), false),
    }
}

/// A warrant page is matched only when an owner or address word is on it. A
/// dollar amount is context: it fills the fallback when no token matched, and
/// it rides along in the window when a token did match.
fn warrant_excerpt(lines: &[&str], matches: &[usize]) -> (String, bool) {
    if matches.is_empty() {
        let dollars: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| has_dollar_amount(line))
            .map(|(index, _)| index)
            .collect();
        return (selected_lines(lines, &dollars, 12), false);
    }

    let windows = merge_windows(matches, 2, 2, usize::MAX, lines.len());
    (lines_from_windows(lines, &windows, 24), true)
}

fn matching_lines(lines: &[&str], tokens: &[String]) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| contains_token(line, tokens))
        .map(|(index, _)| index)
        .collect()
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

/// True when a line has `$` followed by at least one digit, with commas allowed.
fn has_dollar_amount(line: &str) -> bool {
    let bytes = line.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'$' {
            continue;
        }
        let mut digits = 0;
        let mut position = index + 1;
        while position < bytes.len()
            && (bytes[position].is_ascii_digit() || bytes[position] == b',')
        {
            if bytes[position].is_ascii_digit() {
                digits += 1;
            }
            position += 1;
        }
        if digits > 0 {
            return true;
        }
    }
    false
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

fn selected_lines(lines: &[&str], indexes: &[usize], cap: usize) -> String {
    indexes
        .iter()
        .filter_map(|index| lines.get(*index))
        .map(|line| line.trim_end())
        .filter(|line| !line.trim().is_empty())
        .take(cap)
        .collect::<Vec<_>>()
        .join("\n")
}

fn first_lines(lines: &[&str], count: usize) -> String {
    lines
        .iter()
        .map(|line| line.trim_end())
        .filter(|line| !line.trim().is_empty())
        .take(count)
        .collect::<Vec<_>>()
        .join("\n")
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
        rows.push("CINELLI FRANCESCA 40 BIGELOW LN 250000".to_string());
        rows.extend((1..=5).map(|index| format!("TAIL {index:02} 1048,700")));
        let text = rows.join("\n");

        let (excerpt, matched) = excerpt(
            DocumentKind::GrandList,
            &text,
            Some("CINELLI FRANCESCA"),
            Some("40 BIGELOW LN"),
        );

        assert!(matched);
        assert!(excerpt.contains("CINELLI FRANCESCA"));
    }

    #[test]
    fn the_house_number_matches_only_as_a_word() {
        let lines = ["TOTAL 1048,700", "40 BIGELOW LN"];
        let tokens = match_tokens(None, Some("40 BIGELOW LN"));

        assert_eq!(matching_lines(&lines, &tokens.address), vec![1]);
    }

    #[test]
    fn no_match_takes_the_first_twenty_lines() {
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
        assert_eq!(excerpt.lines().count(), 20);
        assert!(excerpt.starts_with("ROW 01"));
        assert!(excerpt.ends_with("ROW 20"));
    }

    #[test]
    fn tax_rates_use_the_first_twenty_four_lines() {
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

        assert!(matched);
        assert_eq!(excerpt.lines().count(), 24);
        assert!(excerpt.starts_with("RATE 01"));
        assert!(excerpt.ends_with("RATE 24"));
    }

    #[test]
    fn warrant_dollar_lines_are_selected() {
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

        assert!(excerpt.contains("$1,234.56"));
        assert!(!matched);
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
            "ROW 03\nROW 04\nSMITH ONE\nSMITH TWO\nROW 07\nROW 08\nROW 09"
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
