//! Saved records: copy every file a person saved and index it.
//!
//! The restricted hosts are never fetched here. A person saves the assessor
//! card, the WWDocs project page, plan PDFs, the deed index, and the town
//! documents; this module copies those files into the pack and writes the
//! manifest.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

use super::ReportGap;
use super::links::ParcelLinks;

/// Destination of the copied assessor card, relative to the pack directory.
pub const ASSESSOR_FILE: &str = "records/assessor/assessor-card.pdf";
/// Destination of the copied WWDocs project page, relative to the pack.
pub const PERMITS_FILE: &str = "records/permits/wwdocs-project.pdf";
/// Folder for copied plan PDFs, relative to the pack.
pub const PLANS_DIR: &str = "records/permits/plans";
/// Destination of the copied RECORDhub index, relative to the pack.
pub const DEED_FILE: &str = "records/deed/deed-index.pdf";
/// The manifest, relative to the pack.
pub const MANIFEST_FILE: &str = "records/manifest.csv";
/// The records folder, relative to the pack.
pub const RECORDS_DIR: &str = "records";

/// Canonical town records.
pub const TAX_BILL_FILE: &str = "records/town/tax-bill.pdf";
pub const TAX_WARRANT_FILE: &str = "records/town/tax-warrant.pdf";
pub const ZONING_FILE: &str = "records/town/zoning.pdf";
pub const CERTIFICATE_OF_OCCUPANCY_FILE: &str = "records/town/certificate-of-occupancy.pdf";
pub const ROAD_CLASS_FILE: &str = "records/town/road-class.pdf";
pub const UTILITIES_FILE: &str = "records/town/utilities.pdf";
/// Canonical site records.
pub const SURVEY_FILE: &str = "records/site/survey.pdf";
pub const SITE_PLAN_FILE: &str = "records/site/site-plan.pdf";
/// Canonical construction record.
pub const BIDS_FILE: &str = "records/construction/bids.pdf";
/// The well log is indexed when saved but is not a required slot.
pub const WELL_LOG_FILE: &str = "records/town/well-log.pdf";
/// The optional town grand list. A saved file adds a present row.
pub const GRAND_LIST_FILE: &str = "records/town/grand-list.pdf";
/// The optional town tax rate schedule. A saved file adds a present row.
pub const TAX_RATES_FILE: &str = "records/town/tax-rates.pdf";

/// The record categories, in report and manifest order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordCategory {
    Assessor,
    Permits,
    Deed,
    Town,
    Site,
    Construction,
    Market,
    Other,
}

impl RecordCategory {
    pub const ALL: [Self; 8] = [
        Self::Assessor,
        Self::Permits,
        Self::Deed,
        Self::Town,
        Self::Site,
        Self::Construction,
        Self::Market,
        Self::Other,
    ];

    /// Folder name under `records/`, and the manifest category value.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Assessor => "assessor",
            Self::Permits => "permits",
            Self::Deed => "deed",
            Self::Town => "town",
            Self::Site => "site",
            Self::Construction => "construction",
            Self::Market => "market",
            Self::Other => "other",
        }
    }

    /// Display label for the report table and the missing list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Assessor => "Assessor",
            Self::Permits => "Permits",
            Self::Deed => "Deed",
            Self::Town => "Town",
            Self::Site => "Site",
            Self::Construction => "Construction",
            Self::Market => "Market",
            Self::Other => "Other",
        }
    }

    /// Source label for files copied out of a category folder.
    pub fn source_label(self) -> &'static str {
        match self {
            Self::Assessor => "VGSI",
            Self::Permits => "WWDocs",
            Self::Deed => "RECORDhub / town clerk",
            Self::Town => "town clerk",
            Self::Site => "surveyor / town",
            Self::Construction => "builder",
            Self::Market => "agent",
            Self::Other => "saved record",
        }
    }

    /// Map a top-level folder name to a category. The match is case-insensitive.
    pub fn from_folder(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "assessor" => Some(Self::Assessor),
            "permits" => Some(Self::Permits),
            "deed" => Some(Self::Deed),
            "town" => Some(Self::Town),
            "site" => Some(Self::Site),
            "construction" => Some(Self::Construction),
            "market" => Some(Self::Market),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Whether a record file landed in the pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordStatus {
    Present,
    Missing,
}

impl RecordStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Present => "present",
            Self::Missing => "missing",
        }
    }
}

