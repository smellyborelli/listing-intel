//! Saved Vision Government Solutions parcel card (Killington).
//!
//! The user opens the town's VGSI card in a browser, saves the page, and the
//! report parses the saved file. This module contains no HTTP client and no
//! source URL: the page is data, never a fetch target.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

use super::{
    clean_text, element_text, first_int, normalize_date, normalize_span, parse_money, parse_number,
    table_rows,
};

/// One ownership row on the assessor card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssessorSale {
    pub owner: Option<String>,
    pub price: Option<i64>,
    pub certificate: Option<String>,
    pub book_page: Option<String>,
    pub instrument: Option<String>,
    pub sale_date: Option<String>,
}

/// The fields the report uses from one saved VGSI `Parcel.aspx` page.
///
/// A field the page does not carry is `None`. It is never filled with a zero;
/// the renderer prints `not reported`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssessorCard {
    pub source: String,
    pub span: String,
    pub pid: Option<String>,
    pub owner: Option<String>,
    pub co_owner: Option<String>,
    pub location: Option<String>,
    pub use_code: Option<String>,
    pub use_description: Option<String>,
    pub year_built: Option<i64>,
    pub living_area_sqft: Option<i64>,
    pub stories: Option<f64>,
    pub bedrooms: Option<i64>,
    pub baths_full: Option<i64>,
    pub baths_half: Option<i64>,
    pub style: Option<String>,
    pub heat_fuel: Option<String>,
    pub heat_type: Option<String>,
    pub basement: Option<String>,
    pub garage: Option<String>,
    pub condition_pct_good: Option<f64>,
    pub acres: Option<f64>,
    pub land_value: Option<i64>,
    pub building_value: Option<i64>,
    pub total_value: Option<i64>,
    pub valuation_year: Option<i64>,
    pub book: Option<String>,
    pub page: Option<String>,
    pub sales: Vec<AssessorSale>,
}

impl AssessorCard {
    /// `Fuel / Type` when both are present, otherwise whichever the card shows.
    pub fn heating(&self) -> Option<String> {
        match (&self.heat_fuel, &self.heat_type) {
            (Some(fuel), Some(kind)) => Some(format!("{fuel} / {kind}")),
            (Some(value), None) | (None, Some(value)) => Some(value.clone()),
            (None, None) => None,
        }
    }
}

/// Parse a saved VGSI parcel card and check its SPAN against the parcel record.
///
/// `expected_span` is the normalized SPAN from VCGI. A mismatch is a named
/// [`Error::PasteSpanMismatch`]; the card is never attached to the wrong parcel.
/// An empty expectation means the live lookup resolved no SPAN, so the saved
/// card is the only span the pack has and the check is skipped.
pub fn parse_assessor_card(html: &str, expected_span: &str) -> Result<AssessorCard> {
    let raw_span = element_text(html, "MainContent_lblMblu").ok_or_else(|| {
        Error::BadInput(
            "saved assessor page has no Mblu/SPAN field (MainContent_lblMblu)".to_string(),
        )
    })?;
    let span = normalize_span(&raw_span).ok_or_else(|| {
        Error::BadInput(format!(
            "saved assessor page has an unreadable SPAN: {raw_span}"
        ))
    })?;
    if !expected_span.trim().is_empty() {
        let expected = normalize_span(expected_span).unwrap_or_else(|| expected_span.to_string());
        if span != expected {
            return Err(Error::PasteSpanMismatch {
                page: "VGSI assessor card".to_string(),
                expected,
                found: span,
            });
        }
    }

    let attributes = attribute_rows(html);
    let (land_value, building_value, total_value, valuation_year) = current_values(html);
    let sales = sales_rows(html);

    let mut book = element_text(html, "MainContent_lblBook");
    let mut page = element_text(html, "MainContent_lblPage");
    if book.is_none() && page.is_none() {
        if let Some(first) = sales.iter().find_map(|sale| sale.book_page.as_deref()) {
            let (sale_book, sale_page) = split_book_page(first);
            book = sale_book;
            page = sale_page;
        }
    }

    Ok(AssessorCard {
        source: "VGSI".to_string(),
        span,
        pid: element_text(html, "MainContent_lblPid")
            .or_else(|| super::input_value(html, "ctl00$MainContent$hdnPid")),
        owner: element_text(html, "MainContent_lblOwner"),
        co_owner: element_text(html, "MainContent_lblCoOwner"),
        location: element_text(html, "MainContent_lblLocation"),
        use_code: element_text(html, "MainContent_lblUseCode"),
        use_description: element_text(html, "MainContent_lblUseCodeDescription"),
        year_built: element_text(html, "MainContent_ctl02_lblYearBuilt")
            .and_then(|v| first_int(&v)),
        living_area_sqft: element_text(html, "MainContent_ctl02_lblBldArea")
            .and_then(|v| first_int(&v)),
        stories: attribute(&attributes, "stories").and_then(|v| parse_number(&v)),
        bedrooms: attribute(&attributes, "total bedrooms").and_then(|v| first_int(&v)),
        baths_full: attribute(&attributes, "full baths").and_then(|v| first_int(&v)),
        baths_half: attribute(&attributes, "half baths").and_then(|v| first_int(&v)),
        style: attribute(&attributes, "style"),
        heat_fuel: attribute(&attributes, "heat fuel"),
        heat_type: attribute(&attributes, "heat type"),
        basement: attribute(&attributes, "basement"),
        garage: attribute(&attributes, "garage"),
        condition_pct_good: element_text(html, "MainContent_ctl02_lblPctGood")
            .and_then(|v| parse_number(&v)),
        acres: element_text(html, "MainContent_lblInfoLand")
            .or_else(|| element_text(html, "MainContent_lblLndAcres"))
            .and_then(|v| parse_number(&v)),
        land_value,
        building_value,
        total_value,
        valuation_year,
        book,
        page,
        sales,
    })
}

