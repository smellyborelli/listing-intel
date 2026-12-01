use std::path::PathBuf;

pub mod build;
pub mod cards;
pub mod comps;
pub mod market;
pub mod offline;
pub mod rentals;
pub mod report;
pub mod town;

/// The VCGI fixture folder used by `--offline`.
pub(crate) fn fixtures_dir() -> PathBuf {
    std::env::var_os("LISTING_INTEL_FIXTURES")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("fixtures/vcgi"))
}
