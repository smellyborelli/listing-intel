//! Core library for listing-intel.

pub mod build;
pub mod comps;
pub mod error;
pub mod ocr;
pub mod offline;
pub mod rentals;
pub mod report;
pub mod sources;
pub mod town;
pub mod types;

pub use build::{
    BuildCosts, BuildSource, BuildStack, Component, Contingency, CostLine, CostRange, OptionalLine,
    OptionalSite, SiteItem, Tier, TierLine, TierTable, VALID_TIERS, Wages, build_stack,
    build_stack_with, load_build_costs,
};
pub use comps::active::load as load_active;
pub use comps::{
    ActiveCounts, ActiveReport, ActiveStats, CompsOptions, CompsReport, CompsSource, CompsStats,
    CsvSource, DateWindow, Gap, LoadedComps, analyze, is_active_status,
};
pub use error::{Error, Result};
pub use ocr::{extract_text, helper_path};
pub use offline::{
    Bucket, BucketCounts, OfflineChecklist, OfflineItem, OfflineReport, Portal,
    load_offline_checklist, offline_report,
};
pub use rentals::{
    LoadedRentals, RentalColumn, RentalCsvSource, RentalStats, RentalsOptions, RentalsReport,
    RentalsSource, analyze as analyze_rentals, parse_reader as parse_rentals_reader,
};
pub use report::{
    ASSESSOR_FILE, ASSESSOR_RECORD_SOURCE, BIDS_FILE, CERTIFICATE_OF_OCCUPANCY_FILE, CamaCard,
    DEED_FILE, GRAND_LIST_RECORD_SOURCE, MANIFEST_FILE, MissingRecord, PERMITS_FILE, PLANS_DIR,
    ParcelLinks, PreparedRecords, RECORDS_DIR, ROAD_CLASS_FILE, RecordCategory, RecordContext,
    RecordFacts, RecordRow, RecordSources, RecordStatus, RecordsReport, ReportData, ReportGap,
    ReportPaths, SITE_PLAN_FILE, SURVEY_FILE, SourceRow, TAX_BILL_FILE, TAX_WARRANT_FILE,
    TOWN_TEXT_DIR, TownText, UTILITIES_FILE, WELL_LOG_FILE, ZONING_FILE, collect_record_facts,
    collect_town_text, parse_assessor_text, parse_grand_list_text, parse_tax_rate_text,
    prepare_records, slug_from_address, supplied_canonical, zip_from_address,
};
pub use sources::doctor_full;
pub use sources::fema::{FloodReport, GeoPoint, fema_query_url, parse_flood_body};
pub use sources::fred::{FredHttp, FredTransport};
pub use sources::ptt::{
    FetchedArchive, PttHttp, PttLookup, PttTransport, canonical_zip_url, default_cache_dir,
    fetch_year, format_span, normalize_span, ptt_url, transfers_for_span,
};
pub use sources::vcgi::{
    DoctorCheck, HttpTransport, JsonResponse, Transport, VcgiClient, address_forms, doctor,
    normalize_address, town_hint,
};
pub use sources::zillow::{ZillowHttp, ZillowTransport};
pub use town::assessor::{AssessorCard, AssessorSale, parse_assessor_card};
pub use town::deed::{DeedReport, DeedRow, DeedStatus, parse_deed_paste};
pub use town::grand_list::{GrandListLink, GrandListLinks, GrandListMatch, GrandListRow};
pub use town::permits::{
    PermitFile, PermitFolder, PermitProject, PermitQuery, PermitReport, PermitStatus,
    parse_permit_page,
};
pub use town::tax::{TaxRates, annual_estimate, parse_rates};
pub use town::{
    DEED_SEARCH_URL, LAND_SURVEY_URL, PARCEL_VIEWER_URL, TownConfig, TownHttp, TownRecord,
    TownSource, TownSources, TownTransport, VGSI_SEARCH_URL, WWDOCS_SEARCH_URL,
    default_town_cache_dir, lookup_town, not_configured_gap, title_case_town, town_config,
    town_sources,
};
pub use types::{
    Comp, MarketGap, MarketPoint, MarketReport, Parcel, ParcelReport, RentalComp, SourceRef,
    Transfer,
};

/// Returns the crate version.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Today's date in `YYYY-MM-DD`, stamped on every fetched market figure.
pub fn retrieved_at_today() -> String {
    chrono::Utc::now().date_naive().to_string()
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_is_0_5_7() {
        assert_eq!(version(), "0.5.7");
    }
}
