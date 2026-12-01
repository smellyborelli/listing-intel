//! Saved VTDEC WWDocs pages: wastewater permit status and document folders.
//!
//! The user opens the state search in a browser, saves the result or project
//! page, and the report parses the saved file. This module contains no HTTP
//! client and no source URL: the page is data, never a fetch target.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

use super::{
    clean_text, element_text, first_int, input_value, normalize_date, normalize_span, table_cells,
    table_row_html, table_rows,
};

/// What the report asked WWDocs for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitQuery {
    pub span: String,
    pub address: Option<String>,
    pub town: Option<String>,
}

/// The two answers a saved WWDocs page can give.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermitStatus {
    Found,
    NoneOnFile,
}

impl PermitStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::NoneOnFile => "none_on_file",
        }
    }
}

/// One document row inside a project folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitFile {
    pub folder: Option<String>,
    pub name: String,
    pub size_kb: Option<i64>,
    pub download_url: Option<String>,
    pub view_url: Option<String>,
}

/// One folder and how many documents it holds. Empty folders are kept so the
/// report can say "Installation Certificates 0" rather than omitting it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitFolder {
    pub name: String,
    pub documents: usize,
}

/// One wastewater project on file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitProject {
    pub project_id: String,
    pub town: Option<String>,
    pub owner: Option<String>,
    pub street: Option<String>,
    pub span: Option<String>,
    pub issued: Option<String>,
    pub lot: Option<String>,
    pub description: Option<String>,
    pub folders: Vec<PermitFolder>,
    pub files: Vec<PermitFile>,
    pub installation_certificate_present: bool,
}

impl PermitProject {
    pub fn documents_in(&self, folder: &str) -> usize {
        self.folders
            .iter()
            .filter(|entry| entry.name.eq_ignore_ascii_case(folder))
            .map(|entry| entry.documents)
            .sum()
    }

    pub fn has_installation_certificate(&self) -> bool {
        self.installation_certificate_present
    }
}

/// The parsed answer for one query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermitReport {
    pub queried: PermitQuery,
    pub status: PermitStatus,
    pub projects: Vec<PermitProject>,
}

impl PermitReport {
    pub fn status_label(&self) -> &'static str {
        self.status.as_str()
    }
}

/// Parse a saved WWDocs results page or project page.
///
/// `origin` is the state site origin supplied by the caller; this module never
/// carries a source URL of its own. An empty `query.span` means the live lookup
/// resolved no SPAN, so the page's own SPAN is accepted.
pub fn parse_permit_page(html: &str, query: PermitQuery, origin: &str) -> Result<PermitReport> {
    let origin = origin.trim_end_matches('/');

    if let Some(label) = element_text(html, "body_LabelScannedDocuments")
        && label.contains("Project ID")
    {
        let project = parse_project(html, origin);
        if let Some(found_raw) = project.span.as_deref() {
            let found = normalize_span(found_raw).unwrap_or_else(|| found_raw.to_string());
            if !query.span.trim().is_empty() {
                let expected = normalize_span(&query.span).unwrap_or_else(|| query.span.clone());
                if found != expected {
                    return Err(Error::BadInput(format!(
                        "saved WWDocs page is for SPAN {found}, not {expected}"
                    )));
                }
            }
        }
        return Ok(PermitReport {
            queried: query,
            status: PermitStatus::Found,
            projects: vec![project],
        });
    }

    if let Some(results) = element_text(html, "body_LabelResultsReturned") {
        if results.to_ascii_lowercase().contains("0 records") {
            return Ok(PermitReport {
                queried: query,
                status: PermitStatus::NoneOnFile,
                projects: Vec::new(),
            });
        }
        return Err(Error::BadInput(format!(
            "saved WWDocs page returned records but no project page was supplied: {results}"
        )));
    }

    Err(Error::BadInput(
        "saved page is neither a WWDocs search result nor a project page".to_string(),
    ))
}

