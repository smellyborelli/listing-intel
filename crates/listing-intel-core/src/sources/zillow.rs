//! Zillow Research ZIP files: wide CSVs cached on disk.
//!
//! Each file is one row per ZIP and one column per month. The ZIP is read as a
//! string so a leading zero survives. The latest month with a value is the
//! reading; the month nearest twelve months earlier is the year-over-year base,
//! and only a month within 31 days of that target counts. A ZIP with no row is
//! a named gap, never a zero.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, NaiveDate};

use crate::error::{Error, Result};
use crate::types::{MarketGap, MarketPoint};

pub const ZILLOW_SOURCE: &str = "zillow";
pub const ZHVI_URL: &str = "https://files.zillowstatic.com/research/public_csvs/zhvi/Zip_zhvi_uc_sfrcondo_tier_0.33_0.67_sm_sa_month.csv";
pub const INVENTORY_URL: &str = "https://files.zillowstatic.com/research/public_csvs/invt_fs/Zip_invt_fs_uc_sfrcondo_sm_month.csv";
pub const MEDIAN_SALE_PRICE_URL: &str = "https://files.zillowstatic.com/research/public_csvs/median_sale_price/Zip_median_sale_price_uc_sfrcondo_sm_month.csv";
pub const ZORI_URL: &str =
    "https://files.zillowstatic.com/research/public_csvs/zori/Zip_zori_uc_sfrcondomfr_sm_month.csv";

/// One downloadable Zillow file and the metric it carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZillowFile {
    pub metric: &'static str,
    pub file_name: &'static str,
    pub url: &'static str,
}

pub const FILES: [ZillowFile; 4] = [
    ZillowFile {
        metric: "ZHVI",
        file_name: "Zip_zhvi_uc_sfrcondo_tier_0.33_0.67_sm_sa_month.csv",
        url: ZHVI_URL,
    },
    ZillowFile {
        metric: "for_sale_inventory",
        file_name: "Zip_invt_fs_uc_sfrcondo_sm_month.csv",
        url: INVENTORY_URL,
    },
    ZillowFile {
        metric: "median_sale_price",
        file_name: "Zip_median_sale_price_uc_sfrcondo_sm_month.csv",
        url: MEDIAN_SALE_PRICE_URL,
    },
    ZillowFile {
        metric: "ZORI",
        file_name: "Zip_zori_uc_sfrcondomfr_sm_month.csv",
        url: ZORI_URL,
    },
];

/// The default cache root: `$HOME/.cache/listing-intel/zillow`, or a temp path
/// when `HOME` is unavailable.
pub fn default_zillow_cache_dir() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".cache/listing-intel/zillow"),
        None => std::env::temp_dir().join("listing-intel/zillow"),
    }
}

/// The cache path for one file under a cache root.
pub fn cache_path(root: &Path, file: &ZillowFile) -> PathBuf {
    root.join(file.file_name)
}

/// Create the preferred cache directory, or fall back to the temp directory.
fn ensure_cache_dir(preferred: &Path) -> PathBuf {
    if std::fs::create_dir_all(preferred).is_ok() {
        return preferred.to_path_buf();
    }
    let fallback = std::env::temp_dir().join("listing-intel/zillow");
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

/// Trim, and left-pad a short all-digit ZIP to five characters, so `1` and
/// `00001` name the same row.
pub fn normalize_zip(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() < 5 && trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("{trimmed:0>5}")
    } else {
        trimmed.to_string()
    }
}

/// The latest reading in one ZIP row plus its year-over-year base.
#[derive(Debug, Clone, PartialEq)]
pub struct ZipSeries {
    pub date: String,
    pub value: f64,
    pub prior_date: Option<String>,
    pub prior_value: Option<f64>,
    pub yoy_pct: Option<f64>,
}

/// What the wide CSV held for the requested ZIP.
#[derive(Debug, Clone, PartialEq)]
pub enum ZipLookup {
    Found(ZipSeries),
    NoRow,
    NoValues,
}

/// The named gap for a missing ZIP, or `None` when the ZIP was found.
pub fn lookup_gap(file: &ZillowFile, zip: &str, lookup: &ZipLookup) -> Option<MarketGap> {
    let message = match lookup {
        ZipLookup::Found(_) => return None,
        ZipLookup::NoRow => format!("no {} row for ZIP {zip}", file.metric),
        ZipLookup::NoValues => format!("{} row for ZIP {zip} has no values", file.metric),
    };
    Some(MarketGap {
        source: ZILLOW_SOURCE.to_string(),
        metric: file.metric.to_string(),
        geo: zip.to_string(),
        message,
    })
}