/// One filename test in the classifier.
#[derive(Debug, Clone, Copy)]
enum NamePattern {
    /// The normalized name contains this string.
    Contains(&'static str),
    /// The normalized name starts with this string.
    StartsWith(&'static str),
    /// One token of the normalized name equals this string.
    Token(&'static str),
    /// The file stem is exactly this, with the case and every separator
    /// ignored.
    StemEquals(&'static str),
    /// A book and page label, for example `book142_pg18`.
    BookPage,
}

/// One row of the filename classifier.
#[derive(Debug, Clone, Copy)]
struct ClassRule {
    category: RecordCategory,
    /// The canonical record name, and the file stem when renamed.
    record: &'static str,
    /// The human label in the report table.
    label: &'static str,
    patterns: &'static [NamePattern],
}

/// Filename patterns. The first match wins. The match ignores case, spaces,
/// and underscores.
const CLASSIFY: &[ClassRule] = &[
    ClassRule {
        category: RecordCategory::Town,
        record: "grand-list",
        label: "Grand list",
        patterns: &[
            NamePattern::Contains("grandlist"),
            NamePattern::Contains("grand-list"),
            NamePattern::Token("gl"),
        ],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "tax-rates",
        label: "Tax rates",
        patterns: &[
            NamePattern::Contains("taxrate"),
            NamePattern::Contains("tax-rate"),
            NamePattern::StartsWith("rate"),
        ],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "tax-warrant",
        label: "Tax warrant",
        patterns: &[
            NamePattern::Contains("warrant"),
            NamePattern::Contains("delinq"),
            NamePattern::BookPage,
        ],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "tax-bill",
        label: "Tax bill",
        patterns: &[
            NamePattern::Contains("taxbill"),
            NamePattern::Contains("tax-bill"),
            NamePattern::Token("bill"),
        ],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "zoning",
        label: "Zoning",
        patterns: &[NamePattern::Contains("zoning")],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "certificate-of-occupancy",
        label: "Certificate of occupancy",
        patterns: &[
            NamePattern::Contains("certificateofoccupancy"),
            NamePattern::Contains("certificate-occupancy"),
            NamePattern::Token("co"),
        ],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "road-class",
        label: "Road class",
        patterns: &[NamePattern::Contains("road")],
    },
    ClassRule {
        category: RecordCategory::Town,
        record: "utilities",
        label: "Utilities",
        patterns: &[
            NamePattern::Contains("utility"),
            NamePattern::Contains("utilities"),
            NamePattern::Contains("water"),
            NamePattern::Contains("sewer"),
        ],
    },
    ClassRule {
        category: RecordCategory::Site,
        record: "survey",
        label: "Survey",
        patterns: &[
            NamePattern::Contains("survey"),
            NamePattern::Contains("plat"),
        ],
    },
    ClassRule {
        category: RecordCategory::Site,
        record: "site-plan",
        label: "Site plan",
        patterns: &[
            NamePattern::Contains("siteplan"),
            NamePattern::Contains("site-plan"),
            NamePattern::Contains("plotplan"),
            NamePattern::Contains("plot-plan"),
            NamePattern::Contains("topo"),
            NamePattern::Contains("overlay"),
        ],
    },
    ClassRule {
        category: RecordCategory::Deed,
        record: "deed-index",
        label: "Deed index",
        patterns: &[
            NamePattern::Contains("deed"),
            NamePattern::Contains("recordhub"),
        ],
    },
    ClassRule {
        category: RecordCategory::Permits,
        record: "wwdocs-project",
        label: "WWDocs project",
        patterns: &[NamePattern::StemEquals("wwdocs-project")],
    },
    ClassRule {
        category: RecordCategory::Permits,
        record: "plans",
        label: "Plans",
        patterns: &[
            NamePattern::Contains("ww-"),
            NamePattern::Contains("permit"),
            NamePattern::Token("plan"),
        ],
    },
    ClassRule {
        category: RecordCategory::Assessor,
        record: "assessor-card",
        label: "Assessor card",
        patterns: &[
            NamePattern::Contains("assessor"),
            NamePattern::Contains("propertycard"),
            NamePattern::Contains("property-card"),
            NamePattern::Contains("vgsi"),
            NamePattern::Token("card"),
        ],
    },
    ClassRule {
        category: RecordCategory::Construction,
        record: "bids",
        label: "Bids",
        patterns: &[
            NamePattern::Contains("bid"),
            NamePattern::Contains("quote"),
            NamePattern::Contains("contractor"),
            NamePattern::Contains("buildcost"),
            NamePattern::Contains("build-cost"),
            NamePattern::Contains("builder"),
        ],
    },
    ClassRule {
        category: RecordCategory::Market,
        record: "rentals",
        label: "Rentals",
        patterns: &[NamePattern::Contains("rent")],
    },
    ClassRule {
        category: RecordCategory::Market,
        record: "comps",
        label: "Comps",
        patterns: &[NamePattern::Contains("comp"), NamePattern::Contains("mls")],
    },
];

/// Normalize a filename for the classifier. Remove the case, spaces, and
/// underscores. Keep the hyphens and dots.
fn normalize_name(name: &str) -> String {
    name.chars()
        .filter(|character| *character != ' ' && *character != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Match a filename to the first classifier row.
fn classify_name(name: &str) -> Option<&'static ClassRule> {
    let normalized = normalize_name(name);
    let stem = stem_key(name);
    CLASSIFY.iter().find(|rule| {
        rule.patterns
            .iter()
            .any(|pattern| matches_pattern(&normalized, &stem, *pattern))
    })
}

/// The file stem with the case and every separator removed.
fn stem_key(name: &str) -> String {
    record_stem(name)
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn matches_pattern(normalized: &str, stem: &str, pattern: NamePattern) -> bool {
    match pattern {
        NamePattern::Contains(value) => normalized.contains(&normalize_name(value)),
        NamePattern::StartsWith(value) => normalized.starts_with(&normalize_name(value)),
        NamePattern::Token(value) => token_present(normalized, &normalize_name(value)),
        NamePattern::StemEquals(value) => stem == stem_key(value),
        NamePattern::BookPage => matches_book_page(normalized),
    }
}

fn token_present(normalized: &str, token: &str) -> bool {
    normalized
        .split(|character: char| !character.is_ascii_alphanumeric())
        .any(|part| part == token)
}

/// `book142_pg18` and `book100_page2` name a warrant page.
fn matches_book_page(normalized: &str) -> bool {
    let Some(rest) = normalized.strip_prefix("book") else {
        return false;
    };
    let digits = rest
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .count();
    let after = &rest[digits..];
    if digits > 0 && (after.contains("pg") || after.contains("page")) {
        return true;
    }
    after.contains("page")
}

fn record_stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "record".to_string())
}

fn record_extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// File types that the text helper reads.
fn is_text_extension(name: &str) -> bool {
    matches!(
        record_extension(name).to_ascii_lowercase().as_str(),
        "pdf" | "jpg" | "jpeg" | "png" | "tif" | "tiff" | "heic"
    )
}

/// A path-safe text stem: lowercase, with each run of other characters turned
/// into one `-`.
fn text_slug(name: &str) -> String {
    let stem = record_stem(name).to_lowercase();
    let mut slug = String::new();
    let mut separator = false;
    for character in stem.chars() {
        if character.is_alphanumeric() {
            if separator && !slug.is_empty() {
                slug.push('-');
            }
            separator = false;
            slug.push(character);
        } else {
            separator = true;
        }
    }
    if slug.is_empty() {
        "record".to_string()
    } else {
        slug
    }
}

/// One manifest row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordRow {
    pub category: RecordCategory,
    /// The file stem for a saved file, or the canonical slot name.
    pub record: String,
    /// The label shown in the report table.
    pub display: String,
    /// Relative to the pack directory. Empty when the file is missing.
    pub file: String,
    pub source: String,
    pub url: String,
    pub retrieved_at: String,
    pub status: RecordStatus,
}

/// One expected record that was not supplied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingRecord {
    pub category: RecordCategory,
    /// Canonical record name, for example `tax-bill`.
    pub record: String,
    /// Human label, for example `Tax bill`.
    pub display: String,
    /// Save instruction, for example `save as records/town/tax-bill.pdf`.
    pub instruction: String,
}

/// The manifest and the missing list for one pack.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordsReport {
    pub rows: Vec<RecordRow>,
    pub missing: Vec<MissingRecord>,
    /// True when `--plans-dir` was supplied.
    pub plans_dir_supplied: bool,
}

impl RecordsReport {
    pub fn present_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.status == RecordStatus::Present)
            .count()
    }

    pub fn missing_count(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| row.status == RecordStatus::Missing)
            .count()
    }

    /// Render `records/manifest.csv`.
    pub fn manifest_csv_string(&self) -> Result<String> {
        let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
        writer
            .write_record([
                "category",
                "record",
                "file",
                "source",
                "url",
                "retrieved_at",
                "status",
            ])
            .map_err(csv_error)?;
        for row in &self.rows {
            writer
                .write_record([
                    row.category.folder(),
                    row.record.as_str(),
                    row.file.as_str(),
                    row.source.as_str(),
                    row.url.as_str(),
                    row.retrieved_at.as_str(),
                    row.status.label(),
                ])
                .map_err(csv_error)?;
        }
        let bytes = writer
            .into_inner()
            .map_err(|error| Error::Io(error.into_error()))?;
        String::from_utf8(bytes).map_err(|error| Error::BadInput(error.to_string()))
    }
}

/// One canonical record the pack checks for.
#[derive(Debug, Clone, Copy)]
struct CanonicalSlot {
    category: RecordCategory,
    /// Human label for the report table and the missing list.
    display: &'static str,
    /// Canonical record name, the manifest name, and the file stem when saved.
    stem: &'static str,
    /// Destination path, relative to the pack.
    file: &'static str,
    /// Source label.
    source: &'static str,
    /// Save instruction.
    instruction: &'static str,
}

const CANONICAL_SLOTS: [CanonicalSlot; 13] = [
    CanonicalSlot {
        category: RecordCategory::Assessor,
        display: "Assessor card",
        stem: "assessor-card",
        file: ASSESSOR_FILE,
        source: "VGSI",
        instruction: "save as records/assessor/assessor-card.pdf and pass --assessor-pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Permits,
        display: "WWDocs project",
        stem: "wwdocs-project",
        file: PERMITS_FILE,
        source: "WWDocs",
        instruction: "save as records/permits/wwdocs-project.pdf and pass --permits-pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Permits,
        display: "Plans",
        stem: "plans",
        file: PLANS_DIR,
        source: "WWDocs",
        instruction: "save as records/permits/plans/ and pass --plans-dir",
    },
    CanonicalSlot {
        category: RecordCategory::Deed,
        display: "Deed index",
        stem: "deed-index",
        file: DEED_FILE,
        source: "RECORDhub / town clerk",
        instruction: "save as records/deed/deed-index.pdf and pass --deed-pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Town,
        display: "Tax bill",
        stem: "tax-bill",
        file: TAX_BILL_FILE,
        source: "town clerk",
        instruction: "save as records/town/tax-bill.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Town,
        display: "Tax warrant",
        stem: "tax-warrant",
        file: TAX_WARRANT_FILE,
        source: "town clerk",
        instruction: "save as records/town/tax-warrant.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Town,
        display: "Zoning",
        stem: "zoning",
        file: ZONING_FILE,
        source: "town zoning office",
        instruction: "save as records/town/zoning.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Town,
        display: "Certificate of occupancy",
        stem: "certificate-of-occupancy",
        file: CERTIFICATE_OF_OCCUPANCY_FILE,
        source: "town zoning office",
        instruction: "save as records/town/certificate-of-occupancy.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Town,
        display: "Road class",
        stem: "road-class",
        file: ROAD_CLASS_FILE,
        source: "town highway map",
        instruction: "save as records/town/road-class.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Town,
        display: "Utilities",
        stem: "utilities",
        file: UTILITIES_FILE,
        source: "utility / town water-sewer",
        instruction: "save as records/town/utilities.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Site,
        display: "Survey",
        stem: "survey",
        file: SURVEY_FILE,
        source: "licensed surveyor / town clerk",
        instruction: "save as records/site/survey.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Site,
        display: "Site plan",
        stem: "site-plan",
        file: SITE_PLAN_FILE,
        source: "town planning / seller",
        instruction: "save as records/site/site-plan.pdf",
    },
    CanonicalSlot {
        category: RecordCategory::Construction,
        display: "Bids",
        stem: "bids",
        file: BIDS_FILE,
        source: "builder",
        instruction: "save as records/construction/bids.pdf",
    },
];

/// The canonical files that are present in the pack. The well log is included
/// when saved, although it is not a required slot.
pub fn supplied_canonical(out_dir: &Path) -> BTreeSet<String> {
    let mut supplied = BTreeSet::new();
    for slot in CANONICAL_SLOTS {
        if canonical_present(out_dir, &slot) {
            supplied.insert(slot.file.to_string());
        }
    }
    if out_dir.join(WELL_LOG_FILE).is_file() {
        supplied.insert(WELL_LOG_FILE.to_string());
    }
    supplied
}

fn canonical_present(out_dir: &Path, slot: &CanonicalSlot) -> bool {
    let path = out_dir.join(slot.file);
    if path.is_file() {
        return true;
    }
    // A canonical record with more than one document keeps its original names
    // in a folder named for the record.
    let folder = if slot.file == PLANS_DIR {
        path
    } else {
        path.with_extension("")
    };
    dir_has_file(&folder)
}

