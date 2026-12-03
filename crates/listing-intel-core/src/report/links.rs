//! The external links for one parcel.
//!
//! A town with a VGSI and RECORDhub tenant keeps those links. A town in the
//! semistatic registry uses its own assessor, property cards, grand list,
//! rate card, land records, and tax page. An unregistered town gets the VMCTA
//! land records directory, never a guessed tenant. The permit portal comes
//! from the town config or the registry.

use crate::sources::ptt::format_span;
use crate::town::{
    DEED_SEARCH_URL, VGSI_SEARCH_URL, VMCTA_LAND_RECORDS_URL, WWDOCS_SEARCH_URL, town_config,
    town_sources,
};

/// The links that apply to one parcel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParcelLinks {
    pub span: String,
    pub book_page: Option<String>,
    pub vgsi_url: Option<String>,
    pub vgsi_form: Option<String>,
    pub wwdocs_url: String,
    pub wwdocs_search: String,
    pub deed_url: Option<String>,
    pub permit_portal_url: Option<String>,
    pub listers_url: Option<String>,
    pub town_office_url: Option<String>,
    /// The assessor page for this town. `None` when the town has no known one.
    pub assessor_url: Option<String>,
    /// The label that belongs to `assessor_url`.
    pub assessor_label: Option<String>,
    /// The assessor's property cards, when the registry names them.
    pub property_cards_url: Option<String>,
    pub property_cards_label: Option<String>,
    /// The town's published grand list.
    pub grand_list_url: Option<String>,
    pub grand_list_label: Option<String>,
    /// The town's tax rate card.
    pub rate_card_url: Option<String>,
    pub rate_card_label: Option<String>,
    /// The land records search for this town.
    pub land_records_url: Option<String>,
    /// The label that belongs to `land_records_url`.
    pub land_records_label: Option<String>,
    /// The town's tax or treasurer page.
    pub tax_url: Option<String>,
    /// The label that belongs to `tax_url`.
    pub tax_label: Option<String>,
    /// The label that belongs to `permit_portal_url`.
    pub permit_portal_label: Option<String>,
}

impl ParcelLinks {
    pub fn for_town(town: &str, span: &str, book_page: Option<&str>) -> Self {
        let killington = town.trim().eq_ignore_ascii_case("KILLINGTON");
        let formatted = format_span(span);
        let vgsi_url = killington.then(|| VGSI_SEARCH_URL.to_string());
        let vgsi_form = if killington {
            vgsi_form(&formatted)
        } else {
            None
        };
        let config = town_config(town);
        let sources = town_sources(town);

        let (assessor_url, assessor_label) = if killington {
            named_link(Some(VGSI_SEARCH_URL), "VGSI card")
        } else if let Some(sources) = &sources {
            source_link(&sources.assessor_url, &sources.assessor_label)
        } else {
            (None, None)
        };
        let (land_records_url, land_records_label) = if killington {
            named_link(Some(DEED_SEARCH_URL), "RECORDhub")
        } else if let Some(sources) = &sources {
            source_link(&sources.land_records_url, &sources.land_records_label)
        } else {
            named_link(Some(VMCTA_LAND_RECORDS_URL), "VMCTA land records directory")
        };
        let (tax_url, tax_label) = if killington {
            named_link(
                config.as_ref().map(|config| config.tax_url.as_str()),
                "town office",
            )
        } else if let Some(sources) = &sources {
            source_link(&sources.tax_url, &sources.tax_label)
        } else {
            (None, None)
        };
        let (property_cards_url, property_cards_label) = sources
            .as_ref()
            .map(|sources| source_link(&sources.property_cards_url, &sources.property_cards_label))
            .unwrap_or((None, None));
        let (grand_list_url, grand_list_label) = sources
            .as_ref()
            .map(|sources| source_link(&sources.grand_list_url, &sources.grand_list_label))
            .unwrap_or((None, None));
        let (rate_card_url, rate_card_label) = sources
            .as_ref()
            .map(|sources| source_link(&sources.rate_card_url, &sources.rate_card_label))
            .unwrap_or((None, None));
        // The adapter registry carries the portal for a town the live adapter
        // serves; the semistatic registry carries it for every other town.
        let permit_portal_url = config
            .as_ref()
            .and_then(|config| config.permit_portal_url.clone())
            .or_else(|| {
                sources
                    .as_ref()
                    .map(|sources| sources.permit_portal_url.trim().to_string())
                    .filter(|url| !url.is_empty())
            });
        let permit_portal_label = permit_portal_url
            .as_ref()
            .map(|_| match &sources {
                Some(sources) if !sources.permit_portal_url.trim().is_empty() => {
                    sources.permit_portal_label.trim().to_string()
                }
                _ => "permit portal".to_string(),
            })
            .filter(|label| !label.is_empty());

        Self {
            span: formatted.clone(),
            book_page: book_page.map(str::to_string),
            vgsi_url,
            vgsi_form,
            wwdocs_url: WWDOCS_SEARCH_URL.to_string(),
            wwdocs_search: formatted,
            deed_url: killington.then(|| DEED_SEARCH_URL.to_string()),
            permit_portal_url,
            listers_url: config.as_ref().map(|config| config.listers_url.clone()),
            town_office_url: config.map(|config| config.tax_url),
            assessor_url,
            assessor_label,
            property_cards_url,
            property_cards_label,
            grand_list_url,
            grand_list_label,
            rate_card_url,
            rate_card_label,
            land_records_url,
            land_records_label,
            tax_url,
            tax_label,
            permit_portal_label,
        }
    }
}

