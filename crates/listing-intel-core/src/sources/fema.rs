//! FEMA National Flood Hazard Layer lookup.
//!
//! The point is geocoded from the VCGI E911 point layer first and the Census
//! geocoder second. The coordinates then go to NFHL layer 28. A point with no
//! flood polygon is reported as a named gap, never as an error and never as
//! "no flood risk". A `STATIC_BFE` of `-9999` means the layer has no elevation,
//! so the report carries no base flood elevation.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::sources::vcgi::{JsonResponse, Transport, address_forms, normalize_address};

pub const NFHL_LAYER: &str =
    "https://hazards.fema.gov/arcgis/rest/services/public/NFHL/MapServer/28/query";
pub const NFHL_FIELDS: &str = "FLD_ZONE,ZONE_SUBTY,SFHA_TF,STATIC_BFE,DEPTH";
pub const E911_GEOMETRY_LAYER: &str = "https://services1.arcgis.com/BkFxaEFNwHqX3tAw/arcgis/rest/services/FS_VCGI_OPENDATA_Emergency_ESITE_point_SP_v1/FeatureServer/0/query";
pub const CENSUS_GEOCODER: &str =
    "https://geocoding.geo.census.gov/geocoder/locations/onelineaddress";

/// The "no elevation" sentinel the NFHL uses for a numeric field.
const NO_ELEVATION: f64 = -9999.0;

/// One retry after this delay covers a transient connection reset.
const RETRY_DELAY: Duration = Duration::from_millis(500);

/// A WGS84 longitude and latitude.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GeoPoint {
    pub lon: f64,
    pub lat: f64,
}

/// The fixed point `doctor --full` checks against NFHL.
pub const DOCTOR_POINT: GeoPoint = GeoPoint {
    lon: -72.78,
    lat: 43.66,
};

/// One flood-polygon reading for a point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloodReport {
    pub zone: Option<String>,
    pub subtype: Option<String>,
    /// `Some(true)` when the Special Flood Hazard Area flag is `T`.
    pub sfha: Option<bool>,
    /// Absent when the layer reports the `-9999` sentinel.
    pub base_flood_elevation: Option<f64>,
    /// Absent when the layer reports the `-9999` sentinel.
    pub depth: Option<f64>,
    pub coordinates: GeoPoint,
    pub source_url: String,
    pub retrieved_at: String,
    /// Set when no polygon covers the point.
    pub gap: Option<String>,
    /// Set when the reading came from a small offset because the exact point
    /// reset the FEMA service.
    pub sample_note: Option<String>,
}

impl FloodReport {
    /// The zone rendered the way people say it: `Zone X`, `Zone AE`.
    pub fn zone_label(&self) -> Option<String> {
        self.zone.as_ref().map(|zone| format!("Zone {zone}"))
    }
}

/// The NFHL query URL for one point.
pub fn fema_query_url(point: &GeoPoint) -> String {
    build_url(
        NFHL_LAYER,
        &[
            ("geometry", &format!("{},{}", point.lon, point.lat)),
            ("geometryType", "esriGeometryPoint"),
            ("inSR", "4326"),
            ("spatialRel", "esriSpatialRelIntersects"),
            ("outFields", NFHL_FIELDS),
            ("returnGeometry", "false"),
            ("f", "json"),
        ],
    )
}

/// Parse one NFHL response. Never fails on an empty feature set: that is the
/// named gap `no polygon covers this point`.
pub fn parse_flood_body(
    body: &Value,
    point: GeoPoint,
    source_url: &str,
    retrieved_at: &str,
) -> FloodReport {
    let attributes = body
        .get("features")
        .and_then(Value::as_array)
        .and_then(|features| features.first())
        .and_then(|feature| feature.get("attributes"));

    match attributes {
        None => FloodReport {
            zone: None,
            subtype: None,
            sfha: None,
            base_flood_elevation: None,
            depth: None,
            coordinates: point,
            source_url: source_url.to_string(),
            retrieved_at: retrieved_at.to_string(),
            gap: Some(format!(
                "no FEMA flood polygon covers {:.6}, {:.6}",
                point.lon, point.lat
            )),
            sample_note: None,
        },
        Some(attributes) => FloodReport {
            zone: string_field(attributes, "FLD_ZONE"),
            subtype: string_field(attributes, "ZONE_SUBTY"),
            sfha: sfha_field(attributes, "SFHA_TF"),
            base_flood_elevation: elevation_field(attributes, "STATIC_BFE"),
            depth: elevation_field(attributes, "DEPTH"),
            coordinates: point,
            source_url: source_url.to_string(),
            retrieved_at: retrieved_at.to_string(),
            gap: None,
            sample_note: None,
        },
    }
}