fn dir_has_file(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.into_iter().any(|entry| {
        entry
            .ok()
            .and_then(|entry| entry.file_type().ok())
            .is_some_and(|kind| kind.is_file())
    })
}

/// The files a person saved, as given on the command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordSources {
    pub assessor_pdf: Option<PathBuf>,
    pub permits_pdf: Option<PathBuf>,
    pub plans_dir: Option<PathBuf>,
    pub deed_pdf: Option<PathBuf>,
    pub records_dir: Option<PathBuf>,
    /// Skip text extraction for saved PDFs and images.
    pub no_ocr: bool,
}

/// Everything the manifest needs besides the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordContext {
    pub generated_at: String,
    pub links: ParcelLinks,
    /// Approved-plan documents listed by the saved WWDocs report.
    pub permit_plan_documents: usize,
}

/// The prepared manifest plus any named gaps from copying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedRecords {
    pub report: RecordsReport,
    pub gaps: Vec<ReportGap>,
}

/// How the records import handles text extraction for this run.
#[derive(Debug, Clone)]
enum OcrMode {
    /// `--no-ocr` was given.
    Disabled,
    /// No helper was found. Name one gap when the first file needs text.
    Missing,
    /// The helper to run.
    Ready(PathBuf),
}

/// Copy the supplied records into `out_dir` and build the manifest rows.
pub fn prepare_records(
    out_dir: &Path,
    sources: &RecordSources,
    context: &RecordContext,
) -> Result<PreparedRecords> {
    let mode = if sources.no_ocr {
        OcrMode::Disabled
    } else {
        match crate::ocr::helper_path() {
            Some(helper) => OcrMode::Ready(helper),
            None => OcrMode::Missing,
        }
    };
    prepare_records_with(out_dir, sources, context, mode)
}

fn prepare_records_with(
    out_dir: &Path,
    sources: &RecordSources,
    context: &RecordContext,
    ocr: OcrMode,
) -> Result<PreparedRecords> {
    let records_dir = out_dir.join(RECORDS_DIR);
    fs::create_dir_all(&records_dir)?;

    let mut builder = RecordBuilder {
        out_dir,
        retrieved_at: &context.generated_at,
        links: &context.links,
        ocr,
        text_paths: BTreeSet::new(),
        ocr_gap_emitted: false,
        rows: Vec::new(),
        missing: Vec::new(),
        gaps: Vec::new(),
    };

    builder.copy_flag(
        &sources.assessor_pdf,
        &CANONICAL_SLOTS[0],
        context
            .links
            .assessor_url
            .as_deref()
            .or(context.links.vgsi_url.as_deref())
            .unwrap_or_default(),
    );
    builder.copy_flag(
        &sources.permits_pdf,
        &CANONICAL_SLOTS[1],
        &context.links.wwdocs_url,
    );
    builder.copy_flag(
        &sources.deed_pdf,
        &CANONICAL_SLOTS[3],
        context
            .links
            .land_records_url
            .as_deref()
            .or(context.links.deed_url.as_deref())
            .unwrap_or_default(),
    );

    let plans_supplied = sources.plans_dir.is_some();
    if let Some(dir) = &sources.plans_dir {
        builder.copy_plans(dir);
    }
    if let Some(dir) = &sources.records_dir {
        builder.copy_records_dir(dir);
    }

    for slot in &CANONICAL_SLOTS {
        if slot.file == PLANS_DIR && context.permit_plan_documents == 0 {
            continue;
        }
        if canonical_present(out_dir, slot) {
            continue;
        }
        let url = slot_url(slot, &context.links);
        builder.missing_slot(slot, url);
    }

    builder.rows.sort_by(|left, right| {
        left.category
            .cmp(&right.category)
            .then_with(|| left.record.cmp(&right.record))
            .then_with(|| left.file.cmp(&right.file))
    });

    Ok(PreparedRecords {
        report: RecordsReport {
            rows: builder.rows,
            missing: builder.missing,
            plans_dir_supplied: plans_supplied,
        },
        gaps: builder.gaps,
    })
}

fn slot_url<'a>(slot: &CanonicalSlot, links: &'a ParcelLinks) -> &'a str {
    match slot.category {
        RecordCategory::Assessor => links
            .assessor_url
            .as_deref()
            .or(links.vgsi_url.as_deref())
            .unwrap_or_default(),
        RecordCategory::Permits => &links.wwdocs_url,
        RecordCategory::Deed => links
            .land_records_url
            .as_deref()
            .or(links.deed_url.as_deref())
            .unwrap_or_default(),
        _ => "",
    }
}

/// The row source for the assessor and deed slots. A registry town names its
/// own office; the built-in VGSI and RECORDhub / town clerk labels stay the
/// defaults.
fn slot_source_label(slot: &CanonicalSlot, links: &ParcelLinks) -> String {
    match slot.category {
        RecordCategory::Assessor => links
            .assessor_label
            .clone()
            .unwrap_or_else(|| slot.source.to_string()),
        RecordCategory::Deed => links
            .land_records_label
            .clone()
            .unwrap_or_else(|| slot.source.to_string()),
        _ => slot.source.to_string(),
    }
}

struct RecordBuilder<'a> {
    out_dir: &'a Path,
    retrieved_at: &'a str,
    links: &'a ParcelLinks,
    ocr: OcrMode,
    /// Text paths already written for this pack.
    text_paths: BTreeSet<String>,
    /// True after the missing-helper gap was added once.
    ocr_gap_emitted: bool,
    rows: Vec<RecordRow>,
    missing: Vec<MissingRecord>,
    gaps: Vec<ReportGap>,
}

