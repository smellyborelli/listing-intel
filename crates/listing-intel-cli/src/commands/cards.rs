//! `cards` — the three paste-assisted source queries for one parcel.
//!
//! This is the only module that names the three restricted hosts. It prints
//! search cards for a human to open; it never fetches them. The saved pages
//! come back through `report --assessor-paste` and `report --permits-paste`.

use listing_intel_core::{Error, HttpTransport, Parcel, Result, Transfer, VcgiClient, format_span};
use serde::Serialize;

/// The Killington VGSI instance.
pub const VGSI_SEARCH_URL: &str = "https://gis.vgsi.com/KillingtonVT/Search.aspx";
/// The state wastewater permit search.
pub const WWDOCS_SEARCH_URL: &str = "https://anrweb.vt.gov/DEC/WWDocs/Default.aspx";
/// The state site origin used to build document links from a saved page.
pub const WWDOCS_ORIGIN: &str = "https://anrweb.vt.gov";
/// The Killington deed tenant. `KillngtonVT` is Cott's spelling, not a typo.
pub const DEED_SEARCH_URL: &str =
    "https://recordhub.cottsystems.com/KillngtonVT/Portal/SearchSites/Home?OrganizationId=178";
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
    pub zoning_email: Option<String>,
    pub zoning_phone: Option<String>,
    pub notes: Vec<String>,
}

pub fn run(args: CardsArgs) -> Result<()> {
    let address = args.address.trim().to_string();
    if address.is_empty() {
        return Err(Error::BadInput("--address is empty".to_string()));
    }

    let client = VcgiClient::online(HttpTransport::new()?);
    let report = client.parcel(&address, args.town.as_deref())?;
    let cards = build_cards(&report.parcel, &report.transfers);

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

fn build_cards(parcel: &Parcel, transfers: &[Transfer]) -> ParcelCards {
    let span = format_span(&parcel.span);
    let killington = parcel.town.eq_ignore_ascii_case("KILLINGTON");
    let deed_book_page = latest_deed(transfers);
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
        notes.push(format!(
            "No VGSI card is configured for {}. The town lister handles the assessment card.",
            parcel.town
        ));
        notes.push(format!(
            "No RECORDhub tenant is configured for {}. The town clerk handles the land records.",
            parcel.town
        ));
        notes.push("The town office handles zoning questions.".to_string());
        (None, None, None, None, None)
    };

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
        zoning_email,
        zoning_phone,
        notes,
    }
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
    println!("Address: {}", cards.address);
    println!("SPAN: {}", cards.span);
    println!("Town: {}", cards.town);
    println!(
        "Owner of record: {}",
        cards.owner.as_deref().unwrap_or("not reported")
    );
    println!();

    println!("Assessor card (VGSI):");
    match (&cards.vgsi_url, &cards.vgsi_search) {
        (Some(url), Some(search)) => {
            println!("  URL: {url}");
            println!("  Search: Mblu = {search}");
            println!("  Save the parcel page and rerun report with --assessor-paste FILE.");
        }
        _ => {
            println!(
                "  No VGSI card is configured for {}. The town lister handles the assessment card.",
                cards.town
            );
        }
    }
    println!();

    println!("Wastewater permits (VTDEC WWDocs):");
    println!("  URL: {}", cards.wwdocs_url);
    println!("  Search: SPAN Number = {}", cards.wwdocs_search);
    println!("  Save the results page and rerun report with --permits-paste FILE.");
    println!();

    println!("Deed index (RECORDhub):");
    match &cards.deed_url {
        Some(url) => {
            println!("  URL: {url}");
            match &cards.deed_book_page {
                Some(value) => println!("  Search: Book {value}"),
                None => println!("  Search: book/page not reported; search by owner or address."),
            }
            println!("  Save the index page and paste the rows.");
        }
        None => println!(
            "  No RECORDhub tenant is configured for {}. The town clerk handles the land records.",
            cards.town
        ),
    }
    println!();

    println!("Zoning:");
    match (&cards.zoning_email, &cards.zoning_phone) {
        (Some(email), Some(phone)) => {
            println!("  Email: {email}");
            println!("  Phone: {phone}");
        }
        _ => println!("  The town office handles zoning questions."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parcel(town: &str) -> Parcel {
        Parcel {
            span: "999-999-10001".to_string(),
            town: town.to_string(),
            address: "1 TEST ROAD".to_string(),
            owner: Some("SAMPLE OWNER ONE".to_string()),
            acres: Some(1.0),
            land_value: Some(50_000),
            improvement_value: Some(200_000),
            total_value: Some(250_000),
            gl_year: Some(2025),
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
    fn the_vgsi_form_strips_leading_zeros_from_the_lot() {
        assert_eq!(vgsi_form("999-999-00011").as_deref(), Some("999/999 11"));
        assert_eq!(vgsi_form("999-999-10001").as_deref(), Some("999/999 10001"));
    }
}
