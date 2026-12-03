//! `cards` — the three paste-assisted source queries for one parcel.
//!
//! This is the only module that names the three restricted hosts. It prints
//! search cards for a human to open; it never fetches them. The saved pages
//! come back through `report --assessor-paste` and `report --permits-paste`.

use std::fmt::Write as _;

use listing_intel_core::{
    Error, HttpTransport, Parcel, Result, Transfer, VcgiClient, format_span, town_config,
    town_hint, town_sources,
};
use serde::Serialize;

pub use listing_intel_core::{DEED_SEARCH_URL, VGSI_SEARCH_URL, WWDOCS_SEARCH_URL};

/// The state site origin used to build document links from a saved page.
pub const WWDOCS_ORIGIN: &str = "https://anrweb.vt.gov";
/// The zoning contact printed on the card.
pub const ZONING_EMAIL: &str = "planning@killingtontown.com";
/// The zoning phone, extension included.
pub const ZONING_PHONE: &str = "(802) 422-3241 ext. 3";

#[derive(Debug, Clone)]
pub struct CardsArgs {
    pub address: String,
    pub town: Option<String>,
    pub json: bool,
}

/// The search facts for one parcel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParcelCards {
    pub address: String,
    pub span: String,
    pub town: String,
    pub owner: Option<String>,
    pub vgsi_url: Option<String>,
    pub vgsi_search: Option<String>,
    pub wwdocs_url: String,
    pub wwdocs_search: String,
    pub deed_url: Option<String>,
    pub deed_book_page: Option<String>,
    pub permit_portal_url: Option<String>,
    pub zoning_email: Option<String>,
    pub zoning_phone: Option<String>,
    pub notes: Vec<String>,
}

pub fn run(args: CardsArgs) -> Result<()> {
    let address = args.address.trim().to_string();
    if address.is_empty() {
        return Err(Error::BadInput("--address is empty".to_string()));
    }
    // `--town` overrides the town in the address; from here on both are the
    // same hint, so the town-only fallback names the right town.
    let town = args
        .town
        .clone()
        .filter(|town| !town.trim().is_empty())
        .or_else(|| town_hint(&address));

    let client = VcgiClient::online(HttpTransport::new()?);
    let cards = match client.parcel(&address, town.as_deref()) {
        Ok(report) => build_cards(&report.parcel, &report.transfers),
        Err(
            error @ (Error::NoParcel { .. }
            | Error::NoParcelNoCoordinates { .. }
            | Error::NoParcelAmbiguous { .. }
            | Error::NoParcelInTown { .. }
            | Error::NoFixture(_)),
        ) => {
            eprintln!("warning: {error}");
            town_only_cards(&address, town.as_deref())
        }
        Err(error) => return Err(error),
    };

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&cards)
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
    } else {
        print_human(&cards);
    }
    Ok(())
}

fn permit_portal(town: &str) -> Option<String> {
    town_config(town)
        .and_then(|config| config.permit_portal_url)
        .or_else(|| {
            town_sources(town)
                .map(|sources| sources.permit_portal_url.trim().to_string())
                .filter(|url| !url.is_empty())
        })
}

fn build_cards(parcel: &Parcel, transfers: &[Transfer]) -> ParcelCards {
    let span = format_span(&parcel.span);
    let killington = parcel.town.eq_ignore_ascii_case("KILLINGTON");
    let deed_book_page = latest_deed(transfers);
    let permit_portal_url = permit_portal(&parcel.town);
    let mut notes = Vec::new();

    let (vgsi_url, vgsi_search, deed_url, zoning_email, zoning_phone) = if killington {
        (
            Some(VGSI_SEARCH_URL.to_string()),
            vgsi_form(&span),
            Some(DEED_SEARCH_URL.to_string()),
            Some(ZONING_EMAIL.to_string()),
            Some(ZONING_PHONE.to_string()),
        )
    } else {
        push_town_actions(&mut notes, &parcel.town);
        (None, None, None, None, None)
    };

    if permit_portal_url.is_none() {
        push_permit_action(&mut notes, &parcel.town);
    }

    ParcelCards {
        address: parcel.address.clone(),
        span: span.clone(),
        town: parcel.town.clone(),
        owner: parcel.owner.clone(),
        vgsi_url,
        vgsi_search,
        wwdocs_url: WWDOCS_SEARCH_URL.to_string(),
        wwdocs_search: span,
        deed_url,
        deed_book_page,
        permit_portal_url,
        zoning_email,
        zoning_phone,
        notes,
    }
}