impl RecordBuilder<'_> {
    /// Copy one file that a flag points at to its canonical destination.
    fn copy_flag(&mut self, source: &Option<PathBuf>, slot: &CanonicalSlot, url: &str) {
        let Some(path) = source else {
            return;
        };
        let dest = self.out_dir.join(slot.file);
        if let Some(parent) = dest.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            self.gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!(
                    "Could not create the records folder for {}: {error}",
                    slot.display
                ),
            });
            return;
        }
        match fs::copy(path, &dest) {
            Ok(_) => {
                let source = slot_source_label(slot, self.links);
                self.rows.push(RecordRow {
                    category: slot.category,
                    record: slot.stem.to_string(),
                    display: slot.display.to_string(),
                    file: slot.file.to_string(),
                    source,
                    url: url.to_string(),
                    retrieved_at: self.retrieved_at.to_string(),
                    status: RecordStatus::Present,
                });
                self.extract_text_for(&dest, &file_label(path), slot.category, slot.display);
            }
            Err(error) => self.gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!(
                    "Could not copy {} from {}: {error}",
                    slot.display,
                    file_label(path)
                ),
            }),
        }
    }

    fn missing_slot(&mut self, slot: &CanonicalSlot, url: &str) {
        let source = slot_source_label(slot, self.links);
        self.rows.push(RecordRow {
            category: slot.category,
            record: slot.stem.to_string(),
            display: slot.display.to_string(),
            file: String::new(),
            source,
            url: url.to_string(),
            retrieved_at: self.retrieved_at.to_string(),
            status: RecordStatus::Missing,
        });
        self.missing.push(MissingRecord {
            category: slot.category,
            record: slot.stem.to_string(),
            display: slot.display.to_string(),
            instruction: slot.instruction.to_string(),
        });
    }

    /// Copy every regular file with a `.pdf` extension. Return how many copied.
    fn copy_plans(&mut self, dir: &Path) -> usize {
        if let Err(error) = fs::create_dir_all(self.out_dir.join(PLANS_DIR)) {
            self.gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Could not create the plans folder: {error}"),
            });
            return 0;
        }
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) => {
                self.gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!("Could not read the plans folder: {error}"),
                });
                return 0;
            }
        };

        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => match entry.file_type() {
                    Ok(kind) if kind.is_symlink() => self.gaps.push(ReportGap {
                        section: "Records".to_string(),
                        message: format!(
                            "Skipped {} in the plans folder: symlink.",
                            entry.file_name().to_string_lossy()
                        ),
                    }),
                    Ok(kind) if kind.is_file() => paths.push(entry.path()),
                    Ok(_) => {}
                    Err(error) => self.gaps.push(ReportGap {
                        section: "Records".to_string(),
                        message: format!(
                            "Could not read {} in the plans folder: {error}",
                            entry.file_name().to_string_lossy()
                        ),
                    }),
                },
                Err(error) => self.gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!("Could not read a plans folder entry: {error}"),
                }),
            }
        }
        paths.sort();

        let mut copied = 0;
        for path in paths {
            let Some(name) = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
            else {
                continue;
            };
            let is_pdf = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"));
            if !is_pdf {
                self.gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!("Skipped {name} in the plans folder: not a PDF."),
                });
                continue;
            }
            let safe = sanitize_file_name(&name);
            let dest_rel = format!("{PLANS_DIR}/{safe}");
            let record = record_stem(&name);
            if self.copy_saved(&path, &dest_rel, RecordCategory::Permits, &record, "Plans") {
                copied += 1;
            }
        }
        if copied == 0 {
            self.gaps.push(ReportGap {
                section: "Records".to_string(),
                message: "No PDF was found in the plans folder.".to_string(),
            });
        }
        copied
    }

    /// Walk `dir`, classify every regular file, and copy it into the matching
    /// category.
    fn copy_records_dir(&mut self, dir: &Path) {
        let (inputs, gaps) = collect_records(dir);
        self.gaps.extend(gaps);
        let inputs = dedupe_by_content(inputs, &mut self.gaps);

        let mut planned = plan_records(&inputs);
        planned.sort_by(|left, right| {
            left.dest_rel
                .cmp(&right.dest_rel)
                .then_with(|| left.source.cmp(&right.source))
        });
        for plan in planned {
            self.copy_saved(
                &plan.source,
                &plan.dest_rel,
                plan.category,
                &plan.record,
                &plan.display,
            );
        }
    }

    /// Copy one saved file. A duplicate is suffixed, never overwritten.
    fn copy_saved(
        &mut self,
        source: &Path,
        dest_rel: &str,
        category: RecordCategory,
        record: &str,
        display: &str,
    ) -> bool {
        let dest_rel = self.unique_dest_rel(dest_rel);
        let dest = self.out_dir.join(&dest_rel);
        if let Some(parent) = dest.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            self.gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!(
                    "Could not create the records folder for {}: {error}",
                    file_label(source)
                ),
            });
            return false;
        }
        match fs::copy(source, &dest) {
            Ok(_) => {
                let row_source = self.category_source(category);
                self.rows.push(RecordRow {
                    category,
                    record: record.to_string(),
                    display: display.to_string(),
                    file: dest_rel,
                    source: row_source,
                    url: self.category_url(category),
                    retrieved_at: self.retrieved_at.to_string(),
                    status: RecordStatus::Present,
                });
                self.extract_text_for(&dest, &file_label(source), category, display);
                true
            }
            Err(error) => {
                self.gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!(
                        "Could not copy {} from the records folder: {error}",
                        file_label(source)
                    ),
                });
                false
            }
        }
    }

    /// Extract the text of one copied file into `records/<category>/text/`.
    ///
    /// A missing helper adds one gap for the whole pack, not one per file. A
    /// failed file adds a gap that names that file.
    fn extract_text_for(
        &mut self,
        copied: &Path,
        source_name: &str,
        category: RecordCategory,
        display: &str,
    ) {
        if !is_text_extension(source_name) {
            return;
        }
        let helper = match &self.ocr {
            OcrMode::Disabled => return,
            OcrMode::Missing => {
                if !self.ocr_gap_emitted {
                    self.ocr_gap_emitted = true;
                    self.gaps.push(ReportGap {
                        section: "Records".to_string(),
                        message:
                            "Text extraction helper not found; documents are indexed without text."
                                .to_string(),
                    });
                }
                return;
            }
            OcrMode::Ready(helper) => helper.clone(),
        };

        let slug = text_slug(source_name);
        let text_rel = self.unique_text_rel(category, &slug);
        let text_path = self.out_dir.join(&text_rel);
        if let Some(parent) = text_path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            self.gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Could not create the text folder for {display}: {error}"),
            });
            return;
        }

        eprintln!("Extracting text: {} -> {text_rel}", file_label(copied));
        match crate::ocr::extract_text(&helper, copied, &text_path) {
            Ok(()) => {
                let label = format!("{display} text");
                self.text_paths.insert(text_rel.clone());
                self.rows.push(RecordRow {
                    category,
                    record: label.clone(),
                    display: label,
                    file: text_rel,
                    source: "text extract".to_string(),
                    url: String::new(),
                    retrieved_at: self.retrieved_at.to_string(),
                    status: RecordStatus::Present,
                });
            }
            Err(error) => {
                let _ = fs::remove_file(&text_path);
                self.gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!("Text extraction failed for {}: {error}", file_label(copied)),
                });
            }
        }
    }

    fn unique_text_rel(&self, category: RecordCategory, slug: &str) -> String {
        let folder = format!("{RECORDS_DIR}/{}/text", category.folder());
        let mut suffix = 2;
        let mut candidate = format!("{folder}/{slug}.txt");
        while self.text_paths.contains(&candidate) || self.out_dir.join(&candidate).exists() {
            candidate = format!("{folder}/{slug}-{suffix}.txt");
            suffix += 1;
        }
        candidate
    }

    fn category_url(&self, category: RecordCategory) -> String {
        match category {
            RecordCategory::Assessor => self
                .links
                .assessor_url
                .as_deref()
                .or(self.links.vgsi_url.as_deref())
                .unwrap_or_default()
                .to_string(),
            RecordCategory::Permits => self.links.wwdocs_url.clone(),
            RecordCategory::Deed => self
                .links
                .land_records_url
                .as_deref()
                .or(self.links.deed_url.as_deref())
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        }
    }

    /// The row source for a saved file. The assessor and deed rows name the
    /// town's own office when the registry has one.
    fn category_source(&self, category: RecordCategory) -> String {
        match category {
            RecordCategory::Assessor => self
                .links
                .assessor_label
                .clone()
                .unwrap_or_else(|| category.source_label().to_string()),
            RecordCategory::Deed => self
                .links
                .land_records_label
                .clone()
                .unwrap_or_else(|| category.source_label().to_string()),
            _ => category.source_label().to_string(),
        }
    }

    fn unique_dest_rel(&self, dest_rel: &str) -> String {
        if !self.out_dir.join(dest_rel).exists() {
            return dest_rel.to_string();
        }
        let path = Path::new(dest_rel);
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "record".to_string());
        let extension = path
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy()))
            .unwrap_or_default();
        let parent = path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut suffix = 2;
        loop {
            let name = format!("{stem}-{suffix}{extension}");
            let candidate = if parent.is_empty() {
                name
            } else {
                format!("{parent}/{name}")
            };
            if !self.out_dir.join(&candidate).exists() {
                return candidate;
            }
            suffix += 1;
        }
    }
}

/// One regular file found under `--records-dir`.
#[derive(Debug, Clone)]
struct SavedInput {
    source: PathBuf,
    original_name: String,
    /// The path inside the top-level folder, with `/` separators.
    relative: String,
    /// The category from a known top-level folder.
    folder_category: Option<RecordCategory>,
    /// The name of an unknown top-level folder.
    unknown_folder: Option<String>,
}

/// One file and the destination that the classifier chose for it.
#[derive(Debug, Clone)]
struct PlannedCopy {
    source: PathBuf,
    dest_rel: String,
    category: RecordCategory,
    record: String,
    display: String,
}

/// Drop files whose bytes duplicate an earlier file, so one record saved twice
/// keeps a single copy. The first path wins; the plan and manifest see only
/// the deduped set.
fn dedupe_by_content(inputs: Vec<SavedInput>, gaps: &mut Vec<ReportGap>) -> Vec<SavedInput> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for input in inputs {
        match content_hash(&input.source) {
            Ok(hash) => {
                if seen.insert(hash) {
                    kept.push(input);
                }
            }
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!(
                        "Could not read {} to check for duplicate content: {error}",
                        file_label(&input.source)
                    ),
                });
                kept.push(input);
            }
        }
    }
    kept
}

fn content_hash(path: &Path) -> std::io::Result<[u8; 32]> {
    use sha2::{Digest, Sha256};

    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&digest);
    Ok(hash)
}

fn collect_records(dir: &Path) -> (Vec<SavedInput>, Vec<ReportGap>) {
    let mut inputs = Vec::new();
    let mut gaps = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Could not read the records folder: {error}"),
            });
            return (inputs, gaps);
        }
    };

    let mut items = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => items.push(entry),
            Err(error) => gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Could not read a records folder entry: {error}"),
            }),
        }
    }
    items.sort_by_key(|entry| entry.file_name());

    for entry in items {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" {
            continue;
        }
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!("Could not read {name} in the records folder: {error}"),
                });
                continue;
            }
        };
        if kind.is_symlink() {
            gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Skipped {name} in the records folder: symlink."),
            });
        } else if kind.is_dir() {
            let (folder_category, unknown_folder) = match RecordCategory::from_folder(&name) {
                Some(category) => (Some(category), None),
                None => (None, Some(name.clone())),
            };
            collect_tree(
                &entry.path(),
                "",
                folder_category,
                unknown_folder.as_deref(),
                &mut inputs,
                &mut gaps,
            );
        } else if kind.is_file() {
            inputs.push(SavedInput {
                source: entry.path(),
                original_name: name.clone(),
                relative: name,
                folder_category: None,
                unknown_folder: None,
            });
        } else {
            gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Skipped {name} in the records folder: not a regular file."),
            });
        }
    }

    (inputs, gaps)
}

