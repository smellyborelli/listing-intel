//! Killington tax rate table and the annual estimate.

use crate::error::{Error, Result};

/// The latest fiscal-year rate block on the town manager page.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TaxRates {
    pub fy: i32,
    pub resident: f64,
    pub nonresident: f64,
    pub resident_edu: Option<f64>,
    pub resident_muni: Option<f64>,
    pub nonresident_edu: Option<f64>,
    pub nonresident_muni: Option<f64>,
    pub source_url: String,
}

/// Parse the latest `FY{year} Tax Rates` block. The page currently carries
/// FY2027 and FY2026; the highest year wins.
pub fn parse_rates(html: &str, source_url: &str) -> Result<TaxRates> {
    let Some((fy, block)) = fy_blocks(html).into_iter().max_by_key(|(fy, _)| *fy) else {
        return Err(Error::BadResponse {
            url: source_url.to_string(),
            message: "no FY tax rate block found".to_string(),
        });
    };

    let text = plain_text(&block);
    let nonresident_start = text
        .to_ascii_lowercase()
        .find("non-res")
        .unwrap_or(text.len());
    let resident_part = &text[..nonresident_start];
    let nonresident_part = &text[nonresident_start..];

    let resident = number_after(resident_part, "resident:").ok_or_else(|| Error::BadResponse {
        url: source_url.to_string(),
        message: format!("FY{fy} resident rate missing"),
    })?;
    let nonresident = first_number(nonresident_part).ok_or_else(|| Error::BadResponse {
        url: source_url.to_string(),
        message: format!("FY{fy} non-resident rate missing"),
    })?;

    Ok(TaxRates {
        fy,
        resident,
        nonresident,
        resident_edu: parenthetical_number(resident_part, "edu"),
        resident_muni: parenthetical_number(resident_part, "municipal"),
        nonresident_edu: parenthetical_number(nonresident_part, "edu"),
        nonresident_muni: parenthetical_number(nonresident_part, "municipal"),
        source_url: source_url.to_string(),
    })
}

/// Annual tax for one assessment, rounded to cents.
pub fn annual_estimate(assessed: i64, rate: f64) -> f64 {
    let cents = assessed as f64 * rate / 100.0 * 100.0;
    cents.round() / 100.0
}

fn fy_blocks(html: &str) -> Vec<(i32, String)> {
    let lower = html.to_ascii_lowercase();
    let mut blocks = Vec::new();
    let mut index = 0;
    while let Some(offset) = lower[index..].find("fy") {
        let start = index + offset;
        let digits_start = start + 2;
        let digits_end = lower[digits_start..]
            .find(|character: char| !character.is_ascii_digit())
            .map(|offset| digits_start + offset)
            .unwrap_or(lower.len());
        if digits_end != digits_start + 4 {
            index = digits_start;
            continue;
        }
        let Ok(fy) = lower[digits_start..digits_end].parse::<i32>() else {
            index = digits_end;
            continue;
        };
        let after = digits_end;
        if !lower[after..].trim_start().starts_with("tax rates") {
            index = after;
            continue;
        }
        let end = lower[after..]
            .find("</aside>")
            .map(|offset| after + offset)
            .unwrap_or_else(|| (after + 4000).min(html.len()));
        blocks.push((fy, html[start..end].to_string()));
        index = end.max(after + 1);
    }
    blocks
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

fn number_after(text: &str, label: &str) -> Option<f64> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find(&label.to_ascii_lowercase())? + label.len();
    first_number(&text[start..])
}

fn first_number(text: &str) -> Option<f64> {
    let start = text
        .char_indices()
        .find(|(_, character)| character.is_ascii_digit())
        .map(|(index, _)| index)?;
    let tail = &text[start..];
    let end = tail
        .char_indices()
        .find(|(_, character)| !character.is_ascii_digit() && *character != '.')
        .map(|(index, _)| index)
        .unwrap_or(tail.len());
    tail[..end].parse().ok()
}

fn parenthetical_number(text: &str, keyword: &str) -> Option<f64> {
    let lower = text.to_ascii_lowercase();
    let keyword = keyword.to_ascii_lowercase();
    let mut index = 0;
    while let Some(offset) = text[index..].find('(') {
        let open = index + offset;
        let close = text[open..].find(')').map(|offset| open + offset)?;
        if lower[open..close].contains(&keyword) {
            return first_number(&text[open + 1..close]);
        }
        index = close + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture() -> String {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/town/tax-rates.html");
        std::fs::read_to_string(path).expect("tax fixture")
    }

    #[test]
    fn parses_the_latest_fy_block_and_its_splits() {
        let rates = parse_rates(&fixture(), "https://example.test/rates").unwrap();

        assert_eq!(rates.fy, 2027);
        assert_eq!(rates.resident, 1.0000);
        assert_eq!(rates.resident_edu, Some(0.8000));
        assert_eq!(rates.resident_muni, Some(0.2000));
        assert_eq!(rates.nonresident, 0.9000);
        assert_eq!(rates.nonresident_edu, Some(0.7000));
        assert_eq!(rates.nonresident_muni, Some(0.2000));
    }

    #[test]
    fn annual_estimate_matches_the_fixture_math() {
        assert_eq!(annual_estimate(250_000, 1.0000), 2_500.00);
        assert_eq!(annual_estimate(250_000, 0.9000), 2_250.00);
        assert_eq!(annual_estimate(400_000, 1.0000), 4_000.00);
        assert_eq!(annual_estimate(400_000, 0.9000), 3_600.00);
    }

    #[test]
    fn a_page_without_a_rate_block_is_a_named_error() {
        let error = parse_rates("<p>nothing here</p>", "https://example.test/rates").unwrap_err();
        assert!(error.to_string().contains("tax rate block"));
    }
}
