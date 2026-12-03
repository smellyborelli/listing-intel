//! External public data sources.

pub mod fema;
pub mod fred;
pub mod ptt;
pub mod vcgi;
pub mod zillow;

use crate::error::Error;
use crate::sources::fred::FredTransport;
use crate::sources::vcgi::{DoctorCheck, Transport};
use crate::sources::zillow::ZillowTransport;
use crate::town::TownTransport;

/// A year-over-year base counts only when it sits this close to the target
/// date. A weekly series is one or two days off; a monthly one lands on the
/// month end. A reading further away belongs to a different year.
pub(crate) const YOY_TOLERANCE_DAYS: i64 = 31;

/// The observation closest to twelve months before `latest_date`, accepted
/// only when it sits within [`YOY_TOLERANCE_DAYS`] of that target. When two
/// readings are equally close, the earlier one wins. The latest reading itself
/// is never its own base.
pub(crate) fn nearest_year_ago(
    observations: &[(chrono::NaiveDate, f64)],
    latest_date: chrono::NaiveDate,
) -> Option<(chrono::NaiveDate, f64)> {
    use chrono::Months;

    let target = latest_date.checked_sub_months(Months::new(12))?;
    observations
        .iter()
        .copied()
        .filter(|(date, _)| *date != latest_date)
        .min_by_key(|(date, _)| ((*date - target).num_days().abs(), *date))
        .filter(|(date, _)| (*date - target).num_days().abs() <= YOY_TOLERANCE_DAYS)
}

/// Full health check: the three VCGI layers, FEMA, FRED, Zillow, and the two
/// Killington town pages. The default [`vcgi::doctor`] checks only the three
/// VCGI layers.
pub fn doctor_full<T, F, Z, N>(
    vcgi_transport: &T,
    fred_transport: &F,
    zillow_transport: &Z,
    town_transport: &N,
) -> Vec<DoctorCheck>
where
    T: Transport,
    F: FredTransport,
    Z: ZillowTransport,
    N: TownTransport,
{
    let mut checks = vcgi::doctor(vcgi_transport);
    checks.push(fema_check(vcgi_transport));
    checks.push(fred_check(fred_transport));
    checks.push(zillow_check(zillow_transport));
    checks.extend(crate::town::doctor_town(town_transport));
    checks
}

fn fema_check<T: Transport>(transport: &T) -> DoctorCheck {
    let url = fema::fema_query_url(&fema::DOCTOR_POINT);
    vcgi::json_check("FEMA NFHL", transport, &url)
}

fn fred_check<F: FredTransport>(transport: &F) -> DoctorCheck {
    let url = fred::series_url("MORTGAGE30US");
    match transport.get_text(&url) {
        Ok(text) => {
            let ok = !text.trim().is_empty();
            DoctorCheck {
                name: "FRED mortgage rate".to_string(),
                status: Some(200),
                ok,
                error: (!ok).then(|| "empty response body".to_string()),
            }
        }
        Err(Error::Http { status, .. }) => DoctorCheck {
            name: "FRED mortgage rate".to_string(),
            status: Some(status),
            ok: false,
            error: Some(format!("HTTP {status}")),
        },
        Err(error) => DoctorCheck {
            name: "FRED mortgage rate".to_string(),
            status: None,
            ok: false,
            error: Some(error.to_string()),
        },
    }
}

