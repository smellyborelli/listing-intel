//! Saved records: copy the PDFs a person saved and index them.
//!
//! The three restricted hosts are never fetched here. A person saves the
//! assessor card, the WWDocs project page, the plan PDFs, and the deed index;
//! this module copies those files into the pack and writes the manifest.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::sources::ptt::format_span;
use crate::town::{DEED_SEARCH_URL, VGSI_SEARCH_URL, WWDOCS_SEARCH_URL, town_config};

use super::ReportGap;

/// Destination of the copied assessor card, relative to the pack directory.
pub const ASSESSOR_FILE: &str = "records/assessor-card.pdf";
/// Destination of the copied WWDocs project page, relative to the pack.
pub const PERMITS_FILE: &str = "records/wwdocs-project.pdf";
/// Destination of the copied RECORDhub index, relative to the pack.
pub const DEED_FILE: &str = "records/deed-index.pdf";
/// Folder for copied plan PDFs, relative to the pack.
pub const PLANS_DIR: &str = "records/plans";
/// The manifest, relative to the pack.
pub const MANIFEST_FILE: &str = "records/manifest.csv";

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

/// One manifest row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordRow {
    pub record: String,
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
    pub record: String,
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
            .write_record(["record", "file", "source", "url", "retrieved_at", "status"])
            .map_err(csv_error)?;
        for row in &self.rows {
            writer
                .write_record([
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

/// The links that apply to one parcel. The VGSI and RECORDhub tenants are
/// Killington only; the permit portal comes from the town config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParcelLinks {
    pub span: String,
    pub book_page: Option<String>,
    pub vgsi_url: Option<String>,
    pub vgsi_form: Option<String>,
    pub wwdocs_url: String,
    pub wwdocs_search: String,
    pub deed_url: Option<String>,
    pub permit_portal_url: Option<String>,
}

impl ParcelLinks {
    pub fn for_town(town: &str, span: &str, book_page: Option<&str>) -> Self {
        let killington = town.trim().eq_ignore_ascii_case("KILLINGTON");
        let formatted = format_span(span);
        let vgsi_url = killington.then(|| VGSI_SEARCH_URL.to_string());
        let vgsi_form = if killington {
            vgsi_form(&formatted)
        } else {
            None
        };
        Self {
            span: formatted.clone(),
            book_page: book_page.map(str::to_string),
            vgsi_url,
            vgsi_form,
            wwdocs_url: WWDOCS_SEARCH_URL.to_string(),
            wwdocs_search: formatted,
            deed_url: killington.then(|| DEED_SEARCH_URL.to_string()),
            permit_portal_url: town_config(town).and_then(|config| config.permit_portal_url),
        }
    }
}

/// `999-999-10001` becomes the VGSI Mblu form `999/999 10001`.
fn vgsi_form(span: &str) -> Option<String> {
    let parts: Vec<&str> = span.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let lot = parts[2].trim_start_matches('0');
    let lot = if lot.is_empty() { "0" } else { lot };
    Some(format!("{}/{} {lot}", parts[0], parts[1]))
}

/// The files a person saved, as given on the command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordSources {
    pub assessor_pdf: Option<PathBuf>,
    pub permits_pdf: Option<PathBuf>,
    pub plans_dir: Option<PathBuf>,
    pub deed_pdf: Option<PathBuf>,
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

/// Copy the supplied records into `out_dir` and build the manifest rows.
pub fn prepare_records(
    out_dir: &Path,
    sources: &RecordSources,
    context: &RecordContext,
) -> Result<PreparedRecords> {
    let records_dir = out_dir.join("records");
    fs::create_dir_all(&records_dir)?;

    let mut builder = RecordBuilder {
        out_dir,
        retrieved_at: &context.generated_at,
        rows: Vec::new(),
        missing: Vec::new(),
        gaps: Vec::new(),
    };

    builder.copy(
        &sources.assessor_pdf,
        ASSESSOR_FILE,
        "Assessor card",
        "VGSI",
        context.links.vgsi_url.as_deref().unwrap_or_default(),
        "save the VGSI card as assessor-card.pdf and pass --assessor-pdf",
    );
    builder.copy(
        &sources.permits_pdf,
        PERMITS_FILE,
        "WWDocs project",
        "WWDocs",
        &context.links.wwdocs_url,
        "save the WWDocs project page as wwdocs-project.pdf and pass --permits-pdf",
    );
    builder.copy(
        &sources.deed_pdf,
        DEED_FILE,
        "Deed index",
        "RECORDhub",
        context.links.deed_url.as_deref().unwrap_or_default(),
        "print the RECORDhub index as deed-index.pdf and pass --deed-pdf",
    );

    let plans_supplied = sources.plans_dir.is_some();
    let copied_plans = match &sources.plans_dir {
        Some(dir) => builder.copy_plans(dir, &context.links.wwdocs_url),
        None => 0,
    };

    if plans_supplied {
        if copied_plans == 0 {
            builder.missing(
                "Plans",
                "WWDocs plans",
                &context.links.wwdocs_url,
                "save the plan PDFs into a folder and pass --plans-dir",
            );
        }
    } else if context.permit_plan_documents > 0 {
        builder.missing(
            "Plans",
            "WWDocs plans",
            &context.links.wwdocs_url,
            "the saved WWDocs report lists plan documents; save them into a folder and pass --plans-dir",
        );
    }

    Ok(PreparedRecords {
        report: RecordsReport {
            rows: builder.rows,
            missing: builder.missing,
            plans_dir_supplied: plans_supplied,
        },
        gaps: builder.gaps,
    })
}

struct RecordBuilder<'a> {
    out_dir: &'a Path,
    retrieved_at: &'a str,
    rows: Vec<RecordRow>,
    missing: Vec<MissingRecord>,
    gaps: Vec<ReportGap>,
}

impl RecordBuilder<'_> {
    fn copy(
        &mut self,
        source: &Option<PathBuf>,
        dest_rel: &str,
        record: &str,
        source_label: &str,
        url: &str,
        instruction: &str,
    ) {
        match source {
            Some(path) => {
                if let Some(parent) = self.out_dir.join(dest_rel).parent()
                    && let Err(error) = fs::create_dir_all(parent)
                {
                    self.gaps.push(ReportGap {
                        section: "Records".to_string(),
                        message: format!(
                            "Could not create the records folder for {record}: {error}"
                        ),
                    });
                    self.missing(record, source_label, url, instruction);
                    return;
                }
                match fs::copy(path, self.out_dir.join(dest_rel)) {
                    Ok(_) => self.rows.push(RecordRow {
                        record: record.to_string(),
                        file: dest_rel.to_string(),
                        source: source_label.to_string(),
                        url: url.to_string(),
                        retrieved_at: self.retrieved_at.to_string(),
                        status: RecordStatus::Present,
                    }),
                    Err(error) => {
                        self.gaps.push(ReportGap {
                            section: "Records".to_string(),
                            message: format!(
                                "Could not copy {record} from {}: {error}",
                                file_label(path)
                            ),
                        });
                        self.missing(record, source_label, url, instruction);
                    }
                }
            }
            None => self.missing(record, source_label, url, instruction),
        }
    }

    fn missing(&mut self, record: &str, source_label: &str, url: &str, instruction: &str) {
        self.rows.push(RecordRow {
            record: record.to_string(),
            file: String::new(),
            source: source_label.to_string(),
            url: url.to_string(),
            retrieved_at: self.retrieved_at.to_string(),
            status: RecordStatus::Missing,
        });
        self.missing.push(MissingRecord {
            record: record.to_string(),
            instruction: instruction.to_string(),
        });
    }

    /// Copy every regular file with a `.pdf` extension. Return how many copied.
    fn copy_plans(&mut self, dir: &Path, url: &str) -> usize {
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
                Ok(entry) => {
                    let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
                    if is_file {
                        paths.push(entry.path());
                    }
                }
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
            match fs::copy(&path, self.out_dir.join(&dest_rel)) {
                Ok(_) => {
                    self.rows.push(RecordRow {
                        record: "Plan".to_string(),
                        file: dest_rel,
                        source: "WWDocs plans".to_string(),
                        url: url.to_string(),
                        retrieved_at: self.retrieved_at.to_string(),
                        status: RecordStatus::Present,
                    });
                    copied += 1;
                }
                Err(error) => {
                    self.gaps.push(ReportGap {
                        section: "Records".to_string(),
                        message: format!("Could not copy plan {name}: {error}"),
                    });
                    self.missing.push(MissingRecord {
                        record: format!("Plan {name}"),
                        instruction: "save the plan PDF into the plans folder and pass --plans-dir"
                            .to_string(),
                    });
                    self.rows.push(RecordRow {
                        record: format!("Plan {name}"),
                        file: String::new(),
                        source: "WWDocs plans".to_string(),
                        url: url.to_string(),
                        retrieved_at: self.retrieved_at.to_string(),
                        status: RecordStatus::Missing,
                    });
                }
            }
        }
        copied
    }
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

    fn killington_links() -> ParcelLinks {
        ParcelLinks::for_town("KILLINGTON", "999-999-10001", Some("100/1"))
    }

    fn context(links: ParcelLinks, permit_plan_documents: usize) -> RecordContext {
        RecordContext {
            generated_at: "2026-12-01".to_string(),
            links,
            permit_plan_documents,
        }
    }

    #[test]
    fn copies_the_saved_files_and_writes_five_manifest_lines() {
        let dir = temp_dir("copy");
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
            },
            &context(killington_links(), 0),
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
            fs::read(out.join("records/plans/ww-9-9999-plan.pdf")).expect("plan"),
            b"%PDF plan"
        );
        assert!(!out.join("records/plans/notes.txt").exists());

        assert_eq!(prepared.report.present_count(), 4);
        assert_eq!(prepared.report.missing_count(), 0);
        assert!(prepared.gaps.iter().any(|gap| {
            gap.section == "Records"
                && gap.message.contains("notes.txt")
                && gap.message.contains("not a PDF")
        }));

        let manifest = prepared.report.manifest_csv_string().expect("manifest");
        assert_eq!(manifest.lines().count(), 5);
        assert!(manifest.starts_with("record,file,source,url,retrieved_at,status\n"));
        assert!(manifest.contains("records/plans/ww-9-9999-plan.pdf,WWDocs plans"));
        assert!(!manifest.contains("/Users/"));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn absent_sources_are_missing_rows_with_save_instructions() {
        let dir = temp_dir("missing");
        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources::default(),
            &context(killington_links(), 3),
        )
        .expect("prepare records");

        assert_eq!(prepared.report.rows.len(), 4);
        assert_eq!(prepared.report.present_count(), 0);
        assert_eq!(prepared.report.missing_count(), 4);
        assert!(prepared.report.rows.iter().all(|row| row.file.is_empty()));
        let records: Vec<&str> = prepared
            .report
            .missing
            .iter()
            .map(|record| record.record.as_str())
            .collect();
        assert_eq!(
            records,
            ["Assessor card", "WWDocs project", "Deed index", "Plans"]
        );
        assert!(prepared.report.missing.iter().any(|record| {
            record.record == "Assessor card" && record.instruction.contains("--assessor-pdf")
        }));
        assert!(prepared.report.missing.iter().any(|record| {
            record.record == "Plans" && record.instruction.contains("--plans-dir")
        }));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn no_plans_row_without_a_plans_dir_or_plan_documents() {
        let dir = temp_dir("no-plans");
        let out = dir.join("pack");
        let prepared = prepare_records(
            &out,
            &RecordSources::default(),
            &context(killington_links(), 0),
        )
        .expect("prepare records");

        assert_eq!(prepared.report.rows.len(), 3);
        assert!(prepared.report.rows.iter().all(|row| row.record != "Plans"));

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
    fn killington_links_carry_vgsi_deed_and_the_portal() {
        let links = killington_links();

        assert_eq!(links.span, "999-999-10001");
        assert_eq!(links.vgsi_form.as_deref(), Some("999/999 10001"));
        assert_eq!(links.vgsi_url.as_deref(), Some(VGSI_SEARCH_URL));
        assert_eq!(links.wwdocs_url, WWDOCS_SEARCH_URL);
        assert_eq!(links.wwdocs_search, "999-999-10001");
        assert_eq!(links.deed_url.as_deref(), Some(DEED_SEARCH_URL));
        assert_eq!(links.book_page.as_deref(), Some("100/1"));
        assert_eq!(
            links.permit_portal_url.as_deref(),
            Some("https://us.cloudpermit.com/killington-vt/")
        );
    }

    #[test]
    fn another_town_has_no_vgsi_deed_tenant_or_portal() {
        let links = ParcelLinks::for_town("EXAMPLE", "999-999-10002", None);

        assert!(links.vgsi_url.is_none());
        assert!(links.vgsi_form.is_none());
        assert!(links.deed_url.is_none());
        assert!(links.permit_portal_url.is_none());
        assert_eq!(links.wwdocs_search, "999-999-10002");
        assert_eq!(links.wwdocs_url, WWDOCS_SEARCH_URL);
    }

    #[test]
    fn the_manifest_header_names_the_six_columns() {
        assert_eq!(
            RecordsReport::default()
                .manifest_csv_string()
                .expect("manifest"),
            "record,file,source,url,retrieved_at,status\n"
        );
    }
}
