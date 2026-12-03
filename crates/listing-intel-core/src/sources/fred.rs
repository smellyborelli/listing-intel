//! Keyless FRED series at `fredgraph.csv`.
//!
//! The endpoint returns a two-column CSV: `observation_date,SERIES`. A missing
//! reading is the literal `.`; it is skipped, never treated as zero. Each series
//! becomes one [`MarketPoint`] with the latest reading, the reading nearest
//! twelve months earlier when it is within a month of that date, and the
//! percent change between them.

use std::time::Duration;

use chrono::NaiveDate;

use crate::error::{Error, Result};
use crate::sources::nearest_year_ago;
use crate::types::{County, MarketGap, MarketPoint};

pub const FRED_ENDPOINT: &str = "https://fred.stlouisfed.org/graph/fredgraph.csv";
pub const FRED_SOURCE: &str = "fred";

/// One FRED series: the id the CSV is keyed by and the area it describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FredSeries {
    pub id: String,
    pub geo: String,
}

/// The series one market run reads: the national mortgage rate and the
/// statewide house price index always, plus the county index when the parcel's
/// county was resolved. No county id is hardcoded; the FIPS comes from the
/// county object.
pub fn series(county: Option<&County>) -> Vec<FredSeries> {
    let mut series = vec![
        FredSeries {
            id: "MORTGAGE30US".to_string(),
            geo: "US".to_string(),
        },
        FredSeries {
            id: "VTSTHPI".to_string(),
            geo: "VT".to_string(),
        },
    ];
    if let Some(county) = county {
        series.push(FredSeries {
            id: format!("ATNHPIUS{}A", county.fips),
            geo: format!("{}, VT", county.name),
        });
    }
    series
}

/// The keyless CSV URL for one series.
pub fn series_url(id: &str) -> String {
    format!("{FRED_ENDPOINT}?id={id}")
}

/// Minimal HTTP surface so tests can stay offline.
pub trait FredTransport {
    fn get_text(&self, url: &str) -> Result<String>;
}

/// Blocking HTTP transport for FRED.
pub struct FredHttp {
    client: reqwest::blocking::Client,
}

impl FredHttp {
    pub fn new() -> Result<Self> {
        // FRED's edge blocks unknown User-Agent values. Measured 2026-11-30:
        // `curl -A "curl/8.7.1"` returned HTTP 200 with 47,075 bytes, while
        // `curl -A "listing-intel/0.1"` reset the connection (HTTP 000), both
        // repeatably. Send the curl agent and HTTP/1.1.
        let client = reqwest::blocking::Client::builder()
            .user_agent("curl/8.7.1")
            .http1_only()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(Error::Client)?;
        Ok(Self { client })
    }
}

impl FredTransport for FredHttp {
    fn get_text(&self, url: &str) -> Result<String> {
        let response = match self.client.get(url).send() {
            Ok(response) => response,
            Err(_) => self
                .client
                .get(url)
                .send()
                .map_err(|source| Error::Network {
                    url: url.to_string(),
                    source,
                })?,
        };
        let status = response.status().as_u16();
        if status >= 400 {
            return Err(Error::Http {
                status,
                url: url.to_string(),
            });
        }
        response.text().map_err(|source| Error::Network {
            url: url.to_string(),
            source,
        })
    }
}

/// Parse one FRED CSV body. Returns `Ok(None)` when every row is missing or
/// unreadable; a malformed header is an error because the endpoint contract
/// changed.
pub fn parse_series_csv(
    series: &str,
    geo: &str,
    url: &str,
    retrieved_at: &str,
    text: &str,
) -> Result<Option<MarketPoint>> {
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(text.as_bytes());

    let headers = reader
        .headers()
        .map_err(|error| parse_error(url, error))?
        .clone();
    if headers.len() < 2 {
        return Err(Error::BadResponse {
            url: url.to_string(),
            message: "expected an observation_date and a series column".to_string(),
        });
    }
    let date_index = headers
        .iter()
        .position(|header| header.eq_ignore_ascii_case("observation_date"))
        .unwrap_or(0);
    let value_index = headers
        .iter()
        .position(|header| header.eq_ignore_ascii_case(series))
        .unwrap_or(if date_index == 0 { 1 } else { 0 });

    let mut observations: Vec<(NaiveDate, f64)> = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|error| parse_error(url, error))?;
        let Some(date) = record.get(date_index).and_then(parse_date) else {
            continue;
        };
        let Some(value) = record.get(value_index).and_then(parse_value) else {
            continue;
        };
        observations.push((date, value));
    }

    let Some((latest_date, latest_value)) =
        observations.iter().copied().max_by_key(|(date, _)| *date)
    else {
        return Ok(None);
    };

    let prior = nearest_year_ago(&observations, latest_date);
    let yoy_pct = prior.and_then(|(_, prior_value)| percent_change(latest_value, prior_value));

    Ok(Some(MarketPoint {
        source: FRED_SOURCE.to_string(),
        metric: series.to_string(),
        geo: geo.to_string(),
        date: latest_date.to_string(),
        value: latest_value,
        yoy_pct,
        source_url: url.to_string(),
        retrieved_at: retrieved_at.to_string(),
        vintage: None,
    }))
}