/// Building attributes from the first building section, keyed without the
/// trailing colon and lowercased.
fn attribute_rows(html: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    for row in table_rows(html, "MainContent_ctl02_grdCns") {
        if row.len() < 2 {
            continue;
        }
        let key = row[0].trim_end_matches(':').trim().to_ascii_lowercase();
        let value = row[1].trim().to_string();
        if !key.is_empty() && !value.is_empty() {
            attributes.push((key, value));
        }
    }
    attributes
}

fn attribute(attributes: &[(String, String)], key: &str) -> Option<String> {
    attributes
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
}

/// The first valuation row of `grdCurrentValueAppr`, in header order:
/// year, improvements, land, total.
fn current_values(html: &str) -> (Option<i64>, Option<i64>, Option<i64>, Option<i64>) {
    for row in table_rows(html, "MainContent_grdCurrentValueAppr") {
        if row.len() < 4 {
            continue;
        }
        let Ok(year) = row[0].trim().parse::<i64>() else {
            continue;
        };
        return (
            parse_money(&row[2]),
            parse_money(&row[1]),
            parse_money(&row[3]),
            Some(year),
        );
    }
    (None, None, None, None)
}

fn sales_rows(html: &str) -> Vec<AssessorSale> {
    let mut sales = Vec::new();
    for row in table_rows(html, "MainContent_grdSales") {
        if row.len() < 6 || row[0].eq_ignore_ascii_case("owner") {
            continue;
        }
        if row.iter().all(|cell| cell.is_empty()) {
            continue;
        }
        sales.push(AssessorSale {
            owner: non_empty(&row[0]),
            price: parse_money(&row[1]),
            certificate: non_empty(&row[2]),
            book_page: non_empty(&row[3]),
            instrument: non_empty(&row[4]),
            sale_date: normalize_date(&row[5]).or_else(|| non_empty(&row[5])),
        });
    }
    sales
}

fn split_book_page(value: &str) -> (Option<String>, Option<String>) {
    let mut parts = value.split('/');
    let book = parts.next().and_then(non_empty);
    let page = parts.next().and_then(non_empty);
    (book, page)
}

fn non_empty(value: &str) -> Option<String> {
    let value = clean_text(value);
    if value.is_empty() { None } else { Some(value) }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/town")
            .join(name);
        std::fs::read_to_string(path).expect("fixture")
    }

    #[test]
    fn parses_the_sample_card_fields() {
        let card = parse_assessor_card(&fixture("vgsi-card.html"), "999-999-10001").expect("card");

        assert_eq!(card.span, "999-999-10001");
        assert_eq!(card.pid.as_deref(), Some("9999"));
        assert_eq!(card.owner.as_deref(), Some("TEST OWNER"));
        assert_eq!(card.location.as_deref(), Some("1 TEST ROAD"));
        assert_eq!(card.year_built, Some(2000));
        assert_eq!(card.living_area_sqft, Some(1000));
        assert_eq!(card.style.as_deref(), Some("Chalet"));
        assert_eq!(card.bedrooms, Some(3));
        assert_eq!(card.baths_full, Some(2));
        assert_eq!(card.baths_half, Some(0));
        assert_eq!(
            card.heating().as_deref(),
            Some("Electric / Electric Baseboard")
        );
        assert_eq!(card.land_value, Some(50_000));
        assert_eq!(card.building_value, Some(200_000));
        assert_eq!(card.total_value, Some(250_000));
        assert_eq!(card.valuation_year, Some(2026));
        assert_eq!(card.acres, Some(1.0));
        assert_eq!(card.book.as_deref(), Some("100"));
        assert_eq!(card.page.as_deref(), Some("1"));
        assert_eq!(card.sales.len(), 3);
        assert_eq!(card.sales[0].owner.as_deref(), Some("TEST OWNER"));
        assert_eq!(card.sales[0].price, Some(200_000));
        assert_eq!(card.sales[0].certificate.as_deref(), Some("2020-0101"));
        assert_eq!(card.sales[0].book_page.as_deref(), Some("100/1"));
        assert_eq!(card.sales[0].sale_date.as_deref(), Some("2020-01-01"));
    }

    #[test]
    fn a_span_mismatch_is_a_named_error() {
        let error = parse_assessor_card(&fixture("vgsi-card.html"), "999-999-99999").unwrap_err();

        assert!(matches!(error, Error::PasteSpanMismatch { .. }));
        let message = error.to_string();
        assert!(message.contains("999-999-99999"));
        assert!(message.contains("999-999-10001"));
    }

    #[test]
    fn an_empty_expectation_accepts_the_saved_card() {
        let card = parse_assessor_card(&fixture("vgsi-card.html"), "").expect("card");

        assert_eq!(card.span, "999-999-10001");
    }

    #[test]
    fn absent_fields_are_none_not_zero() {
        let html = r#"<span id="MainContent_lblMblu">999/999 10001/ / /</span>"#;
        let card = parse_assessor_card(html, "999-999-10001").expect("card");

        assert_eq!(card.owner, None);
        assert_eq!(card.year_built, None);
        assert_eq!(card.living_area_sqft, None);
        assert_eq!(card.bedrooms, None);
        assert_eq!(card.land_value, None);
        assert_eq!(card.building_value, None);
        assert_eq!(card.total_value, None);
        assert!(card.sales.is_empty());
    }
}