/// Parse one wide Zillow CSV from a reader, stopping at the requested ZIP row.
pub fn parse_zip_series_reader<R: Read>(reader: R, zip: &str) -> Result<ZipLookup> {
    let mut parser = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(reader);

    let headers = parser
        .headers()
        .map_err(|error| Error::BadResponse {
            url: "zillow csv".to_string(),
            message: error.to_string(),
        })?
        .clone();
    let region_index = headers
        .iter()
        .position(|header| {
            header
                .trim_start_matches('\u{feff}')
                .eq_ignore_ascii_case("RegionName")
        })
        .ok_or_else(|| Error::BadResponse {
            url: "zillow csv".to_string(),
            message: "no RegionName column".to_string(),
        })?;

    let date_columns: Vec<(usize, NaiveDate)> = headers
        .iter()
        .enumerate()
        .filter_map(|(index, header)| {
            NaiveDate::parse_from_str(header.trim(), "%Y-%m-%d")
                .ok()
                .map(|date| (index, date))
        })
        .collect();
    if date_columns.is_empty() {
        return Err(Error::BadResponse {
            url: "zillow csv".to_string(),
            message: "no date columns".to_string(),
        });
    }

    let target = normalize_zip(zip);
    for record in parser.records() {
        let record = record.map_err(|error| Error::BadResponse {
            url: "zillow csv".to_string(),
            message: error.to_string(),
        })?;
        let Some(region) = record.get(region_index) else {
            continue;
        };
        if normalize_zip(region) != target {
            continue;
        }

        let mut values: Vec<(NaiveDate, f64)> = Vec::new();
        for (index, date) in &date_columns {
            if let Some(value) = record.get(*index).and_then(parse_value) {
                values.push((*date, value));
            }
        }
        if values.is_empty() {
            return Ok(ZipLookup::NoValues);
        }

        let (latest_date, latest_value) = values
            .iter()
            .copied()
            .max_by_key(|(date, _)| *date)
            .expect("values is not empty");
        let prior = crate::sources::nearest_year_ago(&values, latest_date);
        let yoy_pct = prior.and_then(|(_, prior_value)| percent_change(latest_value, prior_value));

        return Ok(ZipLookup::Found(ZipSeries {
            date: latest_date.to_string(),
            value: latest_value,
            prior_date: prior.map(|(date, _)| date.to_string()),
            prior_value: prior.map(|(_, value)| value),
            yoy_pct,
        }));
    }

    Ok(ZipLookup::NoRow)
}

/// Parse one wide Zillow CSV from a string.
pub fn parse_zip_series(csv_text: &str, zip: &str) -> Result<ZipLookup> {
    parse_zip_series_reader(csv_text.as_bytes(), zip)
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

/// The `Last-Modified` and `Content-Length` headers for one file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HeadInfo {
    pub status: u16,
    pub last_modified: Option<String>,
    pub content_length: Option<u64>,
}

/// Minimal HTTP surface so tests can stay offline.
pub trait ZillowTransport {
    fn head(&self, url: &str) -> Result<HeadInfo>;
    fn download(&self, url: &str, path: &Path) -> Result<()>;
}

/// Blocking HTTP transport for the Zillow files.
pub struct ZillowHttp {
    client: reqwest::blocking::Client,
}

impl ZillowHttp {
    pub fn new() -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(concat!("listing-intel/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(600))
            .build()
            .map_err(Error::Client)?;
        Ok(Self { client })
    }
}

impl ZillowTransport for ZillowHttp {
    fn head(&self, url: &str) -> Result<HeadInfo> {
        let response = self
            .client
            .head(url)
            .send()
            .map_err(|source| Error::Network {
                url: url.to_string(),
                source,
            })?;
        let status = response.status().as_u16();
        if status >= 400 {
            return Err(Error::Http {
                status,
                url: url.to_string(),
            });
        }
        let last_modified = response
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let content_length = response
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse().ok());
        Ok(HeadInfo {
            status,
            last_modified,
            content_length,
        })
    }