fn parse_project(html: &str, origin: &str) -> PermitProject {
    let results = results_row(html);
    let project_id = element_text(html, "body_LabelScannedDocuments")
        .and_then(|label| {
            label
                .split("Project ID:")
                .nth(1)
                .map(str::trim)
                .map(str::to_string)
        })
        .or_else(|| input_value(html, "ctl00$body$HiddenFieldProjectID"))
        .or_else(|| results.as_ref().and_then(|row| row.project_id.clone()))
        .unwrap_or_else(|| "not reported".to_string());

    let (folders, files) = document_rows(html, origin);

    PermitProject {
        project_id,
        town: element_text(html, "body_LabelTown")
            .or_else(|| results.as_ref().and_then(|row| row.town.clone())),
        owner: land_owners(html).or_else(|| results.as_ref().and_then(|row| row.owner.clone())),
        street: element_text(html, "body_LabelStreet")
            .or_else(|| results.as_ref().and_then(|row| row.street.clone())),
        span: results.as_ref().and_then(|row| row.span.clone()),
        issued: results.as_ref().and_then(|row| row.issued.clone()),
        lot: results.as_ref().and_then(|row| row.lot.clone()),
        description: element_text(html, "body_LabelProjectDescription")
            .or_else(|| results.as_ref().and_then(|row| row.description.clone())),
        installation_certificate_present: folders.iter().any(|folder| {
            folder
                .name
                .eq_ignore_ascii_case("Installation Certificates")
                && folder.documents > 0
        }),
        folders,
        files,
    }
}

#[derive(Debug, Default)]
struct ResultsRow {
    project_id: Option<String>,
    town: Option<String>,
    owner: Option<String>,
    street: Option<String>,
    span: Option<String>,
    issued: Option<String>,
    lot: Option<String>,
    description: Option<String>,
}

/// Read the one data row of the results grid by header name, never by index.
fn results_row(html: &str) -> Option<ResultsRow> {
    let rows = table_rows(html, "body_GridViewSearchResults");
    let header = rows.first()?;
    let mut columns = HashMap::new();
    for (index, name) in header.iter().enumerate() {
        columns.insert(name.trim().to_ascii_lowercase(), index);
    }
    let project_index = *columns.get("project id")?;
    let data = rows.iter().skip(1).find(|row| {
        row.get(project_index)
            .is_some_and(|value| !value.trim().is_empty())
    })?;
    let cell = |name: &str| {
        columns
            .get(name)
            .and_then(|index| data.get(*index))
            .map(|value| clean_text(value))
            .filter(|value| !value.is_empty())
    };

    Some(ResultsRow {
        project_id: cell("project id"),
        town: cell("town"),
        owner: cell("land owner names").map(|value| value.replace(',', ", ")),
        street: cell("street"),
        span: cell("span number"),
        issued: cell("permit issued date").and_then(|value| normalize_date(&value)),
        lot: cell("lot name"),
        description: cell("project description"),
    })
}

/// The owner list table, in card order.
fn land_owners(html: &str) -> Option<String> {
    let owners: Vec<String> = table_rows(html, "body_GridViewLandOwners")
        .into_iter()
        .filter_map(|row| row.into_iter().next())
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("land owners"))
        .collect();
    if owners.is_empty() {
        None
    } else {
        Some(owners.join(", "))
    }
}