/// Every FRED point plus a named gap for every series that failed or returned
/// no usable observation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FredBatch {
    pub points: Vec<MarketPoint>,
    pub gaps: Vec<MarketGap>,
    pub attempted: usize,
    pub failed: usize,
}

/// Fetch every series for the run. One failed series does not stop the others.
pub fn fetch_all<T: FredTransport>(
    transport: &T,
    retrieved_at: &str,
    county: Option<&County>,
) -> FredBatch {
    let mut batch = FredBatch::default();

    for entry in series(county) {
        batch.attempted += 1;
        let url = series_url(&entry.id);
        match transport.get_text(&url) {
            Ok(text) => match parse_series_csv(&entry.id, &entry.geo, &url, retrieved_at, &text) {
                Ok(Some(point)) => batch.points.push(point),
                Ok(None) => batch.gaps.push(MarketGap {
                    source: FRED_SOURCE.to_string(),
                    metric: entry.id.clone(),
                    geo: entry.geo.clone(),
                    message: format!("no usable {} observation returned", entry.id),
                }),
                Err(error) => {
                    batch.failed += 1;
                    batch.gaps.push(MarketGap {
                        source: FRED_SOURCE.to_string(),
                        metric: entry.id.clone(),
                        geo: entry.geo.clone(),
                        message: error.to_string(),
                    });
                }
            },
            Err(error) => {
                batch.failed += 1;
                batch.gaps.push(MarketGap {
                    source: FRED_SOURCE.to_string(),
                    metric: entry.id.clone(),
                    geo: entry.geo.clone(),
                    message: error.to_string(),
                });
            }
        }
    }

    batch
}

fn parse_date(raw: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").ok()
}

fn parse_value(raw: &str) -> Option<f64> {
    let raw = raw.trim();
    if raw.is_empty()
        || raw == "."
        || raw.eq_ignore_ascii_case("na")
        || raw.eq_ignore_ascii_case("null")
    {
        return None;
    }
    raw.parse().ok()
}

fn percent_change(latest: f64, earlier: f64) -> Option<f64> {
    if earlier == 0.0 {
        None
    } else {
        Some((latest / earlier - 1.0) * 100.0)
    }
}