/// A town-only card for an address that resolved to no parcel. The town
/// actions do not depend on the SPAN, so the person still gets a starting
/// point on the official site.
fn town_only_cards(address: &str, town: Option<&str>) -> ParcelCards {
    let town = unresolved_town(address, town);
    let permit_portal_url = permit_portal(&town);
    let mut notes = Vec::new();
    push_town_actions(&mut notes, &town);
    if permit_portal_url.is_none() {
        push_permit_action(&mut notes, &town);
    }

    ParcelCards {
        address: address.to_string(),
        span: "not reported".to_string(),
        town,
        owner: None,
        vgsi_url: None,
        vgsi_search: None,
        wwdocs_url: WWDOCS_SEARCH_URL.to_string(),
        wwdocs_search: "not reported".to_string(),
        deed_url: None,
        deed_book_page: None,
        permit_portal_url,
        zoning_email: None,
        zoning_phone: None,
        notes,
    }
}

fn push_town_actions(notes: &mut Vec<String>, town: &str) {
    notes.push(format!(
        "No VGSI card is configured for {town}. The town lister handles the assessment card."
    ));
    notes.push(format!(
        "Town lister: search the official {town} website for the property card."
    ));
    notes.push(
        "Save it as assessor-card.pdf, or save the page and pass --assessor-paste FILE."
            .to_string(),
    );
    notes.push(format!(
        "No RECORDhub tenant is configured for {town}. The town clerk handles the land records."
    ));
    notes.push(format!(
        "Town clerk: search the official {town} website for the land records."
    ));
    notes.push(
        "Save the index as deed-index.pdf, or copy the rows to a TSV and pass --deed-paste FILE."
            .to_string(),
    );
    notes.push("The town office handles zoning questions.".to_string());
}

fn push_permit_action(notes: &mut Vec<String>, town: &str) {
    notes.push(format!(
        "Town planning/ZBA: search the official {town} website for filed plans and permits."
    ));
    notes.push("Save plan PDFs into plans/; save a permit page as wwdocs-project.pdf.".to_string());
}