fn collect_tree(
    root: &Path,
    relative: &str,
    folder_category: Option<RecordCategory>,
    unknown_folder: Option<&str>,
    inputs: &mut Vec<SavedInput>,
    gaps: &mut Vec<ReportGap>,
) {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) => {
            gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Could not read a records subfolder: {error}"),
            });
            return;
        }
    };

    let mut items = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => items.push(entry),
            Err(error) => gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Could not read a records folder entry: {error}"),
            }),
        }
    }
    items.sort_by_key(|entry| entry.file_name());

    for entry in items {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ".DS_Store" {
            continue;
        }
        let child_relative = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Records".to_string(),
                    message: format!("Could not read {name} in the records folder: {error}"),
                });
                continue;
            }
        };
        if kind.is_symlink() {
            gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Skipped {name} in the records folder: symlink."),
            });
        } else if kind.is_dir() {
            collect_tree(
                &entry.path(),
                &child_relative,
                folder_category,
                unknown_folder,
                inputs,
                gaps,
            );
        } else if kind.is_file() {
            inputs.push(SavedInput {
                source: entry.path(),
                original_name: name,
                relative: child_relative,
                folder_category,
                unknown_folder: unknown_folder.map(str::to_string),
            });
        } else {
            gaps.push(ReportGap {
                section: "Records".to_string(),
                message: format!("Skipped {name} in the records folder: not a regular file."),
            });
        }
    }
}

fn plan_records(inputs: &[SavedInput]) -> Vec<PlannedCopy> {
    struct ClassifiedInput<'a> {
        input: &'a SavedInput,
        rule: &'static ClassRule,
        category: RecordCategory,
    }

    let mut planned = Vec::new();
    let mut classified = Vec::new();

    for input in inputs {
        let rule = classify_name(&input.original_name);
        match (input.folder_category, rule) {
            (Some(category), Some(rule)) => classified.push(ClassifiedInput {
                input,
                rule,
                category,
            }),
            (None, Some(rule)) => classified.push(ClassifiedInput {
                input,
                rule,
                category: rule.category,
            }),
            (Some(category), None) => {
                let stem = record_stem(&input.original_name);
                planned.push(PlannedCopy {
                    source: input.source.clone(),
                    dest_rel: format!(
                        "{RECORDS_DIR}/{}/{}",
                        category.folder(),
                        sanitize_file_name(&input.original_name)
                    ),
                    category,
                    record: stem.clone(),
                    display: stem,
                });
            }
            (None, None) => {
                let stem = record_stem(&input.original_name);
                let dest_rel = match &input.unknown_folder {
                    Some(folder) => format!(
                        "{RECORDS_DIR}/{}/{}/{}",
                        RecordCategory::Other.folder(),
                        sanitize_file_name(folder),
                        sanitize_relative(&input.relative)
                    ),
                    None => format!(
                        "{RECORDS_DIR}/{}/{}",
                        RecordCategory::Other.folder(),
                        sanitize_file_name(&input.original_name)
                    ),
                };
                planned.push(PlannedCopy {
                    source: input.source.clone(),
                    dest_rel,
                    category: RecordCategory::Other,
                    record: stem.clone(),
                    display: stem,
                });
            }
        }
    }

    let mut groups: BTreeMap<(RecordCategory, &'static str), Vec<usize>> = BTreeMap::new();
    for (index, input) in classified.iter().enumerate() {
        groups
            .entry((input.category, input.rule.record))
            .or_default()
            .push(index);
    }

    let mut in_folder = vec![false; classified.len()];
    for ((_, record), indexes) in &groups {
        let extensions: BTreeSet<String> = indexes
            .iter()
            .map(|index| record_extension(&classified[*index].input.original_name))
            .collect();
        let collision = extensions.len() < indexes.len();
        let document_set = *record == "plans" || (*record == "tax-warrant" && indexes.len() > 1);
        let use_folder = document_set || collision;
        for index in indexes {
            in_folder[*index] = use_folder;
        }
    }

    for (index, input) in classified.iter().enumerate() {
        let canonical = input.rule.record;
        if in_folder[index] {
            planned.push(PlannedCopy {
                source: input.input.source.clone(),
                dest_rel: format!(
                    "{RECORDS_DIR}/{}/{canonical}/{}",
                    input.category.folder(),
                    sanitize_file_name(&input.input.original_name)
                ),
                category: input.category,
                record: record_stem(&input.input.original_name),
                display: input.rule.label.to_string(),
            });
        } else {
            let extension = record_extension(&input.input.original_name);
            let file_name = if extension.is_empty() {
                canonical.to_string()
            } else {
                format!("{canonical}.{extension}")
            };
            planned.push(PlannedCopy {
                source: input.input.source.clone(),
                dest_rel: format!("{RECORDS_DIR}/{}/{file_name}", input.category.folder()),
                category: input.category,
                record: canonical.to_string(),
                display: input.rule.label.to_string(),
            });
        }
    }

    planned
}

fn sanitize_relative(path: &str) -> String {
    path.split('/')
        .map(sanitize_file_name)
        .collect::<Vec<_>>()
        .join("/")
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string())
}

/// Remove a path separator from a file name before it is joined to a path.
pub(crate) fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character == '/' || character == '\\' {
                '_'
            } else {
                character
            }
        })
        .collect();
    if cleaned.is_empty() {
        "plan.pdf".to_string()
    } else {
        cleaned
    }
}