/// Geocode, query NFHL, and return the reading. If the exact point resets the
/// service, sample a ring of small offsets and keep the first reading, with a
/// note naming the offset.
pub fn flood_lookup<T: Transport>(
    transport: &T,
    address: &str,
    town: Option<&str>,
    retrieved_at: &str,
) -> Result<FloodReport> {
    let point = geocode(transport, address, town)?;
    let mut last_error = None;

    for (label, dlat, dlon) in std::iter::once(("exact", 0.0, 0.0)).chain(SAMPLE_OFFSETS) {
        let sample = GeoPoint {
            lon: point.lon + dlon,
            lat: point.lat + dlat,
        };
        let url = fema_query_url(&sample);
        match get_json_with_retry(transport, &url) {
            Ok(response) => match ensure_arcgis_ok(&response.body, &url) {
                Ok(()) => {
                    let mut report = parse_flood_body(&response.body, sample, &url, retrieved_at);
                    if label != "exact" {
                        report.sample_note = Some(format!(
                            "Sampled {label} of the geocoded point; the exact point reset the FEMA service."
                        ));
                    }
                    return Ok(report);
                }
                Err(error) => last_error = Some(error),
            },
            Err(error) => last_error = Some(error),
        }
    }

    Err(last_error.unwrap_or_else(|| Error::BadResponse {
        url: fema_query_url(&point),
        message: "FEMA returned no response".to_string(),
    }))
}

/// Small offsets, about 10 m, in a ring. Labels are for the report note.
const SAMPLE_OFFSETS: [(&str, f64, f64); 8] = [
    ("10 m north", 0.00009, 0.0),
    ("10 m south", -0.00009, 0.0),
    ("10 m east", 0.0, 0.00012),
    ("10 m west", 0.0, -0.00012),
    ("14 m northeast", 0.00006, 0.00008),
    ("14 m northwest", 0.00006, -0.00008),
    ("14 m southeast", -0.00006, 0.00008),
    ("14 m southwest", -0.00006, -0.00008),
];

/// Retry a network error once. A transient reset must not remove the flood
/// row. The second failure stays an error, so the report names a gap.
fn get_json_with_retry<T: Transport>(transport: &T, url: &str) -> Result<JsonResponse> {
    match transport.get_json(url) {
        Err(Error::Network { .. }) => {
            std::thread::sleep(RETRY_DELAY);
            transport.get_json(url)
        }
        result => result,
    }
}

/// E911 point first, Census geocoder second.
pub fn geocode<T: Transport>(transport: &T, address: &str, town: Option<&str>) -> Result<GeoPoint> {
    let forms = address_forms(address);
    if forms.is_empty() {
        return Err(Error::BadInput("address is empty".to_string()));
    }
    let town = town.map(normalize_town);
    let town = town.as_deref();

    let mut last_error = None;
    for form in &forms {
        let url = e911_geometry_url(form, town);
        match transport.get_json(&url) {
            Ok(response) => {
                if response.body.get("error").is_none()
                    && let Some(point) = parse_feature_point(&response.body)
                {
                    return Ok(point);
                }
            }
            Err(error) => last_error = Some(error),
        }
    }

    let url = census_url(address);
    match transport.get_json(&url) {
        Ok(response) => parse_census_point(&response.body).ok_or_else(|| Error::BadResponse {
            url,
            message: format!("could not geocode {address}"),
        }),
        Err(error) => Err(last_error.unwrap_or(error)),
    }
}

fn e911_geometry_url(form: &str, town: Option<&str>) -> String {
    let mut clause = format!("PRIMARYADDRESS = '{}'", sql_escape(form));
    if let Some(town) = town {
        clause.push_str(&format!(" AND TOWNNAME = '{}'", sql_escape(town)));
    }
    build_url(
        E911_GEOMETRY_LAYER,
        &[
            ("where", clause.as_str()),
            ("outFields", "SPAN,PRIMARYADDRESS,TOWNNAME"),
            ("returnGeometry", "true"),
            ("outSR", "4326"),
            ("f", "json"),
        ],
    )
}

fn census_url(address: &str) -> String {
    build_url(
        CENSUS_GEOCODER,
        &[
            ("address", address),
            ("benchmark", "Public_AR_Current"),
            ("format", "json"),
        ],
    )
}

fn parse_feature_point(body: &Value) -> Option<GeoPoint> {
    let geometry = body.get("features")?.as_array()?.first()?.get("geometry")?;
    Some(GeoPoint {
        lon: geometry.get("x")?.as_f64()?,
        lat: geometry.get("y")?.as_f64()?,
    })
}

fn parse_census_point(body: &Value) -> Option<GeoPoint> {
    let coordinates = body
        .get("result")?
        .get("addressMatches")?
        .as_array()?
        .first()?
        .get("coordinates")?;
    Some(GeoPoint {
        lon: coordinates.get("x")?.as_f64()?,
        lat: coordinates.get("y")?.as_f64()?,
    })
}

fn ensure_arcgis_ok(body: &Value, url: &str) -> Result<()> {
    if let Some(error) = body.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("ArcGIS error");
        return Err(Error::BadResponse {
            url: url.to_string(),
            message: message.to_string(),
        });
    }
    Ok(())
}