fn zillow_check<Z: ZillowTransport>(transport: &Z) -> DoctorCheck {
    let url = zillow::ZHVI_URL;
    match transport.head(url) {
        Ok(info) => {
            let ok = info.status == 200;
            DoctorCheck {
                name: "Zillow ZHVI".to_string(),
                status: Some(info.status),
                ok,
                error: (!ok).then(|| format!("HTTP {}", info.status)),
            }
        }
        Err(Error::Http { status, .. }) => DoctorCheck {
            name: "Zillow ZHVI".to_string(),
            status: Some(status),
            ok: false,
            error: Some(format!("HTTP {status}")),
        },
        Err(error) => DoctorCheck {
            name: "Zillow ZHVI".to_string(),
            status: None,
            ok: false,
            error: Some(error.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use serde_json::json;

    use super::*;
    use crate::error::Result;
    use crate::sources::vcgi::{E911_LAYER, JsonResponse, PARCEL_LAYER, TRANSFER_LAYER};
    use crate::sources::zillow::HeadInfo;
    use crate::town::TownTransport;

    #[derive(Default)]
    struct JsonTransport {
        urls: RefCell<Vec<String>>,
    }

    impl Transport for JsonTransport {
        fn get_json(&self, url: &str) -> Result<JsonResponse> {
            self.urls.borrow_mut().push(url.to_string());
            Ok(JsonResponse {
                status: 200,
                body: json!({"count": 1}),
            })
        }
    }

    #[derive(Default)]
    struct TextTransport {
        urls: RefCell<Vec<String>>,
    }

    impl FredTransport for TextTransport {
        fn get_text(&self, url: &str) -> Result<String> {
            self.urls.borrow_mut().push(url.to_string());
            Ok("observation_date,MORTGAGE30US\n2026-11-25,7.21\n".to_string())
        }
    }

    #[derive(Default)]
    struct HeadTransport {
        urls: RefCell<Vec<String>>,
    }

    impl ZillowTransport for HeadTransport {
        fn head(&self, url: &str) -> Result<HeadInfo> {
            self.urls.borrow_mut().push(url.to_string());
            Ok(HeadInfo {
                status: 200,
                last_modified: None,
                content_length: Some(1),
            })
        }

        fn download(&self, _url: &str, _path: &Path) -> Result<()> {
            Ok(())
        }
    }

    struct TownMock;

    impl TownTransport for TownMock {
        fn get_text(&self, url: &str) -> Result<String> {
            if url.contains("listers") {
                Ok(r#"<a href="/2026.xlsx">2026 GRAND LIST</a>"#.to_string())
            } else {
                Ok(
                    "<h2>FY2027 Tax Rates</h2><p>Resident: $1.7089</p><p>Non-res.: $1.4499</p>"
                        .to_string(),
                )
            }
        }

        fn get_bytes(&self, _url: &str) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn full_doctor_adds_the_five_extra_sources() {
        let json_mock = JsonTransport::default();
        let text_mock = TextTransport::default();
        let head_mock = HeadTransport::default();
        let town_mock = TownMock;

        let checks = doctor_full(&json_mock, &text_mock, &head_mock, &town_mock);

        assert_eq!(checks.len(), 8);
        assert!(checks.iter().all(|check| check.ok));
        let names: Vec<&str> = checks.iter().map(|check| check.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Parcels",
                "E911 points",
                "Transfers",
                "FEMA NFHL",
                "FRED mortgage rate",
                "Zillow ZHVI",
                "Killington grand list",
                "Killington tax rates"
            ]
        );

        let urls = json_mock.urls.borrow();
        assert_eq!(urls.len(), 4);
        assert!(urls[0].starts_with(PARCEL_LAYER));
        assert!(urls[1].starts_with(E911_LAYER));
        assert!(urls[2].starts_with(TRANSFER_LAYER));
        assert!(urls[3].starts_with(fema::NFHL_LAYER));
        assert!(urls[3].contains("-72.78%2C43.66"));

        assert_eq!(
            text_mock.urls.borrow().as_slice(),
            [fred::series_url("MORTGAGE30US")]
        );
        assert_eq!(
            head_mock.urls.borrow().as_slice(),
            [zillow::ZHVI_URL.to_string()]
        );
    }

    #[test]
    fn the_default_doctor_checks_only_the_three_layers() {
        let json_mock = JsonTransport::default();

        let checks = vcgi::doctor(&json_mock);

        assert_eq!(checks.len(), 3);
        assert_eq!(json_mock.urls.borrow().len(), 3);
    }
}