fn parse_error(url: &str, error: csv::Error) -> Error {
    Error::BadResponse {
        url: url.to_string(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RETRIEVED_AT: &str = "2026-11-30";
    const MORTGAGE_URL: &str = "https://fred.stlouisfed.org/graph/fredgraph.csv?id=MORTGAGE30US";

    fn fixture() -> &'static str {
        include_str!("../../../../fixtures/market/fred_mortgage.csv")
    }

    fn county() -> County {
        County {
            name: "Chittenden County".to_string(),
            fips: "50007".to_string(),
            source_url: "https://example.test/counties".to_string(),
            retrieved_at: RETRIEVED_AT.to_string(),
        }
    }

    fn parse(text: &str) -> Option<MarketPoint> {
        parse_series_csv("MORTGAGE30US", "US", MORTGAGE_URL, RETRIEVED_AT, text).unwrap()
    }

    fn close(left: f64, right: f64) -> bool {
        (left - right).abs() < 1e-9
    }

    #[test]
    fn parses_fixture_latest_and_skips_the_dot_row() {
        let point = parse(fixture()).expect("point");

        assert_eq!(point.source, "fred");
        assert_eq!(point.metric, "MORTGAGE30US");
        assert_eq!(point.geo, "US");
        assert_eq!(point.date, "2026-11-25");
        assert_eq!(point.value, 7.21);
        assert_eq!(point.source_url, MORTGAGE_URL);
        assert_eq!(point.retrieved_at, RETRIEVED_AT);
        assert_eq!(point.vintage, None);
        assert!(
            point
                .yoy_pct
                .is_some_and(|value| close(value, 10.923_076_923))
        );
    }

    #[test]
    fn latest_point_is_the_maximum_date_not_the_last_row() {
        let text = "observation_date,MORTGAGE30US\n\
            2026-11-25,7.21\n\
            2025-11-20,6.50\n\
            2026-11-12,7.11\n";
        let point = parse(text).expect("point");

        assert_eq!(point.date, "2026-11-25");
        assert_eq!(point.value, 7.21);
    }

    #[test]
    fn twelve_month_change_uses_the_reading_nearest_the_target() {
        let text = "observation_date,MORTGAGE30US\n\
            2025-11-20,6.50\n\
            2025-12-31,7.00\n\
            2026-11-25,7.21\n";
        let point = parse(text).expect("point");

        assert_eq!(point.date, "2026-11-25");
        assert!(
            point
                .yoy_pct
                .is_some_and(|value| close(value, 10.923_076_923))
        );
    }

    #[test]
    fn the_nearest_week_wins_even_when_it_is_after_the_target() {
        // Target is 2025-11-25. 2025-11-20 is five days early and 2025-11-26
        // is one day late; the late reading is the true base.
        let text = "observation_date,MORTGAGE30US\n\
            2025-11-20,6.10\n\
            2025-11-26,6.23\n\
            2026-11-25,7.21\n";
        let point = parse(text).expect("point");

        assert_eq!(point.date, "2026-11-25");
        assert!(
            point
                .yoy_pct
                .is_some_and(|value| close(value, 15.730_337_078_651_672)),
            "got {:?}",
            point.yoy_pct
        );
    }

    #[test]
    fn a_reading_more_than_a_month_off_the_target_leaves_yoy_empty() {
        // 2025-10-20 is 36 days before the 2025-11-25 target: the wrong month.
        let text = "observation_date,MORTGAGE30US\n\
            2025-10-20,6.00\n\
            2026-11-25,7.21\n";
        let point = parse(text).expect("point");

        assert_eq!(point.yoy_pct, None);
    }

    #[test]
    fn missing_year_earlier_leaves_yoy_empty() {
        let text = "observation_date,MORTGAGE30US\n\
            2026-11-12,7.11\n\
            2026-11-25,7.21\n";
        let point = parse(text).expect("point");

        assert_eq!(point.yoy_pct, None);
    }

    #[test]
    fn all_dot_rows_return_no_point() {
        let text = "observation_date,MORTGAGE30US\n\
            2025-11-20,.\n\
            2026-11-25,.\n";
        assert_eq!(parse(text), None);
    }

    #[test]
    fn the_series_list_carries_the_resolved_county_id() {
        let with_county = series(Some(&county()));
        let ids: Vec<&str> = with_county
            .iter()
            .map(|series| series.id.as_str())
            .collect();

        assert_eq!(ids, ["MORTGAGE30US", "VTSTHPI", "ATNHPIUS50007A"]);
        assert_eq!(with_county[2].geo, "Chittenden County, VT");
        assert_eq!(
            series_url(&with_county[2].id),
            "https://fred.stlouisfed.org/graph/fredgraph.csv?id=ATNHPIUS50007A"
        );
    }

    #[test]
    fn no_county_means_only_the_national_and_state_series() {
        let ids: Vec<String> = series(None).into_iter().map(|series| series.id).collect();

        assert_eq!(ids, ["MORTGAGE30US", "VTSTHPI"]);
        assert!(ids.iter().all(|id| !id.starts_with("ATNHPIUS")));
    }

    #[test]
    #[ignore = "live network"]
    fn live_mortgage_series_returns_a_parseable_point() {
        let transport = FredHttp::new().expect("client");
        let url = series_url("MORTGAGE30US");
        let text = transport.get_text(&url).expect("live FRED response");
        let point = parse_series_csv("MORTGAGE30US", "US", &url, RETRIEVED_AT, &text)
            .expect("parse")
            .expect("point");

        assert_eq!(point.metric, "MORTGAGE30US");
        assert!(point.date.starts_with("20"));
        assert!(point.value > 0.0);
        assert!(point.yoy_pct.is_some());
    }

    #[test]
    #[ignore = "live network"]
    fn live_all_series_for_a_county_return_points() {
        let transport = FredHttp::new().expect("client");
        let batch = fetch_all(&transport, RETRIEVED_AT, Some(&county()));

        assert_eq!(batch.attempted, 3);
        assert_eq!(batch.failed, 0);
        assert_eq!(batch.points.len(), 3);
        assert!(batch.gaps.is_empty());
        for point in &batch.points {
            assert!(point.value > 0.0, "{}", point.metric);
        }
    }

    #[test]
    fn one_column_header_is_a_bad_response() {
        let text = "observation_date\n2026-11-25\n";
        let error =
            parse_series_csv("MORTGAGE30US", "US", MORTGAGE_URL, RETRIEVED_AT, text).unwrap_err();

        assert!(matches!(error, Error::BadResponse { .. }));
    }
}