/// The town name for an unresolved address: `--town` wins, then the first
/// comma segment without the state or ZIP.
fn unresolved_town(address: &str, town: Option<&str>) -> String {
    if let Some(town) = town.map(str::trim).filter(|town| !town.is_empty()) {
        return town.to_string();
    }
    address
        .split(',')
        .nth(1)
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .map(|segment| {
            segment
                .split_whitespace()
                .filter(|word| !word.eq_ignore_ascii_case("VT"))
                .filter(|word| !word.eq_ignore_ascii_case("VERMONT"))
                .filter(|word| !word.chars().all(|character| character.is_ascii_digit()))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|town| !town.is_empty())
        .unwrap_or_else(|| "the town".to_string())
}

/// `999-999-10001` becomes the VGSI Mblu form `999/999 10001`.
fn vgsi_form(span: &str) -> Option<String> {
    let parts: Vec<&str> = span.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let lot = parts[2].trim_start_matches('0');
    let lot = if lot.is_empty() { "0" } else { lot };
    Some(format!("{}/{} {}", parts[0], parts[1], lot))
}

/// The latest recorded transfer that carries both a book and a page.
fn latest_deed(transfers: &[Transfer]) -> Option<String> {
    let mut with_deed: Vec<&Transfer> = transfers
        .iter()
        .filter(|transfer| transfer.deed_book.is_some() && transfer.deed_page.is_some())
        .collect();
    with_deed.sort_by(|left, right| right.close_date.cmp(&left.close_date));
    with_deed.first().map(|transfer| {
        format!(
            "{}/{}",
            transfer.deed_book.as_deref().unwrap_or_default(),
            transfer.deed_page.as_deref().unwrap_or_default()
        )
    })
}

fn print_human(cards: &ParcelCards) {
    print!("{}", human_report(cards));
}

/// The human-readable card text, kept separate so tests can assert it.
fn human_report(cards: &ParcelCards) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Address: {}", cards.address);
    let _ = writeln!(out, "SPAN: {}", cards.span);
    let _ = writeln!(out, "Town: {}", cards.town);
    let _ = writeln!(
        out,
        "Owner of record: {}",
        cards.owner.as_deref().unwrap_or("not reported")
    );
    let _ = writeln!(
        out,
        "Town permit portal: {}",
        cards
            .permit_portal_url
            .as_deref()
            .unwrap_or("not configured")
    );
    if cards.permit_portal_url.is_none() {
        let _ = writeln!(
            out,
            "Town planning/ZBA: search the official {} website for filed plans and permits.",
            cards.town
        );
        out.push_str("Save plan PDFs into plans/; save a permit page as wwdocs-project.pdf.\n");
    }
    out.push('\n');

    out.push_str("Assessor card (VGSI):\n");
    match (&cards.vgsi_url, &cards.vgsi_search) {
        (Some(url), Some(search)) => {
            let _ = writeln!(out, "  URL: {url}");
            let _ = writeln!(out, "  Search: Mblu = {search}");
            out.push_str("  Save the parcel page and rerun report with --assessor-paste FILE.\n");
        }
        _ => {
            let _ = writeln!(
                out,
                "  No VGSI card is configured for {}. The town lister handles the assessment card.",
                cards.town
            );
            let _ = writeln!(
                out,
                "  Town lister: search the official {} website for the property card.",
                cards.town
            );
            out.push_str(
                "  Save it as assessor-card.pdf, or save the page and pass --assessor-paste FILE.\n",
            );
        }
    }
    out.push('\n');

    out.push_str("Wastewater permits (VTDEC WWDocs):\n");
    let _ = writeln!(out, "  URL: {}", cards.wwdocs_url);
    let _ = writeln!(out, "  Search: SPAN Number = {}", cards.wwdocs_search);
    out.push_str(
        "Open the URL in the browser, search the SPAN, and save the results or project page.\n",
    );
    out.push_str("  Save the results page and rerun report with --permits-paste FILE.\n");
    out.push('\n');

    out.push_str("Deed index (RECORDhub):\n");
    match &cards.deed_url {
        Some(url) => {
            let _ = writeln!(out, "  URL: {url}");
            match &cards.deed_book_page {
                Some(value) => {
                    let _ = writeln!(out, "  Search: Book {value}");
                }
                None => {
                    out.push_str("  Search: book/page not reported; search by owner or address.\n")
                }
            }
            out.push_str("  Save the index page and paste the rows.\n");
        }
        None => {
            let _ = writeln!(
                out,
                "  No RECORDhub tenant is configured for {}. The town clerk handles the land records.",
                cards.town
            );
            let _ = writeln!(
                out,
                "  Town clerk: search the official {} website for the land records.",
                cards.town
            );
            out.push_str(
                "  Save the index as deed-index.pdf, or copy the rows to a TSV and pass --deed-paste FILE.\n",
            );
        }
    }
    out.push('\n');

    out.push_str("Save files for report:\n");
    out.push_str("Save the VGSI card as assessor-card.pdf\n");
    out.push_str("Save the WWDocs project page as wwdocs-project.pdf; plan PDFs into plans/\n");
    out.push_str("Print the RECORDhub index as deed-index.pdf\n");
    out.push_str("Then rerun report with --assessor-pdf --permits-pdf --plans-dir --deed-pdf\n");
    out.push_str("Bulk rerun: save the files under records/ and pass --records-dir records/\n");
    out.push('\n');

    out.push_str("Zoning:\n");
    match (&cards.zoning_email, &cards.zoning_phone) {
        (Some(email), Some(phone)) => {
            let _ = writeln!(out, "  Email: {email}");
            let _ = writeln!(out, "  Phone: {phone}");
        }
        _ => out.push_str("  The town office handles zoning questions.\n"),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parcel(town: &str) -> Parcel {
        Parcel {
            span: "999-999-10001".to_string(),
            parcid: Some("024-3-142-000".to_string()),
            town: town.to_string(),
            address: "1 TEST ROAD".to_string(),
            owner: Some("SAMPLE OWNER ONE".to_string()),
            homestead_declared: None,
            acres: Some(1.0),
            land_value: Some(50_000),
            improvement_value: Some(200_000),
            total_value: Some(250_000),
            gl_year: Some(2025),
            vcgi_gl_year: None,
        }
    }

    fn transfer(book: &str, page: &str, date: &str) -> Transfer {
        Transfer {
            span: "99999910001".to_string(),
            close_date: Some(date.to_string()),
            price: Some(200_000.0),
            deed_book: Some(book.to_string()),
            deed_page: Some(page.to_string()),
            exemption: None,
            property_category: None,
            acres: Some(1.0),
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
        }
    }

    #[test]
    fn killington_cards_carry_the_three_urls_and_forms() {
        let cards = build_cards(
            &parcel("KILLINGTON"),
            &[
                transfer("90", "45", "2011-06-01"),
                transfer("100", "1", "2020-01-01"),
            ],
        );

        assert_eq!(cards.span, "999-999-10001");
        assert_eq!(cards.vgsi_search.as_deref(), Some("999/999 10001"));
        assert_eq!(cards.vgsi_url.as_deref(), Some(VGSI_SEARCH_URL));
        assert_eq!(cards.wwdocs_url, WWDOCS_SEARCH_URL);
        assert_eq!(cards.wwdocs_search, "999-999-10001");
        assert_eq!(cards.deed_url.as_deref(), Some(DEED_SEARCH_URL));
        assert_eq!(cards.deed_book_page.as_deref(), Some("100/1"));
        assert_eq!(
            cards.zoning_email.as_deref(),
            Some("planning@killingtontown.com")
        );
        assert_eq!(cards.zoning_phone.as_deref(), Some("(802) 422-3241 ext. 3"));
    }

    #[test]
    fn a_non_killington_town_points_at_the_town_office() {
        let cards = build_cards(&parcel("BURLINGTON"), &[]);

        assert!(cards.vgsi_url.is_none());
        assert!(cards.deed_url.is_none());
        assert!(cards.zoning_email.is_none());
        assert_eq!(cards.wwdocs_search, "999-999-10001");
        assert!(cards.notes.iter().any(|note| note.contains("town lister")));
        assert!(cards.notes.iter().any(|note| note.contains("town clerk")));
    }

    #[test]
    fn a_town_without_vgsi_or_recordhub_prints_the_lister_and_clerk_actions() {
        let cards = build_cards(&parcel("HARTFORD"), &[]);
        let text = human_report(&cards);

        assert!(
            text.contains(
                "Town lister: search the official HARTFORD website for the property card."
            )
        );
        assert!(text.contains(
            "Save it as assessor-card.pdf, or save the page and pass --assessor-paste FILE."
        ));
        assert!(
            text.contains("Town clerk: search the official HARTFORD website for the land records.")
        );
        assert!(text.contains(
            "Save the index as deed-index.pdf, or copy the rows to a TSV and pass --deed-paste FILE."
        ));
        assert!(text.contains(
            "Town planning/ZBA: search the official HARTFORD website for filed plans and permits."
        ));
        assert!(text.contains(
            "Open the URL in the browser, search the SPAN, and save the results or project page."
        ));
    }

    #[test]
    fn an_unresolved_address_still_prints_the_town_actions() {
        let cards = town_only_cards("1 Test Road, Hartford, VT 05001", None);
        let text = human_report(&cards);

        assert_eq!(cards.town, "Hartford");
        assert_eq!(cards.span, "not reported");
        assert!(
            text.contains(
                "Town lister: search the official Hartford website for the property card."
            )
        );
        assert!(
            text.contains("Town clerk: search the official Hartford website for the land records.")
        );
        assert!(text.contains("Save plan PDFs into plans/"));
    }

    #[test]
    fn the_vgsi_form_strips_leading_zeros_from_the_lot() {
        assert_eq!(vgsi_form("999-999-00011").as_deref(), Some("999/999 11"));
        assert_eq!(vgsi_form("999-999-10001").as_deref(), Some("999/999 10001"));
    }

    #[test]
    fn killington_cards_print_the_portal_and_the_save_steps() {
        let cards = build_cards(&parcel("KILLINGTON"), &[]);
        let text = human_report(&cards);

        assert_eq!(
            cards.permit_portal_url.as_deref(),
            Some("https://us.cloudpermit.com/killington-vt/")
        );
        assert!(text.contains("Town permit portal: https://us.cloudpermit.com/killington-vt/"));
        assert!(text.contains("Save the VGSI card as assessor-card.pdf"));
        assert!(
            text.contains(
                "Save the WWDocs project page as wwdocs-project.pdf; plan PDFs into plans/"
            )
        );
        assert!(text.contains("Print the RECORDhub index as deed-index.pdf"));
        assert!(text.contains(
            "Then rerun report with --assessor-pdf --permits-pdf --plans-dir --deed-pdf"
        ));
        assert!(text.contains("--records-dir records/"));
    }

    #[test]
    fn a_town_without_a_portal_says_it_is_not_configured() {
        let cards = build_cards(&parcel("EXAMPLE"), &[]);
        let text = human_report(&cards);

        assert!(cards.permit_portal_url.is_none());
        assert!(text.contains("Town permit portal: not configured"));
        assert!(!text.contains("us.cloudpermit.com"));
    }
}
