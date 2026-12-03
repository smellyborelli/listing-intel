//! `market` — FRED and Zillow history for one ZIP.

use listing_intel_core::sources::fred;
use listing_intel_core::sources::zillow::{self, CacheLine};
use listing_intel_core::{Error, MarketReport, Result, retrieved_at_today};

/// Everything the `market` subcommand accepts.
#[derive(Debug, Clone)]
pub struct MarketArgs {
    pub zip: String,
    pub json: bool,
    pub refresh: bool,
}

pub fn run(args: MarketArgs) -> Result<()> {
    let zip = args.zip.trim().to_string();
    if zip.is_empty() {
        return Err(Error::BadInput("--zip is empty".to_string()));
    }
    let retrieved_at = retrieved_at_today();

    let fred_transport = fred::FredHttp::new()?;
    // The standalone command has no town, so no county series. The report
    // command resolves the county from the parcel's town polygon.
    let fred_batch = fred::fetch_all(&fred_transport, &retrieved_at, None);

    let zillow_transport = zillow::ZillowHttp::new()?;
    let zillow_batch = zillow::fetch_all(
        &zillow_transport,
        &zip,
        &zillow::default_zillow_cache_dir(),
        args.refresh,
        &retrieved_at,
    );

    let report = MarketReport {
        zip: zip.clone(),
        points: fred_batch
            .points
            .iter()
            .chain(zillow_batch.points.iter())
            .cloned()
            .collect(),
        gaps: fred_batch
            .gaps
            .iter()
            .chain(zillow_batch.gaps.iter())
            .cloned()
            .collect(),
        county: None,
    };

    if args.json {
        println!(
            "{}",
            report
                .to_json_pretty()
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
        for line in &zillow_batch.caches {
            eprintln!("cache: {}", cache_line(line));
        }
    } else {
        print_human(&report, &zillow_batch.caches);
    }

    let attempted = fred_batch.attempted + zillow_batch.attempted;
    let failed = fred_batch.failed + zillow_batch.failed;
    if report.points.is_empty() && attempted > 0 && failed == attempted {
        return Err(Error::MarketUnavailable(format!(
            "{failed} of {attempted} sources failed"
        )));
    }
    Ok(())
}

fn print_human(report: &MarketReport, caches: &[CacheLine]) {
    println!("ZIP {}", report.zip);
    println!();
    println!(
        "{:<7} {:<22} {:<18} {:<12} {:>14} {:>10}  Vintage",
        "Source", "Metric", "Geo", "Date", "Value", "YoY"
    );
    if report.points.is_empty() {
        println!("  no points");
    } else {
        for point in &report.points {
            println!(
                "{:<7} {:<22} {:<18} {:<12} {:>14} {:>10}  {}",
                point.source,
                point.metric,
                point.geo,
                point.date,
                format_value(point.value),
                format_yoy(point.yoy_pct),
                point.vintage.as_deref().unwrap_or("-")
            );
        }
    }

    println!();
    println!("Gaps:");
    if report.gaps.is_empty() {
        println!("  none");
    } else {
        for gap in &report.gaps {
            println!(
                "  - {} {} {}: {}",
                gap.source, gap.metric, gap.geo, gap.message
            );
        }
    }

    println!();
    println!("Cache:");
    if caches.is_empty() {
        println!("  none");
    } else {
        for line in caches {
            println!("  {}", cache_line(line));
        }
    }
}

fn cache_line(line: &CacheLine) -> String {
    let state = if line.from_cache {
        "cache hit"
    } else {
        "downloaded"
    };
    let modified = line.last_modified.as_deref().unwrap_or("-");
    let length = line
        .content_length
        .map(|value| value.to_string())
        .unwrap_or_else(|| "-".to_string());
    format!(
        "{state:<11} {:<16} last-modified {modified}  content-length {length}",
        line.file_name
    )
}

fn format_value(value: f64) -> String {
    if (value - value.round()).abs() < 0.005 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.2}")
    }
}

fn format_yoy(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:+.2}%"))
        .unwrap_or_else(|| "-".to_string())
}

#[cfg(test)]
mod tests {
    use listing_intel_core::{Error, MarketGap, MarketPoint};

    use super::*;

    fn point() -> MarketPoint {
        MarketPoint {
            source: "fred".to_string(),
            metric: "MORTGAGE30US".to_string(),
            geo: "US".to_string(),
            date: "2026-11-25".to_string(),
            value: 7.21,
            yoy_pct: Some(10.923),
            source_url: "https://fred.stlouisfed.org/graph/fredgraph.csv?id=MORTGAGE30US"
                .to_string(),
            retrieved_at: "2026-11-30".to_string(),
            vintage: None,
        }
    }

    #[test]
    fn report_json_has_exactly_the_contract_keys() {
        let report = MarketReport {
            zip: "00001".to_string(),
            points: vec![point()],
            gaps: vec![MarketGap {
                source: "zillow".to_string(),
                metric: "ZORI".to_string(),
                geo: "00001".to_string(),
                message: "no ZORI row for ZIP 00001".to_string(),
            }],
            county: None,
        };
        let value: serde_json::Value =
            serde_json::from_str(&report.to_json_pretty().unwrap()).unwrap();

        assert_eq!(value["zip"], "00001");
        assert_eq!(value["points"][0]["value"], 7.21);
        assert_eq!(value["points"][0]["vintage"], serde_json::Value::Null);
        assert_eq!(value["gaps"][0]["metric"], "ZORI");
        assert_eq!(value["county"], serde_json::Value::Null);
        assert_eq!(value.as_object().unwrap().len(), 4);
    }

    #[test]
    fn every_source_failure_is_the_network_exit_code() {
        let error = Error::MarketUnavailable("7 of 7 sources failed".to_string());

        assert_eq!(error.exit_code(), 3);
        assert!(error.to_string().contains("7 of 7"));
    }

    #[test]
    fn cache_line_reports_hit_and_both_headers() {
        let line = CacheLine {
            file_name: "Zip_zhvi_uc_sfrcondo_tier_0.33_0.67_sm_sa_month.csv".to_string(),
            path: std::path::PathBuf::from("/cache/zillow/Zip_zhvi.csv"),
            from_cache: true,
            last_modified: Some("Mon, 16 Nov 2026 16:54:31 GMT".to_string()),
            content_length: Some(124_869_546),
        };
        let rendered = cache_line(&line);

        assert!(rendered.contains("cache hit"));
        assert!(rendered.contains("last-modified Mon, 16 Nov 2026 16:54:31 GMT"));
        assert!(rendered.contains("content-length 124869546"));
    }

    #[test]
    fn value_and_yoy_formatting_are_readable() {
        assert_eq!(format_value(496_041.556), "496041.56");
        assert_eq!(format_value(7.21), "7.21");
        assert_eq!(format_yoy(Some(10.923)), "+10.92%");
        assert_eq!(format_yoy(Some(-2.5)), "-2.50%");
        assert_eq!(format_yoy(None), "-");
    }
}