fn sfha_field(attributes: &Value, key: &str) -> Option<bool> {
    match string_field(attributes, key)?.as_str() {
        "T" => Some(true),
        "F" => Some(false),
        _ => None,
    }
}

fn elevation_field(attributes: &Value, key: &str) -> Option<f64> {
    attributes
        .get(key)
        .and_then(Value::as_f64)
        .filter(|value| value.is_finite() && (*value - NO_ELEVATION).abs() > f64::EPSILON)
}

fn string_field(attributes: &Value, key: &str) -> Option<String> {
    let value = attributes.get(key)?.as_str()?.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn normalize_town(raw: &str) -> String {
    let normalized = normalize_address(raw);
    normalized
        .strip_suffix(" VT")
        .unwrap_or(&normalized)
        .to_string()
}

fn sql_escape(value: &str) -> String {
    value.replace('\'', "''")
}

fn build_url(endpoint: &str, params: &[(&str, &str)]) -> String {
    let mut url = String::from(endpoint);
    for (index, (key, value)) in params.iter().enumerate() {
        url.push(if index == 0 { '?' } else { '&' });
        url.push_str(&percent_encode(key));
        url.push('=');
        url.push_str(&percent_encode(value));
    }
    url
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CANARY: GeoPoint = GeoPoint {
        lon: -72.78,
        lat: 43.66,
    };
    const RETRIEVED_AT: &str = "2026-11-30";

    fn canary_body() -> Value {
        json!({
            "features": [{
                "attributes": {
                    "FLD_ZONE": "X",
                    "ZONE_SUBTY": "AREA OF MINIMAL FLOOD HAZARD",
                    "SFHA_TF": "F",
                    "STATIC_BFE": -9999.0,
                    "DEPTH": -9999.0
                }
            }]
        })
    }

    #[test]
    fn canary_parses_zone_x_and_drops_the_9999_elevation() {
        let url = fema_query_url(&CANARY);
        let flood = parse_flood_body(&canary_body(), CANARY, &url, RETRIEVED_AT);

        assert_eq!(flood.zone.as_deref(), Some("X"));
        assert_eq!(
            flood.subtype.as_deref(),
            Some("AREA OF MINIMAL FLOOD HAZARD")
        );
        assert_eq!(flood.sfha, Some(false));
        assert_eq!(flood.base_flood_elevation, None);
        assert_eq!(flood.depth, None);
        assert_eq!(flood.gap, None);
        assert_eq!(flood.zone_label().as_deref(), Some("Zone X"));
        assert_eq!(flood.coordinates, CANARY);
        assert_eq!(flood.source_url, url);
        assert_eq!(flood.retrieved_at, RETRIEVED_AT);
    }

    #[test]
    fn empty_feature_set_is_a_named_gap_not_an_error() {
        let url = fema_query_url(&CANARY);
        let flood = parse_flood_body(&json!({"features": []}), CANARY, &url, RETRIEVED_AT);

        assert_eq!(flood.zone, None);
        assert_eq!(flood.sfha, None);
        assert_eq!(flood.base_flood_elevation, None);
        let gap = flood.gap.expect("gap");
        assert!(gap.contains("no FEMA flood polygon"));
        assert!(gap.contains("-72.780000"));
    }

    #[test]
    fn a_real_elevation_survives_and_sfha_t_is_true() {
        let body = json!({
            "features": [{
                "attributes": {
                    "FLD_ZONE": "AE",
                    "ZONE_SUBTY": null,
                    "SFHA_TF": "T",
                    "STATIC_BFE": 512.4,
                    "DEPTH": 3.0
                }
            }]
        });
        let flood = parse_flood_body(&body, CANARY, "u", RETRIEVED_AT);

        assert_eq!(flood.zone.as_deref(), Some("AE"));
        assert_eq!(flood.subtype, None);
        assert_eq!(flood.sfha, Some(true));
        assert_eq!(flood.base_flood_elevation, Some(512.4));
        assert_eq!(flood.depth, Some(3.0));
    }

    #[test]
    fn the_query_carries_the_point_and_the_fields() {
        let url = fema_query_url(&CANARY);

        assert!(url.starts_with(NFHL_LAYER));
        assert!(url.contains("geometry=-72.78%2C43.66"));
        assert!(url.contains("geometryType=esriGeometryPoint"));
        assert!(url.contains("inSR=4326"));
        assert!(url.contains("spatialRel=esriSpatialRelIntersects"));
        assert!(url.contains("outFields=FLD_ZONE%2CZONE_SUBTY%2CSFHA_TF%2CSTATIC_BFE%2CDEPTH"));
        assert!(url.contains("returnGeometry=false"));
        assert!(url.contains("f=json"));
    }

    #[test]
    fn census_geometry_parses_to_lon_and_lat() {
        let body = json!({
            "result": {
                "addressMatches": [{
                    "coordinates": {"x": -72.78, "y": 43.66}
                }]
            }
        });
        let point = parse_census_point(&body).expect("point");

        assert_eq!(point, CANARY);
    }
}
