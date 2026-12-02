//! Figures over the kept comp set.
//!
//! Quartiles use linear interpolation between closest ranks (the method used by
//! Excel `PERCENTILE.INC` and R type 7). With one value every quartile equals
//! that value. A stat with no input rows is `None`, never zero.

use super::{CompResult, CompsStats};

/// Median of the values. Sorts a copy.
pub fn median(values: &[f64]) -> Option<f64> {
    quantile(values, 0.5)
}

/// Quantile with linear interpolation. `q` is clamped to `0.0..=1.0`.
pub fn quantile(values: &[f64], q: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    quantile_sorted(&sorted, q)
}

fn quantile_sorted(sorted: &[f64], q: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let q = q.clamp(0.0, 1.0);
    let position = q * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    if lower == upper {
        return Some(sorted[lower]);
    }
    let fraction = position - lower as f64;
    Some(sorted[lower] + (sorted[upper] - sorted[lower]) * fraction)
}

/// Compute every stat the kept rows support.
pub fn compute(comps: &[CompResult], adjusted: bool) -> CompsStats {
    let prices: Vec<f64> = comps.iter().map(|comp| comp.comp.close_price).collect();
    let median_price = median(&prices);
    let min_price = prices.iter().copied().reduce(f64::min);
    let max_price = prices.iter().copied().reduce(f64::max);
    let mean_price = if prices.is_empty() {
        None
    } else {
        Some(prices.iter().sum::<f64>() / prices.len() as f64)
    };

    let price_per_sqft: Vec<f64> = comps
        .iter()
        .filter_map(|comp| match comp.comp.sqft {
            Some(sqft) if sqft > 0.0 => Some(comp.comp.close_price / sqft),
            _ => None,
        })
        .collect();

    let dom: Vec<f64> = comps
        .iter()
        .filter_map(|comp| comp.comp.dom.map(f64::from))
        .collect();

    let list_to_sale: Vec<f64> = comps
        .iter()
        .filter_map(|comp| match comp.comp.list_price {
            Some(list) if list > 0.0 => Some(comp.comp.close_price / list),
            _ => None,
        })
        .collect();

    let adjusted_prices: Vec<f64> = comps
        .iter()
        .filter_map(|comp| comp.size_adjusted_price)
        .collect();

    CompsStats {
        median_price,
        mean_price,
        min_price,
        max_price,
        median_price_per_sqft: median(&price_per_sqft),
        lower_quartile_price_per_sqft: quantile(&price_per_sqft, 0.25),
        upper_quartile_price_per_sqft: quantile(&price_per_sqft, 0.75),
        median_dom: median(&dom),
        median_list_to_sale_ratio: median(&list_to_sale),
        median_size_adjusted_price: if adjusted {
            median(&adjusted_prices)
        } else {
            None
        },
        lower_quartile_size_adjusted_price: if adjusted {
            quantile(&adjusted_prices, 0.25)
        } else {
            None
        },
        upper_quartile_size_adjusted_price: if adjusted {
            quantile(&adjusted_prices, 0.75)
        } else {
            None
        },
        size_adjustment_label: adjusted.then(|| "size-only naive adjustment".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Comp;

    fn comp(price: f64, sqft: Option<f64>, dom: Option<u32>, list: Option<f64>) -> CompResult {
        CompResult {
            comp: Comp {
                address: "1 Test Way".to_string(),
                status: "sold".to_string(),
                close_date: Some("2026-01-01".to_string()),
                close_price: price,
                list_price: list,
                dom,
                beds: None,
                baths: None,
                sqft,
                year_built: None,
                lot_acres: None,
                listing_date: None,
                property_type: None,
                mls_id: None,
                source: "csv".to_string(),
            },
            size_adjusted_price: None,
        }
    }

    #[test]
    fn median_handles_odd_and_even_counts() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn quartiles_use_linear_interpolation() {
        let values = [200.0, 225.0, 250.0];
        assert_eq!(quantile(&values, 0.25), Some(212.5));
        assert_eq!(quantile(&values, 0.5), Some(225.0));
        assert_eq!(quantile(&values, 0.75), Some(237.5));
        assert_eq!(quantile(&[200.0], 0.25), Some(200.0));
    }

    #[test]
    fn compute_matches_the_fixture_values() {
        let comps = vec![
            comp(300_000.0, Some(1500.0), Some(40), Some(310_000.0)),
            comp(450_000.0, Some(2000.0), Some(25), Some(460_000.0)),
            comp(250_000.0, Some(1000.0), Some(60), Some(255_000.0)),
        ];
        let stats = compute(&comps, false);

        assert_eq!(stats.median_price, Some(300_000.0));
        assert_eq!(stats.mean_price, Some(1_000_000.0 / 3.0));
        assert_eq!(stats.min_price, Some(250_000.0));
        assert_eq!(stats.max_price, Some(450_000.0));
        assert_eq!(stats.median_price_per_sqft, Some(225.0));
        assert_eq!(stats.lower_quartile_price_per_sqft, Some(212.5));
        assert_eq!(stats.upper_quartile_price_per_sqft, Some(237.5));
        assert_eq!(stats.median_dom, Some(40.0));
        assert!((stats.median_list_to_sale_ratio.unwrap() - 450_000.0 / 460_000.0).abs() < 1e-12);
        assert_eq!(stats.median_size_adjusted_price, None);
        assert_eq!(stats.lower_quartile_size_adjusted_price, None);
        assert_eq!(stats.upper_quartile_size_adjusted_price, None);
        assert_eq!(stats.size_adjustment_label, None);
    }

    #[test]
    fn size_adjusted_quartiles_use_the_adjusted_prices() {
        let mut comps = vec![
            comp(300_000.0, Some(1500.0), Some(40), Some(310_000.0)),
            comp(450_000.0, Some(2000.0), Some(25), Some(460_000.0)),
            comp(250_000.0, Some(1000.0), Some(60), Some(255_000.0)),
        ];
        for (comp, adjusted) in comps.iter_mut().zip([300_000.0, 337_500.0, 375_000.0]) {
            comp.size_adjusted_price = Some(adjusted);
        }

        let stats = compute(&comps, true);

        assert_eq!(stats.median_size_adjusted_price, Some(337_500.0));
        assert_eq!(stats.lower_quartile_size_adjusted_price, Some(318_750.0));
        assert_eq!(stats.upper_quartile_size_adjusted_price, Some(356_250.0));
        assert_eq!(
            stats.size_adjustment_label.as_deref(),
            Some("size-only naive adjustment")
        );
    }

    #[test]
    fn a_missing_input_omits_only_its_own_stat() {
        let comps = vec![comp(300_000.0, None, None, None)];
        let stats = compute(&comps, false);

        assert_eq!(stats.median_price, Some(300_000.0));
        assert_eq!(stats.median_price_per_sqft, None);
        assert_eq!(stats.median_dom, None);
        assert_eq!(stats.median_list_to_sale_ratio, None);
    }
}
