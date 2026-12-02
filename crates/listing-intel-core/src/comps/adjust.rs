//! Size-only naive adjustment.
//!
//! `size_adjusted_price = close_price * subject_sqft / comp_sqft`. This adjusts
//! for living area and nothing else. It does not adjust for condition, garage,
//! view, lot, or time. A row without living area is left unadjusted.

use crate::types::Comp;

/// Scale a comp's close price to the subject's living area.
///
/// Returns `None` when either side has no usable area, so the caller can report
/// the row as unadjusted rather than invent a number.
pub fn size_adjusted_price(comp: &Comp, subject_sqft: f64) -> Option<f64> {
    match comp.sqft {
        Some(sqft) if sqft > 0.0 && subject_sqft > 0.0 => {
            Some(comp.close_price * subject_sqft / sqft)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp(close_price: f64, sqft: Option<f64>) -> Comp {
        Comp {
            address: "1 Test Way".to_string(),
            status: "sold".to_string(),
            close_date: Some("2026-01-01".to_string()),
            close_price,
            list_price: None,
            dom: None,
            beds: None,
            baths: None,
            sqft,
            year_built: None,
            lot_acres: None,
            listing_date: None,
            property_type: None,
            mls_id: None,
            source: "csv".to_string(),
        }
    }

    #[test]
    fn scales_close_price_to_the_subject_area() {
        assert_eq!(
            size_adjusted_price(&comp(300_000.0, Some(1500.0)), 1800.0),
            Some(360_000.0)
        );
        assert_eq!(
            size_adjusted_price(&comp(450_000.0, Some(2000.0)), 1800.0),
            Some(405_000.0)
        );
    }

    #[test]
    fn missing_or_zero_area_is_unadjusted() {
        assert_eq!(size_adjusted_price(&comp(300_000.0, None), 1800.0), None);
        assert_eq!(
            size_adjusted_price(&comp(300_000.0, Some(0.0)), 1800.0),
            None
        );
        assert_eq!(
            size_adjusted_price(&comp(300_000.0, Some(1500.0)), 0.0),
            None
        );
    }
}