    fn download(&self, url: &str, path: &Path) -> Result<()> {
        let mut response = self
            .client
            .get(url)
            .send()
            .map_err(|source| Error::Network {
                url: url.to_string(),
                source,
            })?;
        let status = response.status().as_u16();
        if status >= 400 {
            return Err(Error::Http {
                status,
                url: url.to_string(),
            });
        }

        let partial = path.with_extension("part");
        let result = (|| -> Result<()> {
            let mut file = File::create(&partial)?;
            std::io::copy(&mut response, &mut file)?;
            file.sync_all()?;
            std::fs::rename(&partial, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        result
    }
}

/// One cache file's state and source metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheLine {
    pub file_name: String,
    pub path: PathBuf,
    pub from_cache: bool,
    pub last_modified: Option<String>,
    pub content_length: Option<u64>,
}

/// Every Zillow point plus gaps and cache lines for the four files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZillowBatch {
    pub points: Vec<MarketPoint>,
    pub gaps: Vec<MarketGap>,
    pub caches: Vec<CacheLine>,
    pub attempted: usize,
    pub failed: usize,
}

/// Read the four files from the cache, downloading any that are absent or when
/// `refresh` is set. One failed file does not stop the others.
pub fn fetch_all<T: ZillowTransport>(
    transport: &T,
    zip: &str,
    cache_dir: &Path,
    refresh: bool,
    retrieved_at: &str,
) -> ZillowBatch {
    let root = ensure_cache_dir(cache_dir);
    let mut batch = ZillowBatch::default();

    for file in FILES {
        batch.attempted += 1;
        let path = cache_path(&root, &file);
        let existed = path.is_file();
        let mut from_cache = existed && !refresh;
        let head = transport.head(file.url).ok();
        let last_modified = head.as_ref().and_then(|info| info.last_modified.clone());
        let content_length = head.as_ref().and_then(|info| info.content_length);

        if refresh || !existed {
            match transport.download(file.url, &path) {
                Ok(()) => from_cache = false,
                Err(_) if existed => {
                    // A refresh that cannot reach the network still has the old file.
                    from_cache = true;
                }
                Err(error) => {
                    batch.failed += 1;
                    batch.gaps.push(MarketGap {
                        source: ZILLOW_SOURCE.to_string(),
                        metric: file.metric.to_string(),
                        geo: zip.to_string(),
                        message: error.to_string(),
                    });
                    batch.caches.push(CacheLine {
                        file_name: file.file_name.to_string(),
                        path,
                        from_cache: false,
                        last_modified,
                        content_length,
                    });
                    continue;
                }
            }
        }

        let lookup = File::open(&path)
            .map_err(Error::Io)
            .and_then(|handle| parse_zip_series_reader(BufReader::new(handle), zip));
        match lookup {
            Ok(ZipLookup::Found(series)) => {
                batch.points.push(MarketPoint {
                    source: ZILLOW_SOURCE.to_string(),
                    metric: file.metric.to_string(),
                    geo: normalize_zip(zip),
                    date: series.date,
                    value: series.value,
                    yoy_pct: series.yoy_pct,
                    source_url: file.url.to_string(),
                    retrieved_at: retrieved_at.to_string(),
                    vintage: last_modified.as_deref().and_then(vintage_date),
                });
            }
            Ok(missing) => {
                if let Some(gap) = lookup_gap(&file, zip, &missing) {
                    batch.gaps.push(gap);
                }
            }
            Err(error) => {
                batch.failed += 1;
                batch.gaps.push(MarketGap {
                    source: ZILLOW_SOURCE.to_string(),
                    metric: file.metric.to_string(),
                    geo: zip.to_string(),
                    message: error.to_string(),
                });
            }
        }

        batch.caches.push(CacheLine {
            file_name: file.file_name.to_string(),
            path,
            from_cache,
            last_modified,
            content_length,
        });
    }

    batch
}

/// Normalize a `Last-Modified` header to a `YYYY-MM-DD` date.
pub fn vintage_date(raw: &str) -> Option<String> {
    if let Ok(datetime) = DateTime::parse_from_rfc2822(raw) {
        return Some(datetime.date_naive().to_string());
    }
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
        .ok()
        .map(|date| date.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> &'static str {
        include_str!("../../../../fixtures/market/zillow_zhvi.csv")
    }

    fn found(csv: &str, zip: &str) -> ZipSeries {
        match parse_zip_series(csv, zip).unwrap() {
            ZipLookup::Found(series) => series,
            other => panic!("expected a found row, got {other:?}"),
        }
    }

    fn close(left: f64, right: f64) -> bool {
        (left - right).abs() < 1e-9
    }

    #[test]
    fn leading_zero_zip_matches_its_row() {
        let series = found(fixture(), "00001");
        assert_eq!(series.value, 551_250.0);

        let short = found(fixture(), "1");
        assert_eq!(short, series);
    }

    #[test]
    fn last_non_empty_column_wins_over_a_trailing_blank() {
        let csv = "RegionName,2025-10-31,2026-09-30,2026-10-31,2026-11-30\n\
            00001,500000.0,525000.0,551250.0,\n";
        let series = found(csv, "00001");

        assert_eq!(series.date, "2026-10-31");
        assert_eq!(series.value, 551_250.0);
    }

    #[test]
    fn yoy_uses_the_value_about_twelve_months_earlier() {
        let series = found(fixture(), "00001");

        assert_eq!(series.date, "2026-10-31");
        assert_eq!(series.value, 551_250.0);
        assert_eq!(series.prior_date.as_deref(), Some("2025-10-31"));
        assert_eq!(series.prior_value, Some(500_000.0));
        assert!(series.yoy_pct.is_some_and(|value| close(value, 10.25)));
    }

    #[test]
    fn the_nearest_month_wins_even_when_it_is_after_the_target() {
        // Target is 2025-11-25; the 2025-11-26 column is one day late.
        let csv = "RegionName,2025-11-20,2025-11-26,2026-11-25\n\
            00001,610000.0,623000.0,721000.0\n";
        let series = found(csv, "00001");

        assert_eq!(series.date, "2026-11-25");
        assert_eq!(series.prior_date.as_deref(), Some("2025-11-26"));
        assert_eq!(series.prior_value, Some(623_000.0));
        assert!(
            series
                .yoy_pct
                .is_some_and(|value| close(value, 15.730_337_078_651_672)),
            "got {:?}",
            series.yoy_pct
        );
    }

    #[test]
    fn a_month_more_than_a_month_off_the_target_leaves_yoy_empty() {
        let csv = "RegionName,2025-10-20,2026-11-25\n00001,500000.0,551250.0\n";
        let series = found(csv, "00001");

        assert_eq!(series.date, "2026-11-25");
        assert_eq!(series.prior_date, None);
        assert_eq!(series.yoy_pct, None);
    }

    #[test]
    fn missing_zip_is_a_named_gap_not_a_zero() {
        let lookup = parse_zip_series(fixture(), "00000").unwrap();
        assert_eq!(lookup, ZipLookup::NoRow);

        let gap = lookup_gap(&FILES[0], "00000", &lookup).expect("gap");
        assert_eq!(gap.source, "zillow");
        assert_eq!(gap.metric, "ZHVI");
        assert_eq!(gap.geo, "00000");
        assert!(gap.message.contains("no ZHVI row"));
    }

    #[test]
    fn a_row_with_every_month_blank_is_not_zero() {
        let csv = "RegionName,2025-10-31,2026-10-31\n00001,,\n";
        assert_eq!(parse_zip_series(csv, "00001").unwrap(), ZipLookup::NoValues);
    }

    #[test]
    fn cache_filename_and_path_are_stable() {
        assert_eq!(
            FILES[0].file_name,
            "Zip_zhvi_uc_sfrcondo_tier_0.33_0.67_sm_sa_month.csv"
        );
        assert_eq!(
            cache_path(Path::new("/cache/zillow"), &FILES[0]),
            PathBuf::from("/cache/zillow/Zip_zhvi_uc_sfrcondo_tier_0.33_0.67_sm_sa_month.csv")
        );
    }

    #[test]
    fn short_numeric_zip_is_padded_to_five() {
        assert_eq!(normalize_zip("1"), "00001");
        assert_eq!(normalize_zip("0001"), "00001");
        assert_eq!(normalize_zip(" 00001 "), "00001");
        assert_eq!(normalize_zip("Testville"), "Testville");
    }

    #[test]
    fn last_modified_header_becomes_a_date() {
        assert_eq!(
            vintage_date("Mon, 16 Nov 2026 16:54:31 GMT").as_deref(),
            Some("2026-11-16")
        );
        assert_eq!(vintage_date("2026-11-16").as_deref(), Some("2026-11-16"));
        assert_eq!(vintage_date("not a date"), None);
    }
}