/// A URL and its label, or nothing when the URL is empty.
fn source_link(url: &str, label: &str) -> (Option<String>, Option<String>) {
    named_link(Some(url), label)
}

/// A URL and its label, or nothing when the URL is empty or absent.
fn named_link(url: Option<&str>, label: &str) -> (Option<String>, Option<String>) {
    match url.map(str::trim).filter(|url| !url.is_empty()) {
        Some(url) => (Some(url.to_string()), Some(label.trim().to_string())),
        None => (None, None),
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
    Some(format!("{}/{} {lot}", parts[0], parts[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn killington_links_carry_vgsi_deed_and_the_portal() {
        let links = ParcelLinks::for_town("KILLINGTON", "999-999-10001", Some("100/1"));

        assert_eq!(links.span, "999-999-10001");
        assert_eq!(links.vgsi_form.as_deref(), Some("999/999 10001"));
        assert_eq!(links.vgsi_url.as_deref(), Some(VGSI_SEARCH_URL));
        assert_eq!(links.wwdocs_url, WWDOCS_SEARCH_URL);
        assert_eq!(links.wwdocs_search, "999-999-10001");
        assert_eq!(links.deed_url.as_deref(), Some(DEED_SEARCH_URL));
        assert_eq!(links.book_page.as_deref(), Some("100/1"));
        assert_eq!(
            links.permit_portal_url.as_deref(),
            Some("https://us.cloudpermit.com/killington-vt/")
        );
        assert_eq!(
            links.listers_url.as_deref(),
            Some("https://www.killingtontown.com/listers")
        );
        assert_eq!(
            links.town_office_url.as_deref(),
            Some("https://www.killingtontown.com/townmanager")
        );
        assert_eq!(links.assessor_url.as_deref(), Some(VGSI_SEARCH_URL));
        assert_eq!(links.assessor_label.as_deref(), Some("VGSI card"));
        assert_eq!(links.land_records_url.as_deref(), Some(DEED_SEARCH_URL));
        assert_eq!(links.land_records_label.as_deref(), Some("RECORDhub"));
        assert_eq!(
            links.tax_url.as_deref(),
            Some("https://www.killingtontown.com/townmanager")
        );
        assert_eq!(links.tax_label.as_deref(), Some("town office"));
    }

    #[test]
    fn burlington_links_come_from_the_registry() {
        let links = ParcelLinks::for_town("burlington", "999-999-10003", None);

        assert_eq!(
            links.assessor_url.as_deref(),
            Some("https://property.burlingtonvt.gov/")
        );
        assert_eq!(
            links.assessor_label.as_deref(),
            Some("City assessor record")
        );
        assert_eq!(
            links.land_records_url.as_deref(),
            Some("https://www.burlingtonvt.gov/211/Land-Records")
        );
        assert_eq!(
            links.land_records_label.as_deref(),
            Some("City land records")
        );
        assert_eq!(
            links.tax_url.as_deref(),
            Some("https://www.burlingtonvt.gov/429/Property-Tax-Calculator")
        );
        assert_eq!(links.tax_label.as_deref(), Some("City tax page"));
        assert_eq!(
            links.permit_portal_url.as_deref(),
            Some("https://burlingtonvt.portal.opengov.com/")
        );
        assert!(links.vgsi_url.is_none());
        assert!(links.vgsi_form.is_none());
        assert!(links.deed_url.is_none());
        assert!(links.property_cards_url.is_none());
        assert!(links.grand_list_url.is_none());
        assert!(links.rate_card_url.is_none());
    }

    #[test]
    fn montpelier_links_use_the_city_records_not_vgsi() {
        let links = ParcelLinks::for_town("Montpelier", "999-999-10004", None);

        assert_eq!(
            links.assessor_url.as_deref(),
            Some("https://www.montpelier-vt.org/149/Assessor")
        );
        assert_eq!(links.assessor_label.as_deref(), Some("City assessor"));
        assert_eq!(
            links.property_cards_url.as_deref(),
            Some("http://montpeliervt.patriotproperties.com/default.asp")
        );
        assert_eq!(
            links.grand_list_url.as_deref(),
            Some("https://www.montpelier-vt.org/DocumentCenter/View/12867")
        );
        assert_eq!(
            links.rate_card_url.as_deref(),
            Some("https://www.montpelier-vt.org/DocumentCenter/View/12904")
        );
        assert_eq!(
            links.land_records_url.as_deref(),
            Some("https://www.montpelier-vt.org/162/City-Clerk")
        );
        assert_eq!(
            links.tax_url.as_deref(),
            Some("https://www.montpelier-vt.org/303/Property-Tax-Information")
        );
        assert_eq!(
            links.permit_portal_url.as_deref(),
            Some("https://www.montpelier-vt.org/228/Planning-Community-Development")
        );
        assert_eq!(
            links.permit_portal_label.as_deref(),
            Some("City planning and zoning")
        );
        assert!(links.vgsi_url.is_none());
        assert!(links.vgsi_form.is_none());
        assert!(links.deed_url.is_none());
        assert!(links.listers_url.is_none());
        assert_ne!(links.assessor_label.as_deref(), Some("town lister"));
    }

    #[test]
    fn an_unknown_town_falls_back_to_the_vmcta_directory() {
        let links = ParcelLinks::for_town("EXAMPLE", "999-999-10002", None);

        assert!(links.vgsi_url.is_none());
        assert!(links.vgsi_form.is_none());
        assert!(links.deed_url.is_none());
        assert!(links.permit_portal_url.is_none());
        assert!(links.listers_url.is_none());
        assert!(links.town_office_url.is_none());
        assert!(links.assessor_url.is_none());
        assert!(links.assessor_label.is_none());
        assert_eq!(
            links.land_records_url.as_deref(),
            Some(VMCTA_LAND_RECORDS_URL)
        );
        assert_eq!(
            links.land_records_label.as_deref(),
            Some("VMCTA land records directory")
        );
        assert!(links.tax_url.is_none());
        assert!(links.tax_label.is_none());
        assert_eq!(links.wwdocs_search, "999-999-10002");
        assert_eq!(links.wwdocs_url, WWDOCS_SEARCH_URL);
    }
}