fn csv_error(error: csv::Error) -> Error {
    Error::BadInput(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-records-test-{}-{test}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn example_links() -> ParcelLinks {
        ParcelLinks::for_town("EXAMPLE", "999-999-10002", Some("100/1"))
    }

    fn context(links: ParcelLinks, permit_plan_documents: usize) -> RecordContext {
        RecordContext {
            generated_at: "2026-12-01".to_string(),
            links,
            permit_plan_documents,
        }
    }

    fn present_paths(prepared: &PreparedRecords) -> Vec<&str> {
        prepared
            .report
            .rows
            .iter()
            .filter(|row| row.status == RecordStatus::Present)
            .map(|row| row.file.as_str())
            .collect()
    }

    /// Put every named file under one saved folder, run the organizer, and
    /// return the pack directory plus its report.
    fn prepare_files(test: &str, files: &[&str]) -> (PathBuf, PathBuf, PreparedRecords) {
        let dir = temp_dir(test);
        let saved = dir.join("saved");
        for file in files {
            let path = saved.join(file);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, format!("record: {file}")).unwrap();
        }

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");
        (dir, out, prepared)
    }

    /// Write a shell script that stands in for the native helper.
    fn stub_helper(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join("listing-intel-ocr");
        fs::write(&path, script).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).unwrap();
        path
    }

    fn text_stub(dir: &Path) -> PathBuf {
        stub_helper(dir, "#!/bin/sh\nprintf 'OCR TEXT\\n' > \"$2\"\n")
    }

    /// Like `prepare_files`, but with an explicit OCR mode.
    fn prepare_files_with_ocr(
        test: &str,
        files: &[&str],
        ocr: OcrMode,
    ) -> (PathBuf, PathBuf, PreparedRecords) {
        let dir = temp_dir(test);
        let saved = dir.join("saved");
        for file in files {
            let path = saved.join(file);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, format!("record: {file}")).unwrap();
        }

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            ocr,
        )
        .expect("prepare records");
        (dir, out, prepared)
    }

    #[test]
    fn grandlist_names_map_to_grand_list() {
        let (dir, out, _) = prepare_files("map-grandlist", &["clerk/grandlist2026.pdf"]);

        assert!(out.join("records/town/grand-list.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_spaced_grand_list_keeps_its_real_extension() {
        let (dir, out, _) = prepare_files(
            "map-grandlist-xlsx",
            &["clerk/2026_Grand_List_-_as_billed.xls.xlsx"],
        );

        assert!(out.join("records/town/grand-list.xlsx").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn grand_list_files_with_two_extensions_keep_both_canonical_names() {
        let (dir, out, _) = prepare_files(
            "map-grandlist-both",
            &[
                "clerk/grandlist2026.pdf",
                "clerk/2026_Grand_List_-_as_billed.xls.xlsx",
            ],
        );

        assert!(out.join("records/town/grand-list.pdf").is_file());
        assert!(out.join("records/town/grand-list.xlsx").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn tax_rate_names_map_by_extension() {
        let (dir, out, _) = prepare_files(
            "map-tax-rates",
            &["clerk/rate2024.pdf", "clerk/FY2027_tax_rates.html"],
        );

        assert!(out.join("records/town/tax-rates.pdf").is_file());
        assert!(out.join("records/town/tax-rates.html").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn warrant_names_share_a_folder() {
        let (dir, out, _) = prepare_files(
            "map-warrants",
            &["clerk/book142_pg18.jpg", "clerk/delinquent-warrant.pdf"],
        );

        assert!(
            out.join("records/town/tax-warrant/book142_pg18.jpg")
                .is_file()
        );
        assert!(
            out.join("records/town/tax-warrant/delinquent-warrant.pdf")
                .is_file()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tax_bill_name_maps_to_the_canonical_file() {
        let (dir, out, _) = prepare_files("map-tax-bill", &["clerk/tax-bill-2026.pdf"]);

        assert!(out.join("records/town/tax-bill.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_zoning_name_maps_to_the_canonical_file() {
        let (dir, out, _) = prepare_files("map-zoning", &["clerk/zoningofficial.pdf"]);

        assert!(out.join("records/town/zoning.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_co_token_maps_to_the_certificate_of_occupancy() {
        let (dir, out, _) = prepare_files("map-co", &["clerk/CO-2020.pdf"]);

        assert!(
            out.join("records/town/certificate-of-occupancy.pdf")
                .is_file()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_survey_name_maps_to_the_site_folder() {
        let (dir, out, _) = prepare_files("map-survey", &["clerk/survey_2021.pdf"]);

        assert!(out.join("records/site/survey.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_site_plan_name_maps_to_the_site_folder() {
        let (dir, out, _) = prepare_files("map-site-plan", &["clerk/site-plan.pdf"]);

        assert!(out.join("records/site/site-plan.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_ww_plan_keeps_its_name_in_the_plans_folder() {
        let (dir, out, _) = prepare_files("map-plans", &["clerk/WW-3-3344_PLAN.pdf"]);

        assert!(
            out.join("records/permits/plans/WW-3-3344_PLAN.pdf")
                .is_file()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_wwdocs_project_page_is_a_permit_record() {
        let (dir, out, prepared) =
            prepare_files("map-wwdocs-project", &["clerk/wwdocs-project.pdf"]);

        assert!(out.join(PERMITS_FILE).is_file());
        assert!(
            !out.join("records/permits/plans/wwdocs-project.pdf")
                .exists()
        );
        let rows: Vec<_> = prepared
            .report
            .rows
            .iter()
            .filter(|row| row.record == "wwdocs-project")
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].category, RecordCategory::Permits);
        assert_eq!(rows[0].file, PERMITS_FILE);
        assert_eq!(rows[0].display, "WWDocs project");
        assert!(!prepared.report.rows.iter().any(|row| row.record == "plans"));
        assert!(
            !prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "wwdocs-project")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_wwdocs_project_stem_ignores_case_and_separators() {
        let (dir, out, _) =
            prepare_files("map-wwdocs-project-spaced", &["clerk/WWDocs Project.pdf"]);

        assert!(out.join(PERMITS_FILE).is_file());
        assert!(
            !out.join("records/permits/plans/WWDocs Project.pdf")
                .exists()
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_plan_near_the_project_name_still_goes_to_plans() {
        let (dir, out, prepared) =
            prepare_files("map-wwdocs-plan", &["clerk/wwdocs-project-plan-1.pdf"]);

        assert!(
            out.join("records/permits/plans/wwdocs-project-plan-1.pdf")
                .is_file()
        );
        assert!(!out.join(PERMITS_FILE).exists());
        assert!(prepared.report.rows.iter().any(|row| {
            row.record == "wwdocs-project-plan-1"
                && row.display == "Plans"
                && row.file == "records/permits/plans/wwdocs-project-plan-1.pdf"
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn bids_map_to_the_construction_folder() {
        let (dir, out, _) = prepare_files("map-bids", &["clerk/bids-2025.pdf"]);

        assert!(out.join("records/construction/bids.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rentals_map_to_the_market_folder() {
        let (dir, out, _) = prepare_files("map-rentals", &["clerk/rentals.csv"]);

        assert!(out.join("records/market/rentals.csv").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_mystery_file_in_an_unknown_folder_lands_in_other() {
        let (dir, out, _) = prepare_files("map-mystery", &["clerk/mystery.pdf"]);

        assert!(out.join("records/other/clerk/mystery.pdf").is_file());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_recognized_file_removes_its_missing_row() {
        let (dir, _, prepared) = prepare_files("maps-missing", &["clerk/tax-bill-2026.pdf"]);

        assert!(
            !prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "tax-bill")
        );
        assert!(
            prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "tax-warrant")
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_tax_warrant_folder_counts_as_present() {
        let (dir, _, prepared) = prepare_files(
            "maps-warrant-present",
            &["clerk/book142_pg18.jpg", "clerk/delinquent-warrant.pdf"],
        );

        assert!(
            !prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "tax-warrant")
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_grand_list_adds_a_present_row() {
        let (dir, _, prepared) = prepare_files("maps-grand-list-row", &["clerk/grandlist2026.pdf"]);

        assert!(prepared.report.rows.iter().any(|row| {
            row.record == "grand-list"
                && row.display == "Grand list"
                && row.file == "records/town/grand-list.pdf"
                && row.status == RecordStatus::Present
        }));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_table_rows_use_the_mapped_labels() {
        let (dir, _, prepared) = prepare_files("maps-labels", &["clerk/zoningofficial.pdf"]);

        assert!(prepared.report.rows.iter().any(|row| {
            row.record == "zoning"
                && row.display == "Zoning"
                && row.file == "records/town/zoning.pdf"
        }));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_known_folder_wins_over_the_filename_category() {
        let (dir, out, _) = prepare_files("maps-folder-wins", &["town/survey_2021.pdf"]);

        assert!(out.join("records/town/survey.pdf").is_file());
        assert!(!out.join("records/site/survey.pdf").exists());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn two_files_with_one_extension_use_a_canonical_folder() {
        let (dir, out, _) = prepare_files(
            "maps-collision",
            &["clerk/tax-bill-2025.pdf", "clerk/tax-bill-2026.pdf"],
        );

        assert!(
            out.join("records/town/tax-bill/tax-bill-2025.pdf")
                .is_file()
        );
        assert!(
            out.join("records/town/tax-bill/tax-bill-2026.pdf")
                .is_file()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn each_category_copies_to_its_folder() {
        let dir = temp_dir("categories");
        let saved = dir.join("saved");
        for category in RecordCategory::ALL {
            let folder = saved.join(category.folder());
            fs::create_dir_all(&folder).unwrap();
            fs::write(
                folder.join("record.pdf"),
                format!("%PDF {}", category.folder()),
            )
            .unwrap();
        }

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        for category in RecordCategory::ALL {
            let path = format!("records/{}/record.pdf", category.folder());
            assert!(
                out.join(&path).is_file(),
                "missing {}",
                out.join(&path).display()
            );
            assert!(present_paths(&prepared).contains(&path.as_str()));
        }

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unknown_top_folder_lands_in_other() {
        let dir = temp_dir("unknown");
        let saved = dir.join("saved");
        let folder = saved.join("random");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("note.txt"), b"note").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(out.join("records/other/random/note.txt").is_file());
        assert!(present_paths(&prepared).contains(&"records/other/random/note.txt"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn top_level_files_land_in_other() {
        let dir = temp_dir("top-level");
        let saved = dir.join("saved");
        fs::create_dir_all(&saved).unwrap();
        fs::write(saved.join("loose.pdf"), b"%PDF loose").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(out.join("records/other/loose.pdf").is_file());
        assert!(present_paths(&prepared).contains(&"records/other/loose.pdf"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_nested_recognized_file_maps_to_its_canonical_name() {
        let dir = temp_dir("nested");
        let saved = dir.join("saved");
        let folder = saved.join("Town").join("2025");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("bill.pdf"), b"%PDF bill").unwrap();

        let out = dir.join("pack");
        prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(out.join("records/town/tax-bill.pdf").is_file());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_duplicate_name_gets_a_suffix() {
        let dir = temp_dir("duplicate");
        let saved = dir.join("saved");
        let other = saved.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(saved.join("dup.pdf"), b"%PDF loose").unwrap();
        fs::write(other.join("dup.pdf"), b"%PDF folder").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert_eq!(
            fs::read(out.join("records/other/dup.pdf")).expect("loose"),
            b"%PDF loose"
        );
        assert_eq!(
            fs::read(out.join("records/other/dup-2.pdf")).expect("suffixed"),
            b"%PDF folder"
        );
        assert!(
            prepared
                .report
                .rows
                .iter()
                .any(|row| row.file == "records/other/dup-2.pdf")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn identical_content_keeps_one_copy() {
        let dir = temp_dir("content-dedupe");
        let saved = dir.join("saved");
        fs::create_dir_all(saved.join("assessor")).unwrap();
        fs::create_dir_all(saved.join("town")).unwrap();
        fs::write(saved.join("assessor-card.pdf"), b"%PDF assessor").unwrap();
        fs::write(saved.join("assessor/assessor-card.pdf"), b"%PDF assessor").unwrap();
        fs::write(saved.join("zoning.pdf"), b"%PDF zoning").unwrap();
        fs::write(saved.join("town/zoning.pdf"), b"%PDF zoning").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            OcrMode::Disabled,
        )
        .expect("prepare records");

        assert!(out.join("records/assessor/assessor-card.pdf").is_file());
        assert!(!out.join("records/assessor/assessor-card-2.pdf").exists());
        assert!(out.join("records/town/zoning.pdf").is_file());
        assert!(!out.join("records/town/zoning-2.pdf").exists());
        assert_eq!(prepared.report.present_count(), 2);
        assert_eq!(
            prepared
                .report
                .rows
                .iter()
                .filter(|row| row.record == "assessor-card")
                .count(),
            1
        );
        let manifest = prepared.report.manifest_csv_string().expect("manifest");
        assert_eq!(manifest.matches("assessor,assessor-card,").count(), 1);
        assert_eq!(manifest.matches("town,zoning,").count(), 1);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn ds_store_is_skipped() {
        let dir = temp_dir("ds-store");
        let saved = dir.join("saved");
        let town = saved.join("town");
        fs::create_dir_all(&town).unwrap();
        fs::write(saved.join(".DS_Store"), b"junk").unwrap();
        fs::write(town.join(".DS_Store"), b"junk").unwrap();
        fs::write(town.join("tax-bill.pdf"), b"%PDF bill").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            OcrMode::Disabled,
        )
        .expect("prepare records");

        assert!(!out.join("records/other/.DS_Store").exists());
        assert!(!out.join("records/town/.DS_Store").exists());
        assert!(
            !prepared
                .report
                .rows
                .iter()
                .any(|row| row.file.contains(".DS_Store"))
        );
        assert!(
            !prepared
                .gaps
                .iter()
                .any(|gap| gap.message.contains(".DS_Store"))
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_symlink_is_skipped_with_a_named_gap() {
        let dir = temp_dir("symlink");
        let saved = dir.join("saved");
        let town = saved.join("town");
        fs::create_dir_all(&town).unwrap();
        let target = dir.join("target.pdf");
        fs::write(&target, b"%PDF target").unwrap();
        std::os::unix::fs::symlink(&target, town.join("link.pdf")).unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(!out.join("records/town/link.pdf").exists());
        assert!(prepared.gaps.iter().any(|gap| {
            gap.section == "Records"
                && gap.message.contains("link.pdf")
                && gap.message.contains("symlink")
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_manifest_header_names_the_seven_columns_and_the_categories() {
        let dir = temp_dir("manifest");
        let saved = dir.join("saved");
        let town = saved.join("town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("tax-bill.pdf"), b"%PDF bill").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        let manifest = prepared.report.manifest_csv_string().expect("manifest");
        assert!(manifest.starts_with("category,record,file,source,url,retrieved_at,status\n"));
        assert!(manifest.contains("\ntown,tax-bill,records/town/tax-bill.pdf,"));
        assert!(manifest.contains("\nassessor,assessor-card,"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn burlington_slots_use_the_city_urls_and_labels() {
        let dir = temp_dir("burlington-slots");
        let assessor = dir.join("assessor.pdf");
        let deed = dir.join("deed.pdf");
        fs::write(&assessor, b"%PDF assessor").unwrap();
        fs::write(&deed, b"%PDF deed").unwrap();
        let links = ParcelLinks::for_town("BURLINGTON", "999-999-10003", None);

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                assessor_pdf: Some(assessor),
                deed_pdf: Some(deed),
                no_ocr: true,
                ..RecordSources::default()
            },
            &context(links.clone(), 0),
        )
        .expect("prepare records");

        let assessor_row = prepared
            .report
            .rows
            .iter()
            .find(|row| {
                row.category == RecordCategory::Assessor && row.status == RecordStatus::Present
            })
            .expect("assessor row");
        assert_eq!(assessor_row.source, "City assessor record");
        assert_eq!(assessor_row.url, "https://property.burlingtonvt.gov/");

        let deed_row = prepared
            .report
            .rows
            .iter()
            .find(|row| row.category == RecordCategory::Deed && row.status == RecordStatus::Present)
            .expect("deed row");
        assert_eq!(deed_row.source, "City land records");
        assert_eq!(
            deed_row.url,
            "https://www.burlingtonvt.gov/211/Land-Records"
        );

        let manifest = prepared.report.manifest_csv_string().expect("manifest");
        assert!(manifest.contains(
            "assessor,assessor-card,records/assessor/assessor-card.pdf,City assessor record,https://property.burlingtonvt.gov/,2026-12-01,present"
        ));
        assert!(manifest.contains(
            "deed,deed-index,records/deed/deed-index.pdf,City land records,https://www.burlingtonvt.gov/211/Land-Records,2026-12-01,present"
        ));

        let empty = dir.join("empty-pack");
        let missing = prepare_records(
            &empty,
            &RecordSources {
                no_ocr: true,
                ..RecordSources::default()
            },
            &context(links, 0),
        )
        .expect("prepare records");
        let missing_assessor = missing
            .report
            .rows
            .iter()
            .find(|row| {
                row.category == RecordCategory::Assessor && row.status == RecordStatus::Missing
            })
            .expect("missing assessor row");
        assert_eq!(missing_assessor.source, "City assessor record");
        assert_eq!(missing_assessor.url, "https://property.burlingtonvt.gov/");
        let missing_deed = missing
            .report
            .rows
            .iter()
            .find(|row| row.category == RecordCategory::Deed && row.status == RecordStatus::Missing)
            .expect("missing deed row");
        assert_eq!(missing_deed.source, "City land records");
        assert_eq!(
            missing_deed.url,
            "https://www.burlingtonvt.gov/211/Land-Records"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn montpelier_assessor_rows_follow_the_registry_and_never_say_vgsi() {
        let dir = temp_dir("montpelier-slots");
        let assessor = dir.join("assessor.pdf");
        fs::write(&assessor, b"%PDF assessor").unwrap();
        let links = ParcelLinks::for_town("MONTPELIER", "999-999-10004", None);

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                assessor_pdf: Some(assessor),
                no_ocr: true,
                ..RecordSources::default()
            },
            &context(links.clone(), 0),
        )
        .expect("prepare records");

        let assessor_row = prepared
            .report
            .rows
            .iter()
            .find(|row| {
                row.category == RecordCategory::Assessor && row.status == RecordStatus::Present
            })
            .expect("assessor row");
        assert_eq!(assessor_row.source, "City assessor");
        assert_eq!(
            assessor_row.url,
            "https://www.montpelier-vt.org/149/Assessor"
        );

        let manifest = prepared.report.manifest_csv_string().expect("manifest");
        assert!(manifest.contains(
            "assessor,assessor-card,records/assessor/assessor-card.pdf,City assessor,https://www.montpelier-vt.org/149/Assessor,"
        ));
        assert!(!manifest.contains("VGSI"));
        assert!(!manifest.contains("town lister"));

        let empty = dir.join("empty-pack");
        let missing = prepare_records(
            &empty,
            &RecordSources {
                no_ocr: true,
                ..RecordSources::default()
            },
            &context(links, 0),
        )
        .expect("prepare records");
        let missing_assessor = missing
            .report
            .rows
            .iter()
            .find(|row| {
                row.category == RecordCategory::Assessor && row.status == RecordStatus::Missing
            })
            .expect("missing assessor row");
        assert_eq!(missing_assessor.source, "City assessor");
        assert_eq!(
            missing_assessor.url,
            "https://www.montpelier-vt.org/149/Assessor"
        );
        let manifest = missing.report.manifest_csv_string().expect("manifest");
        assert!(!manifest.contains("VGSI"));
        assert!(!manifest.contains("town lister"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_rows_cover_town_site_and_construction() {
        let dir = temp_dir("missing-slots");
        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources::default(),
            &context(example_links(), 0),
        )
        .expect("prepare records");

        let categories: Vec<RecordCategory> = prepared
            .report
            .missing
            .iter()
            .map(|record| record.category)
            .collect();
        assert!(categories.contains(&RecordCategory::Town));
        assert!(categories.contains(&RecordCategory::Site));
        assert!(categories.contains(&RecordCategory::Construction));
        assert!(prepared.report.missing.iter().any(|record| {
            record.record == "tax-bill"
                && record.display == "Tax bill"
                && record.instruction == "save as records/town/tax-bill.pdf"
        }));
        assert!(prepared.report.missing.iter().any(|record| {
            record.record == "survey"
                && record.display == "Survey"
                && record.instruction == "save as records/site/survey.pdf"
        }));
        assert!(prepared.report.missing.iter().any(|record| {
            record.record == "bids"
                && record.display == "Bids"
                && record.instruction == "save as records/construction/bids.pdf"
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_present_town_file_removes_its_missing_row() {
        let dir = temp_dir("present-town");
        let saved = dir.join("saved");
        let town = saved.join("town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("tax-bill.pdf"), b"%PDF bill").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(
            !prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "tax-bill")
        );
        assert!(
            prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "tax-warrant")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_well_log_is_indexed_but_is_not_a_required_slot() {
        let dir = temp_dir("well-log");
        let saved = dir.join("saved");
        let town = saved.join("town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("well-log.pdf"), b"%PDF well").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(out.join(WELL_LOG_FILE).is_file());
        assert!(
            !prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "well-log")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn plans_are_missing_only_when_the_report_lists_them() {
        let dir = temp_dir("plans");
        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources::default(),
            &context(example_links(), 0),
        )
        .expect("prepare records");
        assert!(
            !prepared
                .report
                .missing
                .iter()
                .any(|record| record.record == "plans")
        );

        let out = dir.join("pack-with-plans");
        let prepared = prepare_records(
            &out,
            &RecordSources::default(),
            &context(example_links(), 2),
        )
        .expect("prepare records");
        assert!(prepared.report.missing.iter().any(|record| {
            record.record == "plans" && record.instruction.contains("--plans-dir")
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_four_flags_write_the_new_paths() {
        let dir = temp_dir("flags");
        let saved = dir.join("saved");
        let plans = dir.join("plans");
        fs::create_dir_all(&saved).unwrap();
        fs::create_dir_all(&plans).unwrap();
        let assessor = saved.join("assessor.pdf");
        let permits = saved.join("permits.pdf");
        let deed = saved.join("deed.pdf");
        fs::write(&assessor, b"%PDF assessor").unwrap();
        fs::write(&permits, b"%PDF permits").unwrap();
        fs::write(&deed, b"%PDF deed").unwrap();
        fs::write(plans.join("ww-9-9999-plan.pdf"), b"%PDF plan").unwrap();
        fs::write(plans.join("notes.txt"), b"not a pdf").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                assessor_pdf: Some(assessor),
                permits_pdf: Some(permits),
                plans_dir: Some(plans),
                deed_pdf: Some(deed),
                records_dir: None,
                no_ocr: true,
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert_eq!(
            fs::read(out.join(ASSESSOR_FILE)).expect("assessor"),
            b"%PDF assessor"
        );
        assert_eq!(
            fs::read(out.join(PERMITS_FILE)).expect("permits"),
            b"%PDF permits"
        );
        assert_eq!(fs::read(out.join(DEED_FILE)).expect("deed"), b"%PDF deed");
        assert_eq!(
            fs::read(out.join("records/permits/plans/ww-9-9999-plan.pdf")).expect("plan"),
            b"%PDF plan"
        );
        assert!(!out.join("records/permits/plans/notes.txt").exists());
        assert!(prepared.report.present_count() >= 4);
        assert!(prepared.gaps.iter().any(|gap| {
            gap.section == "Records"
                && gap.message.contains("notes.txt")
                && gap.message.contains("not a PDF")
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn flags_and_records_dir_merge_without_overwriting() {
        let dir = temp_dir("merge");
        let saved = dir.join("saved");
        let assessor = saved.join("assessor");
        fs::create_dir_all(&assessor).unwrap();
        fs::write(assessor.join("assessor-card.pdf"), b"%PDF saved").unwrap();
        let flag = dir.join("flag.pdf");
        fs::write(&flag, b"%PDF flag").unwrap();

        let out = dir.join("pack");
        prepare_records(
            &out,
            &RecordSources {
                assessor_pdf: Some(flag),
                records_dir: Some(saved),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert_eq!(
            fs::read(out.join(ASSESSOR_FILE)).expect("flag copy"),
            b"%PDF flag"
        );
        assert_eq!(
            fs::read(out.join("records/assessor/assessor-card-2.pdf")).expect("saved copy"),
            b"%PDF saved"
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn plan_names_with_a_path_separator_are_sanitized() {
        assert_eq!(sanitize_file_name("a/b.pdf"), "a_b.pdf");
        assert_eq!(sanitize_file_name("a\\b.pdf"), "a_b.pdf");
        assert_eq!(sanitize_file_name("plan.pdf"), "plan.pdf");
        assert_eq!(sanitize_file_name(""), "plan.pdf");
    }

    #[test]
    fn supplied_canonical_lists_present_slots_and_the_well_log() {
        let dir = temp_dir("supplied");
        fs::create_dir_all(dir.join("records/town")).unwrap();
        fs::create_dir_all(dir.join("records/site")).unwrap();
        fs::write(dir.join(TAX_BILL_FILE), b"%PDF bill").unwrap();
        fs::write(dir.join(SURVEY_FILE), b"%PDF survey").unwrap();
        fs::write(dir.join(WELL_LOG_FILE), b"%PDF well").unwrap();

        let supplied = supplied_canonical(&dir);

        assert!(supplied.contains(TAX_BILL_FILE));
        assert!(supplied.contains(SURVEY_FILE));
        assert!(supplied.contains(WELL_LOG_FILE));
        assert!(!supplied.contains(ZONING_FILE));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copied_pdf_gets_a_text_file_and_a_manifest_row() {
        let dir = temp_dir("ocr-row");
        let helper = text_stub(&dir);
        let town = dir.join("saved/town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("tax-warrant.pdf"), b"record").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(dir.join("saved")),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            OcrMode::Ready(helper),
        )
        .expect("prepare records");

        assert_eq!(
            fs::read_to_string(out.join("records/town/text/tax-warrant.txt")).unwrap(),
            "OCR TEXT\n"
        );
        assert!(prepared.report.rows.iter().any(|row| {
            row.category == RecordCategory::Town
                && row.record == "Tax warrant text"
                && row.display == "Tax warrant text"
                && row.file == "records/town/text/tax-warrant.txt"
                && row.source == "text extract"
                && row.status == RecordStatus::Present
        }));
        let manifest = prepared.report.manifest_csv_string().expect("manifest");
        assert!(manifest.contains(
            "town,Tax warrant text,records/town/text/tax-warrant.txt,text extract,,2026-12-01,present"
        ));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn no_ocr_skips_text_extraction() {
        let dir = temp_dir("ocr-disabled");
        let town = dir.join("saved/town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("tax-warrant.pdf"), b"record").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources {
                records_dir: Some(dir.join("saved")),
                no_ocr: true,
                ..RecordSources::default()
            },
            &context(example_links(), 0),
        )
        .expect("prepare records");

        assert!(
            !prepared
                .report
                .rows
                .iter()
                .any(|row| row.source == "text extract")
        );
        assert!(!out.join("records/town/text").exists());
        assert!(
            !prepared
                .gaps
                .iter()
                .any(|gap| { gap.message.contains("Text extraction helper not found") })
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_helper_adds_one_gap_for_all_files() {
        let (dir, out, prepared) = prepare_files_with_ocr(
            "ocr-missing",
            &["town/tax-warrant.pdf", "town/tax-bill-2026.pdf"],
            OcrMode::Missing,
        );

        let missing: Vec<_> = prepared
            .gaps
            .iter()
            .filter(|gap| {
                gap.message
                    == "Text extraction helper not found; documents are indexed without text."
            })
            .collect();
        assert_eq!(missing.len(), 1);
        assert!(
            !prepared
                .report
                .rows
                .iter()
                .any(|row| row.source == "text extract")
        );
        assert!(!out.join("records/town/text").exists());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_name_with_spaces_gets_a_clean_slug() {
        let dir = temp_dir("ocr-slug");
        let helper = text_stub(&dir);
        let town = dir.join("saved/town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("tax warrant 2026.pdf"), b"record").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(dir.join("saved")),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            OcrMode::Ready(helper),
        )
        .expect("prepare records");

        assert!(out.join("records/town/text/tax-warrant-2026.txt").is_file());
        assert!(prepared.report.rows.iter().any(|row| {
            row.source == "text extract" && row.file == "records/town/text/tax-warrant-2026.txt"
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_text_slug_collision_gets_a_suffix() {
        let dir = temp_dir("ocr-collision");
        let helper = text_stub(&dir);
        let saved = dir.join("saved/town");
        fs::create_dir_all(saved.join("a")).unwrap();
        fs::create_dir_all(saved.join("b")).unwrap();
        fs::write(saved.join("a/warrant.pdf"), b"record a").unwrap();
        fs::write(saved.join("b/warrant.pdf"), b"record b").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(dir.join("saved")),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            OcrMode::Ready(helper),
        )
        .expect("prepare records");

        assert!(out.join("records/town/text/warrant.txt").is_file());
        assert!(out.join("records/town/text/warrant-2.txt").is_file());
        assert_eq!(
            prepared
                .report
                .rows
                .iter()
                .filter(|row| row.source == "text extract")
                .count(),
            2
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_extraction_is_a_named_gap() {
        let dir = temp_dir("ocr-failure");
        let helper = stub_helper(&dir, "#!/bin/sh\necho boom >&2\nexit 1\n");
        let town = dir.join("saved/town");
        fs::create_dir_all(&town).unwrap();
        fs::write(town.join("tax-warrant.pdf"), b"record").unwrap();

        let out = dir.join("pack");
        let prepared = prepare_records_with(
            &out,
            &RecordSources {
                records_dir: Some(dir.join("saved")),
                ..RecordSources::default()
            },
            &context(example_links(), 0),
            OcrMode::Ready(helper),
        )
        .expect("prepare records");

        assert!(prepared.gaps.iter().any(|gap| {
            gap.message
                .contains("Text extraction failed for tax-warrant.pdf")
        }));
        assert!(!out.join("records/town/text/tax-warrant.txt").exists());
        assert!(
            !prepared
                .report
                .rows
                .iter()
                .any(|row| row.source == "text extract")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_manifest_header_is_stable() {
        assert_eq!(
            RecordsReport::default()
                .manifest_csv_string()
                .expect("manifest"),
            "category,record,file,source,url,retrieved_at,status\n"
        );
    }
}
