//! The external links for one parcel.
//!
//! The VGSI and RECORDhub tenants are town only; the permit portal comes from
//! the town config.

use crate::sources::ptt::format_span;
use crate::town::{DEED_SEARCH_URL, VGSI_SEARCH_URL, WWDOCS_SEARCH_URL, town_config};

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
        Self {
            span: formatted.clone(),
            book_page: book_page.map(str::to_string),
            vgsi_url,
            vgsi_form,
            wwdocs_url: WWDOCS_SEARCH_URL.to_string(),
            wwdocs_search: formatted,
            deed_url: killington.then(|| DEED_SEARCH_URL.to_string()),
            permit_portal_url: config
                .as_ref()
                .and_then(|config| config.permit_portal_url.clone()),
            listers_url: config.as_ref().map(|config| config.listers_url.clone()),
            town_office_url: config.map(|config| config.tax_url),
        }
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
    }

    #[test]
    fn another_town_has_no_vgsi_deed_tenant_or_portal() {
        let links = ParcelLinks::for_town("EXAMPLE", "999-999-10002", None);

        assert!(links.vgsi_url.is_none());
        assert!(links.vgsi_form.is_none());
        assert!(links.deed_url.is_none());
        assert!(links.permit_portal_url.is_none());
        assert!(links.listers_url.is_none());
        assert!(links.town_office_url.is_none());
        assert_eq!(links.wwdocs_search, "999-999-10002");
        assert_eq!(links.wwdocs_url, WWDOCS_SEARCH_URL);
    }
}