/// Walk the document table once. A folder row sets the folder for every file
/// row that follows it; the folder's count is the number of those rows.
fn document_rows(html: &str, origin: &str) -> (Vec<PermitFolder>, Vec<PermitFile>) {
    let starting = input_value(html, "ctl00$body$HiddenFieldStartingFolder");
    let mut folders: Vec<PermitFolder> = Vec::new();
    let mut files = Vec::new();

    for row in table_row_html(html, "body_gvDocuments") {
        if row.contains("LinkButtonOpenFolder") {
            if let Some(name) = anchor_text(row, "LinkButtonOpenFolder") {
                folders.push(PermitFolder { name, documents: 0 });
            }
            continue;
        }
        if !row.contains("ImageButtonDownLoad") {
            continue;
        }
        let Some(name) = download_name(row).or_else(|| first_cell(row)) else {
            continue;
        };
        let size_kb = table_cells(row).get(1).and_then(|value| first_int(value));
        let folder = folders.last().map(|folder| folder.name.clone());
        let (download_url, view_url) =
            document_urls(starting.as_deref(), folder.as_deref(), &name, origin);
        if let Some(folder) = folders.last_mut() {
            folder.documents += 1;
        }
        files.push(PermitFile {
            folder,
            name,
            size_kb,
            download_url,
            view_url,
        });
    }

    (folders, files)
}

fn anchor_text(row: &str, id_fragment: &str) -> Option<String> {
    let start = row.find(id_fragment)?;
    let after = &row[start..];
    let open_end = after.find('>')?;
    let content = &after[open_end + 1..];
    let close = content.find("</a>")?;
    let text = clean_text(&content[..close]);
    if text.is_empty() { None } else { Some(text) }
}

fn download_name(row: &str) -> Option<String> {
    let start = row.find("ImageButtonDownLoad")?;
    let after = &row[start..];
    let marker = "alt=\"Down Load File ";
    let alt_start = after.find(marker)?;
    let rest = &after[alt_start + marker.len()..];
    let end = rest.find('"')?;
    let name = clean_text(&rest[..end]);
    if name.is_empty() { None } else { Some(name) }
}

fn first_cell(row: &str) -> Option<String> {
    table_cells(row)
        .into_iter()
        .next()
        .filter(|value| !value.is_empty())
}

fn document_urls(
    starting: Option<&str>,
    folder: Option<&str>,
    name: &str,
    origin: &str,
) -> (Option<String>, Option<String>) {
    let Some(starting) = starting else {
        return (None, None);
    };
    let Some(path) = starting_folder_path(starting) else {
        return (None, None);
    };

    let mut view_segments: Vec<&str> = path.split('/').collect();
    if let Some(folder) = folder {
        view_segments.push(folder);
    }
    view_segments.push(name);
    let view_path = view_segments
        .iter()
        .map(|segment| percent_encode(segment))
        .collect::<Vec<_>>()
        .join("/");
    let view_url = Some(format!("{origin}/{view_path}"));

    let mut up = format!("||vtanr|{}", path.replace('/', "|"));
    if let Some(folder) = folder {
        up.push('|');
        up.push_str(folder);
    }
    up.push('|');
    up.push_str(name);
    let download_url = Some(format!(
        "{origin}/DEC/WWDocs/DownloadFile.aspx?UP={}",
        percent_encode(&up)
    ));

    (download_url, view_url)
}

