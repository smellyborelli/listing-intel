//! Figures over the kept rental set.
//!
//! A stat with no input rows is `None`, never zero. Rent per square foot uses
//! only rows that carry a positive living area.

use crate::comps::stats::median;
use crate::types::RentalComp;

/// The figures the kept rental rows support.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RentalStats {
    pub median_rent: Option<f64>,
    pub mean_rent: Option<f64>,
    pub rent_per_sqft: Option<f64>,
    pub min_rent: Option<f64>,
    pub max_rent: Option<f64>,
}

/// Compute every rental stat the kept rows support.
pub fn compute(comps: &[RentalComp]) -> RentalStats {
    let rents: Vec<f64> = comps.iter().map(|comp| comp.rent).collect();
    let rent_per_sqft: Vec<f64> = comps
        .iter()
        .filter_map(|comp| match comp.sqft {
            Some(sqft) if sqft > 0.0 => Some(comp.rent / sqft),
            _ => None,
        })
        .collect();

    RentalStats {
        median_rent: median(&rents),
        mean_rent: if rents.is_empty() {
            None
        } else {
            Some(rents.iter().sum::<f64>() / rents.len() as f64)
        },
        rent_per_sqft: median(&rent_per_sqft),
        min_rent: rents.iter().copied().reduce(f64::min),
        max_rent: rents.iter().copied().reduce(f64::max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp(rent: f64, sqft: Option<f64>) -> RentalComp {
        RentalComp {
            address: "1 Test Road".to_string(),
            rent,
            beds: None,
            baths: None,
            sqft,
            date: None,
        }
    }

    #[test]
    fn median_and_mean_handle_odd_and_even_counts() {
        let odd = compute(&[comp(2000.0, None), comp(2400.0, None), comp(2500.0, None)]);
        assert_eq!(odd.median_rent, Some(2400.0));
        assert_eq!(odd.mean_rent, Some(2300.0));

        let even = compute(&[comp(2200.0, None), comp(2500.0, None)]);
        assert_eq!(even.median_rent, Some(2350.0));
        assert_eq!(even.mean_rent, Some(2350.0));

        let empty = compute(&[]);
        assert_eq!(empty.median_rent, None);
        assert_eq!(empty.mean_rent, None);
    }

    #[test]
    fn rent_per_sqft_uses_only_rows_with_living_area() {
        let stats = compute(&[
            comp(2400.0, Some(1200.0)),
            comp(2700.0, Some(900.0)),
            comp(2000.0, None),
        ]);

        assert_eq!(stats.rent_per_sqft, Some((2.0 + 3.0) / 2.0));
        assert_eq!(stats.min_rent, Some(2000.0));
        assert_eq!(stats.max_rent, Some(2700.0));
    }

    #[test]
    fn a_missing_input_omits_only_its_own_stat() {
        let stats = compute(&[comp(2000.0, None)]);

        assert_eq!(stats.median_rent, Some(2000.0));
        assert_eq!(stats.rent_per_sqft, None);
        assert_eq!(stats.min_rent, Some(2000.0));
        assert_eq!(stats.max_rent, Some(2000.0));
    }
}