fn starting_folder_path(value: &str) -> Option<String> {
    let trimmed = value.trim_start_matches('\\');
    let relative = trimmed
        .strip_prefix("vtanr\\")
        .or_else(|| trimmed.strip_prefix("vtanr/"))?;
    let path = relative.replace('\\', "/");
    if path.is_empty() { None } else { Some(path) }
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const ORIGIN: &str = "https://example.test";

    fn fixture(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/town")
            .join(name);
        std::fs::read_to_string(path).expect("fixture")
    }

    fn query(span: &str) -> PermitQuery {
        PermitQuery {
            span: span.to_string(),
            address: None,
            town: None,
        }
    }

    #[test]
    fn a_no_records_page_is_none_on_file() {
        let report =
            parse_permit_page(&fixture("wwdocs-none.html"), query("999-999-10001"), ORIGIN)
                .expect("report");

        assert_eq!(report.status, PermitStatus::NoneOnFile);
        assert_eq!(report.status_label(), "none_on_file");
        assert!(report.projects.is_empty());
        assert_eq!(report.queried.span, "999-999-10001");
    }

    #[test]
    fn parses_the_sample_project_and_fourteen_documents() {
        let report = parse_permit_page(
            &fixture("wwdocs-permit.html"),
            query("999-999-10002"),
            ORIGIN,
        )
        .expect("report");
        let project = &report.projects[0];

        assert_eq!(report.status, PermitStatus::Found);
        assert_eq!(report.projects.len(), 1);
        assert_eq!(project.project_id, "WW-9-9999");
        assert_eq!(project.town.as_deref(), Some("Killington"));
        assert_eq!(project.owner.as_deref(), Some("TEST OWNER, TEST OWNER TWO"));
        assert_eq!(
            project.street.as_deref(),
            Some("2 TEST ROAD, KILLINGTON, VT")
        );
        assert_eq!(project.span.as_deref(), Some("999-999-10002"));
        assert_eq!(project.issued.as_deref(), Some("2021-12-26"));
        assert_eq!(project.lot.as_deref(), Some("X-248"));
        assert!(
            project
                .description
                .as_deref()
                .unwrap()
                .contains("2 bedroom")
        );
        assert_eq!(project.folders.len(), 5);
        assert_eq!(project.files.len(), 14);
        assert_eq!(project.documents_in("Approved Plans"), 2);
        assert_eq!(project.documents_in("Compliance"), 0);
        assert_eq!(project.documents_in("Documents"), 12);
        assert_eq!(project.documents_in("Installation Certificates"), 0);
        assert_eq!(project.documents_in("Reference Plans"), 0);
        assert!(!project.has_installation_certificate());
    }

    #[test]
    fn document_rows_carry_folder_sizes_and_both_urls() {
        let report = parse_permit_page(
            &fixture("wwdocs-permit.html"),
            query("999-999-10002"),
            ORIGIN,
        )
        .expect("report");
        let project = &report.projects[0];
        let plan = project
            .files
            .iter()
            .find(|file| file.name == "WW-9-9999_PLAN_11-10-21-v1.pdf")
            .expect("plan file");

        assert_eq!(plan.folder.as_deref(), Some("Approved Plans"));
        assert_eq!(plan.size_kb, Some(1434));
        assert!(
            plan.download_url
                .as_deref()
                .unwrap()
                .starts_with("https://example.test/DEC/WWDocs/DownloadFile.aspx?UP=")
        );
        assert!(
            plan.download_url
                .as_deref()
                .unwrap()
                .contains("%7C%7Cvtanr%7C")
        );
        assert!(plan.download_url.as_deref().unwrap().contains("%20Plans"));
        assert_eq!(
            plan.view_url.as_deref(),
            Some(
                "https://example.test/PubDocs/DEC/WWDocs/Regional-Imaging/WW/WW-3/WW-3-3201_thru_WW-3-3400/WW-9-9999/Approved%20Plans/WW-9-9999_PLAN_11-10-21-v1.pdf"
            )
        );
    }

    #[test]
    fn a_project_page_for_another_span_is_a_named_error() {
        let error = parse_permit_page(
            &fixture("wwdocs-permit.html"),
            query("999-999-10001"),
            ORIGIN,
        )
        .unwrap_err();

        assert!(matches!(error, Error::BadInput(_)));
        let message = error.to_string();
        assert!(message.contains("999-999-10002"));
        assert!(message.contains("999-999-10001"));
    }

    #[test]
    fn an_empty_expectation_accepts_the_project_page() {
        let report =
            parse_permit_page(&fixture("wwdocs-permit.html"), query(""), ORIGIN).expect("report");

        assert_eq!(report.projects[0].span.as_deref(), Some("999-999-10002"));
    }

    #[test]
    fn a_page_that_is_neither_form_nor_project_is_an_error() {
        let error = parse_permit_page("<html></html>", query("999-999-10001"), ORIGIN).unwrap_err();

        assert!(matches!(error, Error::BadInput(_)));
        assert!(error.to_string().contains("neither"));
    }
}
