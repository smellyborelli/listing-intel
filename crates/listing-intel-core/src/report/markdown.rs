//! Markdown rendering for the property research pack.

use std::fmt::Write as _;

use crate::offline::Bucket;
use crate::report::{
    ParcelLinks, RecordCategory, ReportData, deal_sheet_rows, market_area, market_county,
    market_date, market_gap_sentence, market_metric_label, market_source, market_sources,
    market_value, market_yoy, money, money_float, trim_number,
};
use crate::town::assessor::AssessorCard;
use crate::town::permits::{PermitProject, PermitStatus};
use crate::town::{LAND_SURVEY_URL, PARCEL_VIEWER_URL};

/// Render the whole pack as Markdown.
pub fn render(data: &ReportData) -> String {
    let mut out = String::new();

    let _ = writeln!(out, "# Property research pack");
    out.push('\n');
    let _ = writeln!(out, "**Address:** {}", data.address);
    let _ = writeln!(out, "**Generated:** {}", data.generated_at);
    let _ = writeln!(
        out,
        "**ZIP:** {}",
        data.zip.as_deref().unwrap_or("not given")
    );
    out.push('\n');

    section_deal_sheet(&mut out, data);
    section_subject(&mut out, data, data.parcel_retrieved_at.as_deref());
    section_reappraisal(&mut out, data);
    section_town(&mut out, data);
    section_town_text(&mut out, data);
    section_assessor(&mut out, data);
    section_sales(&mut out, data);
    section_deed(&mut out, data);
    section_permits(&mut out, data);
    section_records(&mut out, data);
    section_comps(&mut out, data);
    section_active_comps(&mut out, data);
    section_rentals(&mut out, data);
    section_market(&mut out, data);
    section_build(&mut out, data);
    section_flood(&mut out, data);
    section_offline(&mut out, data);
    section_sources(&mut out, data);
    section_limits(&mut out);

    out
}

fn section_deal_sheet(out: &mut String, data: &ReportData) {
    out.push_str("## Deal sheet\n\n");
    table(out, &["Item", "Value", "Source"], &deal_sheet_rows(data));
}

fn section_records(out: &mut String, data: &ReportData) {
    out.push_str("## Records\n\n");
    out.push_str("Folder: `records/`. Manifest: `records/manifest.csv`.\n\n");
    let links = data.parcel_links();

    match &data.records {
        Some(records) => {
            let mut sorted: Vec<&crate::report::RecordRow> = records.rows.iter().collect();
            sorted.sort_by_key(|row| row.category);
            let rows: Vec<Vec<String>> = sorted
                .iter()
                .map(|row| {
                    vec![
                        row.category.label().to_string(),
                        row.display.clone(),
                        if row.file.is_empty() {
                            "not saved".to_string()
                        } else {
                            row.file.clone()
                        },
                        row.source.clone(),
                        row.status.label().to_string(),
                    ]
                })
                .collect();
            table(
                out,
                &["Category", "Record", "File", "Source", "Status"],
                &rows,
            );
            let text_extracts = records
                .rows
                .iter()
                .filter(|row| row.source == "text extract")
                .count();
            let _ = writeln!(out, "Text extracts: {text_extracts} files");
            out.push('\n');

            if records.missing.is_empty() {
                out.push_str("**Missing:** none.\n\n");
            } else {
                out.push_str("**Missing:**\n\n");
                for category in RecordCategory::ALL {
                    for record in records
                        .missing
                        .iter()
                        .filter(|record| record.category == category)
                    {
                        let _ = writeln!(
                            out,
                            "- {}: {} — {}",
                            category.label(),
                            record.display,
                            record.instruction
                        );
                    }
                }
                out.push('\n');
            }
        }
        None => out.push_str("No record staging ran. See `records/manifest.csv`.\n\n"),
    }

    records_links(out, &links);
    gaps_for(out, data, "Records");
}

fn records_links(out: &mut String, links: &ParcelLinks) {
    out.push_str("### Links\n\n");
    if !links.span.is_empty() {
        let _ = writeln!(
            out,
            "- [Vermont Parcel Viewer]({PARCEL_VIEWER_URL}) — Search SPAN {} (the viewer has no documented deep link).",
            links.span
        );
        if let (Some(url), Some(form)) = (&links.vgsi_url, &links.vgsi_form) {
            let _ = writeln!(out, "- [VGSI card]({url}) — Mblu {form}.");
        }
        let _ = writeln!(
            out,
            "- [WWDocs]({}) — SPAN {}.",
            links.wwdocs_url, links.wwdocs_search
        );
        if let Some(url) = &links.deed_url {
            let book_page = links
                .book_page
                .as_deref()
                .map(|value| format!("Book/page {value}"))
                .unwrap_or_else(|| "search by owner or address".to_string());
            let _ = writeln!(out, "- [RECORDhub]({url}) — {book_page}.");
        }
        let _ = writeln!(
            out,
            "- [Vermont Land Survey Library]({LAND_SURVEY_URL}) — search the town and address for recorded surveys."
        );
    }
    if let Some(url) = &links.permit_portal_url {
        let _ = writeln!(out, "- [Town permit portal]({url}).");
    }
    out.push('\n');
}

fn section_subject(out: &mut String, data: &ReportData, date: Option<&str>) {
    out.push_str("## Subject\n\n");
    match &data.parcel {
        Some(parcel) => {
            let date = date.unwrap_or(&data.generated_at);
            let mut rows = vec![
                sourced_row("Address", &parcel.address, "VCGI parcels", date),
                sourced_row("SPAN", &parcel.span, "VCGI parcels", date),
                sourced_row("Town", &parcel.town, "VCGI parcels", date),
            ];
            match &data.town {
                Some(town) => {
                    let source = format!("Killington grand list {}", town.current.year);
                    let town_date = town.current.retrieved_at.as_str();
                    rows.push(sourced_row(
                        "Owner of record",
                        &town.current.owner,
                        &source,
                        town_date,
                    ));
                    rows.push(sourced_row(
                        "Acreage",
                        &town
                            .current
                            .acres
                            .map(trim_number)
                            .unwrap_or_else(|| "not reported".to_string()),
                        &source,
                        town_date,
                    ));
                    rows.push(sourced_row(
                        "Parcel #",
                        &town.current.parcel_no,
                        &source,
                        town_date,
                    ));
                    rows.push(sourced_row(
                        "Assessed value",
                        &town
                            .current
                            .assessed
                            .map(money)
                            .unwrap_or_else(|| "not reported".to_string()),
                        &source,
                        town_date,
                    ));
                    rows.push(sourced_row(
                        "Homestead value",
                        &town
                            .current
                            .homestead
                            .map(money)
                            .unwrap_or_else(|| "not reported".to_string()),
                        &source,
                        town_date,
                    ));
                    rows.push(sourced_row(
                        "Grand list year",
                        &town.current.year.to_string(),
                        &source,
                        town_date,
                    ));
                    if parcel.total_value == Some(0)
                        && town.current.assessed.is_some_and(|value| value != 0)
                    {
                        rows.push(sourced_row(
                            "VCGI value",
                            "$0 (stale)",
                            "VCGI parcels",
                            date,
                        ));
                    }
                }
                None => {
                    rows.push(sourced_row(
                        "Owner of record",
                        parcel.owner.as_deref().unwrap_or("not reported"),
                        "VCGI parcels",
                        date,
                    ));
                    rows.push(sourced_row(
                        "Acreage",
                        &parcel
                            .acres
                            .map(trim_number)
                            .unwrap_or_else(|| "not reported".to_string()),
                        "VCGI parcels",
                        date,
                    ));
                    rows.push(sourced_row(
                        "Land value",
                        &parcel
                            .land_value
                            .map(money)
                            .unwrap_or_else(|| "not reported".to_string()),
                        "VCGI parcels",
                        date,
                    ));
                    rows.push(sourced_row(
                        "Improvement value",
                        &parcel
                            .improvement_value
                            .map(money)
                            .unwrap_or_else(|| "not reported".to_string()),
                        "VCGI parcels",
                        date,
                    ));
                    rows.push(sourced_row(
                        "Total value",
                        &parcel
                            .total_value
                            .map(money)
                            .unwrap_or_else(|| "not reported".to_string()),
                        "VCGI parcels",
                        date,
                    ));
                    rows.push(sourced_row(
                        "Grand list year",
                        &parcel
                            .gl_year
                            .map(|year| year.to_string())
                            .unwrap_or_else(|| "not reported".to_string()),
                        "VCGI parcels",
                        date,
                    ));
                }
            }
            table(out, &["Field", "Value", "Source", "Retrieved"], &rows);
        }
        None => {
            out.push_str("No parcel record was returned for this address. See the gaps below.\n\n");
        }
    }
    gaps_for(out, data, "Subject");
}

fn section_reappraisal(out: &mut String, data: &ReportData) {
    let Some(town) = &data.town else {
        return;
    };
    let Some(prior) = &town.prior else {
        return;
    };
    let (Some(previous), Some(current)) = (prior.assessed, town.current.assessed) else {
        return;
    };
    if previous == current {
        return;
    }
    let delta = town.assessed_delta_pct.unwrap_or(0.0);
    out.push_str("## Reappraisal\n\n");
    let _ = writeln!(
        out,
        "Killington completed a {} reappraisal. The assessment moved from ${} to ${} ({delta:+.1}%). Compare tax, not rate.\n",
        town.current.year,
        money(previous),
        money(current)
    );
}

fn section_town(out: &mut String, data: &ReportData) {
    let Some(town) = &data.town else {
        gaps_for(out, data, "Town assessment and tax");
        return;
    };
    out.push_str("## Town assessment and tax\n\n");
    let rows = town_rows(town, &data.generated_at);
    table(out, &["Field", "Value", "Source", "Retrieved"], &rows);
    if !town.conflicts.is_empty() {
        out.push_str("Conflicts shown, not resolved:\n\n");
        for conflict in &town.conflicts {
            let _ = writeln!(out, "- {conflict}");
        }
        out.push('\n');
    }
    gaps_for(out, data, "Town assessment and tax");
}

fn section_town_text(out: &mut String, data: &ReportData) {
    if data.town_text.is_empty() {
        return;
    }
    let total = data.town_text.len();
    let matched_warrants = data
        .town_text
        .iter()
        .filter(|document| document.label.starts_with("Tax warrant") && document.matched)
        .count();
    let mut documents: Vec<&crate::report::TownText> = data.town_text.iter().collect();
    documents.sort_by_key(|document| town_text_priority(&document.label));
    let documents: Vec<&crate::report::TownText> = documents
        .into_iter()
        .filter(|document| !document.label.starts_with("Tax warrant") || document.matched)
        .collect();
    if documents.is_empty() {
        return;
    }

    out.push_str("## Town documents (text)\n\n");
    if matched_warrants > 0 {
        let _ = writeln!(
            out,
            "Source: `records/town/text/`. {total} text files; {matched_warrants} warrant pages matched.\n"
        );
    } else {
        let _ = writeln!(out, "Source: `records/town/text/`. {total} text files.\n");
    }
    for document in documents {
        let _ = writeln!(out, "### {}\n", document.label);
        out.push_str("```text\n");
        out.push_str(&document.excerpt);
        out.push_str("\n```\n\n");
        let _ = writeln!(
            out,
            "Full text: {} ({} lines, {})\n",
            document.file,
            document.lines,
            if document.matched {
                "matched"
            } else {
                "no match"
            }
        );
    }
}

fn town_text_priority(label: &str) -> u8 {
    if label.starts_with("Grand list") {
        0
    } else if label.starts_with("Tax rates") {
        1
    } else if label.starts_with("Tax warrant") {
        2
    } else {
        3
    }
}

fn town_rows(town: &crate::town::TownRecord, generated_at: &str) -> Vec<Vec<String>> {
    let current_source = format!("Killington grand list {}", town.current.year);
    let current_date = town.current.retrieved_at.as_str();
    let prior = town.prior.as_ref();
    let prior_source = prior
        .map(|row| format!("Killington grand list {}", row.year))
        .unwrap_or_else(|| "Killington grand list".to_string());
    let prior_date = prior
        .map(|row| row.retrieved_at.as_str())
        .unwrap_or(generated_at);
    let tax_date = town
        .sources
        .iter()
        .find(|source| source.name == "Killington tax rates")
        .map(|source| source.retrieved_at.as_str())
        .unwrap_or(generated_at);
    let tax_source = "Killington tax rates";
    let class = match prior.and_then(|row| row.cat) {
        Some(cat) => format!("{} (CAT {cat})", town.class),
        None => town.class.clone(),
    };
    let resident_label = format!("FY{} rate, resident", town.rates.fy);
    let nonresident_label = format!("FY{} rate, non-resident", town.rates.fy);

    vec![
        sourced_row(
            "Grand list year",
            &town.current.year.to_string(),
            &current_source,
            current_date,
        ),
        sourced_row(
            "Assessed value",
            &town
                .current
                .assessed
                .map(money)
                .unwrap_or_else(|| "not reported".to_string()),
            &current_source,
            current_date,
        ),
        sourced_row(
            "Homestead value",
            &town
                .current
                .homestead
                .map(money)
                .unwrap_or_else(|| "not reported".to_string()),
            &current_source,
            current_date,
        ),
        sourced_row(
            "Acreage",
            &town
                .current
                .acres
                .map(trim_number)
                .unwrap_or_else(|| "not reported".to_string()),
            &current_source,
            current_date,
        ),
        sourced_row(
            "Parcel #",
            &town.current.parcel_no,
            &current_source,
            current_date,
        ),
        sourced_row(
            "Prior year assessed",
            &prior
                .and_then(|row| row.assessed)
                .map(money)
                .unwrap_or_else(|| "not reported".to_string()),
            &prior_source,
            prior_date,
        ),
        sourced_row(
            "Prior total tax",
            &money_float(town.prior_tax),
            &prior_source,
            prior_date,
        ),
        sourced_row(
            &resident_label,
            &format!("{:.4}", town.rates.resident),
            tax_source,
            tax_date,
        ),
        sourced_row(
            &nonresident_label,
            &format!("{:.4}", town.rates.nonresident),
            tax_source,
            tax_date,
        ),
        sourced_row(
            "Resident annual estimate",
            &money_float(town.resident_estimate),
            tax_source,
            tax_date,
        ),
        sourced_row(
            "Non-resident annual estimate",
            &money_float(town.nonresident_estimate),
            tax_source,
            tax_date,
        ),
        sourced_row("Class used (prior CAT)", &class, tax_source, tax_date),
        sourced_row(
            "Tax change at that class",
            &town
                .tax_delta_pct
                .map(|value| format!("{value:+.1}%"))
                .unwrap_or_else(|| "not reported".to_string()),
            tax_source,
            tax_date,
        ),
    ]
}

fn section_assessor(out: &mut String, data: &ReportData) {
    out.push_str("## Assessor card\n\n");
    match &data.assessor {
        Some(card) => {
            let date = data.generated_at.as_str();
            let source = "VGSI assessor card";
            let rows = vec![
                sourced_row("Owner", &text(card.owner.as_deref()), source, date),
                sourced_row("Location", &text(card.location.as_deref()), source, date),
                sourced_row("Use", &text(card.use_description.as_deref()), source, date),
                sourced_row("Year built", &integer(card.year_built), source, date),
                sourced_row(
                    "Living area",
                    &card
                        .living_area_sqft
                        .map(|area| format!("{area} sqft"))
                        .unwrap_or_else(|| "not reported".to_string()),
                    source,
                    date,
                ),
                sourced_row(
                    "Stories",
                    &card
                        .stories
                        .map(trim_number)
                        .unwrap_or_else(|| "not reported".to_string()),
                    source,
                    date,
                ),
                sourced_row("Style", &text(card.style.as_deref()), source, date),
                sourced_row("Bedrooms", &integer(card.bedrooms), source, date),
                sourced_row("Full baths", &integer(card.baths_full), source, date),
                sourced_row("Half baths", &integer(card.baths_half), source, date),
                sourced_row("Heating", &text(card.heating().as_deref()), source, date),
                sourced_row("Basement", &text(card.basement.as_deref()), source, date),
                sourced_row("Garage", &text(card.garage.as_deref()), source, date),
                sourced_row(
                    "Acres",
                    &card
                        .acres
                        .map(trim_number)
                        .unwrap_or_else(|| "not reported".to_string()),
                    source,
                    date,
                ),
                sourced_row("Land value", &dollar(card.land_value), source, date),
                sourced_row("Building value", &dollar(card.building_value), source, date),
                sourced_row("Total value", &dollar(card.total_value), source, date),
                sourced_row(
                    "Valuation year",
                    &integer(card.valuation_year),
                    source,
                    date,
                ),
                sourced_row("Deed book/page", &assessor_deed(card), source, date),
            ];
            table(out, &["Field", "Value", "Source", "Retrieved"], &rows);

            let conflicts = assessor_conflicts(card, data);
            if !conflicts.is_empty() {
                out.push_str("Conflicts shown, not resolved:\n\n");
                for conflict in &conflicts {
                    let _ = writeln!(out, "- {conflict}");
                }
                out.push('\n');
            }

            if !card.sales.is_empty() {
                let sales: Vec<Vec<String>> = card
                    .sales
                    .iter()
                    .map(|sale| {
                        vec![
                            text(sale.owner.as_deref()),
                            dollar(sale.price),
                            text(sale.certificate.as_deref()),
                            text(sale.book_page.as_deref()),
                            text(sale.instrument.as_deref()),
                            text(sale.sale_date.as_deref()),
                        ]
                    })
                    .collect();
                table(
                    out,
                    &[
                        "Owner",
                        "Price",
                        "Certificate",
                        "Book & page",
                        "Instrument",
                        "Sale date",
                    ],
                    &sales,
                );
            }
        }
        None => {
            if data.assessor_paste.is_some() {
                out.push_str("The saved assessor page could not be read. See the gaps below.\n\n");
            } else {
                out.push_str("No saved assessor card was supplied. See the gaps below.\n\n");
            }
        }
    }
    gaps_for(out, data, "Assessor card");
}

fn assessor_deed(card: &AssessorCard) -> String {
    match (&card.book, &card.page) {
        (Some(book), Some(page)) => format!("{book}/{page}"),
        (Some(book), None) => book.clone(),
        (None, Some(page)) => page.clone(),
        (None, None) => "not reported".to_string(),
    }
}

/// VGSI and VCGI disagree on acres and deed book/page. Both are shown; the
/// VCGI values in the Subject section are never overwritten.
fn assessor_conflicts(card: &AssessorCard, data: &ReportData) -> Vec<String> {
    let mut conflicts = Vec::new();
    if let (Some(assessor), Some(vcgi)) = (
        card.acres,
        data.parcel.as_ref().and_then(|parcel| parcel.acres),
    ) && (assessor - vcgi).abs() > 0.01
    {
        conflicts.push(format!(
            "Acreage: VGSI {} ac vs VCGI {} ac",
            trim_number(assessor),
            trim_number(vcgi)
        ));
    }
    if let (Some(book), Some(page)) = (&card.book, &card.page)
        && let Some(vcgi) = latest_deed(data)
    {
        let assessor = format!("{book}/{page}");
        if assessor != vcgi {
            conflicts.push(format!("Deed book/page: VGSI {assessor} vs VCGI {vcgi}"));
        }
    }
    conflicts
}

fn latest_deed_transfer(data: &ReportData) -> Option<&crate::types::Transfer> {
    data.transfers
        .iter()
        .filter(|transfer| transfer.deed_book.is_some() && transfer.deed_page.is_some())
        .max_by(|left, right| left.close_date.cmp(&right.close_date))
}

fn latest_deed(data: &ReportData) -> Option<String> {
    let mut transfers: Vec<&crate::types::Transfer> = data
        .transfers
        .iter()
        .filter(|transfer| transfer.deed_book.is_some() && transfer.deed_page.is_some())
        .collect();
    transfers.sort_by(|left, right| right.close_date.cmp(&left.close_date));
    transfers.first().map(|transfer| {
        format!(
            "{}/{}",
            transfer.deed_book.as_deref().unwrap_or_default(),
            transfer.deed_page.as_deref().unwrap_or_default()
        )
    })
}

fn section_permits(out: &mut String, data: &ReportData) {
    out.push_str("## Permits and plans\n\n");
    match &data.permits {
        Some(report) => match report.status {
            PermitStatus::NoneOnFile => {
                let _ = writeln!(
                    out,
                    "State wastewater (VTDEC WWDocs), SPAN {}: No wastewater permit on file for this SPAN.\n",
                    report.queried.span
                );
            }
            PermitStatus::Found => {
                let _ = writeln!(
                    out,
                    "State wastewater (VTDEC WWDocs), SPAN {}: {} permit(s) on file.\n",
                    report.queried.span,
                    report.projects.len()
                );
                for project in &report.projects {
                    project_markdown(out, project);
                }
            }
        },
        None => {
            if data.permits_paste.is_some() {
                out.push_str("The saved WWDocs page could not be read. See the gaps below.\n\n");
            } else {
                out.push_str("No saved WWDocs page was supplied. See the gaps below.\n\n");
            }
        }
    }
    gaps_for(out, data, "Permits and plans");
}

fn project_markdown(out: &mut String, project: &PermitProject) {
    let _ = writeln!(out, "### {}\n", project.project_id);
    let rows = vec![
        vec!["Town".to_string(), text(project.town.as_deref())],
        vec!["Owner".to_string(), text(project.owner.as_deref())],
        vec!["Street".to_string(), text(project.street.as_deref())],
        vec!["SPAN".to_string(), text(project.span.as_deref())],
        vec!["Issued".to_string(), text(project.issued.as_deref())],
        vec!["Lot".to_string(), text(project.lot.as_deref())],
        vec![
            "Description".to_string(),
            text(project.description.as_deref()),
        ],
    ];
    table(out, &["Field", "Value"], &rows);

    let folders = project
        .folders
        .iter()
        .map(|folder| format!("{} {}", folder.name, folder.documents))
        .collect::<Vec<_>>()
        .join(", ");
    let certificate = if project.installation_certificate_present {
        "present"
    } else {
        "absent"
    };
    let _ = writeln!(
        out,
        "Documents: {} total ({}); {} approved plans; installation certificate {}.\n",
        project.files.len(),
        folders,
        project.documents_in("Approved Plans"),
        certificate
    );

    if !project.files.is_empty() {
        let rows: Vec<Vec<String>> = project
            .files
            .iter()
            .map(|file| {
                vec![
                    text(file.folder.as_deref()),
                    file.name.clone(),
                    integer(file.size_kb),
                    text(file.download_url.as_deref()),
                    text(file.view_url.as_deref()),
                ]
            })
            .collect();
        table(
            out,
            &["Folder", "Document", "Size (KB)", "Download", "View"],
            &rows,
        );
    }
}

fn text(value: Option<&str>) -> String {
    value.unwrap_or("not reported").to_string()
}

fn integer(value: Option<i64>) -> String {
    value
        .map(|value| value.to_string())
        .unwrap_or_else(|| "not reported".to_string())
}

fn dollar(value: Option<i64>) -> String {
    value
        .map(money)
        .unwrap_or_else(|| "not reported".to_string())
}

fn sourced_row(label: &str, value: &str, source: &str, date: &str) -> Vec<String> {
    vec![
        label.to_string(),
        value.to_string(),
        source.to_string(),
        date.to_string(),
    ]
}

fn section_sales(out: &mut String, data: &ReportData) {
    out.push_str("## Sale history\n\n");
    if data.transfers.is_empty() {
        out.push_str("No recorded transfers were found for the parcel.\n\n");
    } else {
        let date = data
            .transfers_retrieved_at
            .as_deref()
            .unwrap_or(&data.generated_at);
        let rows: Vec<Vec<String>> = data
            .transfers
            .iter()
            .map(|transfer| {
                let is_ptt = transfer.source == "ptt";
                vec![
                    transfer
                        .close_date
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                    transfer
                        .price
                        .map(|price| format!("${}", money(price as i64)))
                        .unwrap_or_else(|| "not reported".to_string()),
                    deed(transfer),
                    transfer
                        .exemption
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                    if is_ptt {
                        "Vermont PTT".to_string()
                    } else {
                        "VCGI transfers".to_string()
                    },
                    if is_ptt {
                        data.generated_at.clone()
                    } else {
                        date.to_string()
                    },
                ]
            })
            .collect();
        table(
            out,
            &[
                "Close date",
                "Price",
                "Deed",
                "Exemption",
                "Source",
                "Retrieved",
            ],
            &rows,
        );
    }
    gaps_for(out, data, "Sale history");
}

fn section_deed(out: &mut String, data: &ReportData) {
    out.push_str("## Deed index\n\n");
    let town = data
        .parcel
        .as_ref()
        .map(|parcel| parcel.town.as_str())
        .unwrap_or("this town");
    let recorded = latest_deed_transfer(data)
        .map(|transfer| {
            let date = transfer
                .close_date
                .as_deref()
                .unwrap_or("date not reported");
            let price = transfer
                .price
                .map(|price| format!("${}", money(price as i64)))
                .unwrap_or_else(|| "price not reported".to_string());
            format!("{} ({date}, {price})", deed(transfer))
        })
        .unwrap_or_else(|| {
            "The recorded deed is not in the VCGI transfer set, so the card cannot name it."
                .to_string()
        });

    match &data.deed {
        Some(deed) if deed.status == crate::town::deed::DeedStatus::Queried => {
            let _ = writeln!(
                out,
                "Source: {}. Index coverage {} to {} is the portal's published coverage; re-check it before relying on a missing instrument. Retrieved {}.\n",
                deed.source, deed.coverage_from, deed.coverage_thru, deed.retrieved_at
            );
            let rows: Vec<Vec<String>> = deed
                .rows
                .iter()
                .map(|row| {
                    vec![
                        row.date.clone(),
                        row.instrument.clone(),
                        text(row.party_one.as_deref()),
                        text(row.party_two.as_deref()),
                        text(row.description.as_deref()),
                        row.book_page.clone(),
                        row.scan_pages
                            .map(|pages| pages.to_string())
                            .unwrap_or_else(|| "not reported".to_string()),
                    ]
                })
                .collect();
            table(
                out,
                &[
                    "Date",
                    "Type",
                    "Party one",
                    "Party two",
                    "Description",
                    "Book/Page",
                    "Scan pages",
                ],
                &rows,
            );
            if latest_deed_transfer(data).is_none() {
                let _ = writeln!(out, "{recorded}\n");
            }
        }
        Some(deed) => {
            if deed.coverage_from.is_empty() || deed.coverage_thru.is_empty() {
                let _ = writeln!(
                    out,
                    "Not queried. No RECORDhub deed index is configured for {town}. The town clerk handles land records.\n"
                );
            } else {
                let _ = writeln!(
                    out,
                    "Not queried. RECORDhub Killington needs a free account; the index is free and images are paid. Deed {recorded} is within coverage {} to {}.\n",
                    deed.coverage_from, deed.coverage_thru
                );
            }
        }
        None => {
            if data.deed_paste.is_some() {
                out.push_str("The deed paste could not be read. See the gaps below.\n\n");
            } else {
                out.push_str(
                    "Not queried. No RECORDhub deed index was supplied. Run `cards` for the book/page and paste the index rows.\n\n",
                );
            }
        }
    }
    gaps_for(out, data, "Deed index");
}

fn section_comps(out: &mut String, data: &ReportData) {
    out.push_str("## Comps\n\n");
    match &data.comps {
        Some(comps) => {
            let date = data
                .comps_retrieved_at
                .as_deref()
                .unwrap_or(&data.generated_at);
            let source = "MLS CSV (licensed)";
            let _ = writeln!(
                out,
                "Source: {source} export at `{}`. Retrieved {date}.",
                data.csv_path.as_deref().unwrap_or("not reported")
            );
            let _ = writeln!(
                out,
                "Read {}. Kept {}. Excluded for status: {}. Excluded for a zero price: {}. Out of window: {}. Duplicates dropped: {}.",
                comps.counts.read,
                comps.counts.kept,
                comps.counts.excluded_status,
                comps.counts.excluded_zero_price,
                comps.counts.excluded_out_of_window,
                comps.counts.dropped_duplicate
            );
            out.push('\n');

            let stats = &comps.stats;
            let stat_rows = vec![
                stat_row(
                    "Median close price",
                    money_float(stats.median_price),
                    source,
                    date,
                ),
                stat_row(
                    "Mean close price",
                    money_float(stats.mean_price),
                    source,
                    date,
                ),
                stat_row(
                    "Median price per square foot",
                    money_float(stats.median_price_per_sqft),
                    source,
                    date,
                ),
                stat_row(
                    "Median days on market",
                    number(stats.median_dom),
                    source,
                    date,
                ),
                stat_row(
                    "Median sold/list",
                    ratio(stats.median_list_to_sale_ratio),
                    source,
                    date,
                ),
            ];
            table(out, &["Figure", "Value", "Source", "Retrieved"], &stat_rows);

            if comps.comps.is_empty() {
                out.push_str("No sold comps reached the comp set.\n\n");
            } else {
                let rows: Vec<Vec<String>> = comps
                    .comps
                    .iter()
                    .map(|comp| {
                        let price_per_sqft = comp
                            .comp
                            .sqft
                            .filter(|sqft| *sqft > 0.0)
                            .map(|sqft| money_float(Some(comp.comp.close_price / sqft)))
                            .unwrap_or_else(|| "not reported".to_string());
                        let sold_to_list = comp
                            .comp
                            .list_price
                            .filter(|list| *list > 0.0)
                            .map(|list| format!("{:.2}", comp.comp.close_price / list))
                            .unwrap_or_else(|| "not reported".to_string());
                        vec![
                            comp.comp.address.clone(),
                            comp.comp
                                .close_date
                                .clone()
                                .unwrap_or_else(|| "not reported".to_string()),
                            format!("${}", money(comp.comp.close_price as i64)),
                            price_per_sqft,
                            comp.comp
                                .beds
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.comp
                                .baths
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.comp
                                .sqft
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.comp
                                .dom
                                .map(|dom| dom.to_string())
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.comp
                                .list_price
                                .map(|price| format!("${}", money(price as i64)))
                                .unwrap_or_else(|| "not reported".to_string()),
                            sold_to_list,
                            comp.comp
                                .year_built
                                .map(|year| year.to_string())
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.comp
                                .lot_acres
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            text(comp.comp.property_type.as_deref()),
                            source.to_string(),
                            date.to_string(),
                        ]
                    })
                    .collect();
                table(
                    out,
                    &[
                        "Address",
                        "Close date",
                        "Price",
                        "$/sqft",
                        "Beds",
                        "Baths",
                        "Sqft",
                        "DOM",
                        "List price",
                        "Sold/list",
                        "Year",
                        "Lot",
                        "Type",
                        "Source",
                        "Retrieved",
                    ],
                    &rows,
                );
            }

            if let (Some(low), Some(high), Some(median)) = (
                stats.lower_quartile_size_adjusted_price,
                stats.upper_quartile_size_adjusted_price,
                stats.median_size_adjusted_price,
            ) {
                let _ = writeln!(
                    out,
                    "Suggested range (size-only): {} – {}; median {}. Not adjusted for condition, view, water, lot, or time; the agent must review.\n",
                    money_float(Some(low)),
                    money_float(Some(high)),
                    money_float(Some(median))
                );
            }

            for gap in &comps.gaps {
                let _ = writeln!(out, "- {}", gap.message);
            }
            if !comps.gaps.is_empty() {
                out.push('\n');
            }
        }
        None => out.push_str("No comps were read. See the gaps below.\n\n"),
    }
    gaps_for(out, data, "Comps");
    if data.comps.is_some() && data.active_comps.is_some() {
        out.push_str(CMA_REVIEW);
    } else {
        out.push_str(FULL_CMA);
    }
}

/// What to review once both exports are in.
const CMA_REVIEW: &str = "### CMA review\n\
The sold and active data are in. The range is size-only; review condition, view, water, lot, and time, and compare the active list prices before setting a price.\n\n";

/// The prompt for everything the public record cannot supply.
const FULL_CMA: &str = "### Full CMA\n\
The public record is not a CMA. To complete one, provide:\n\
- PrimeMLS sold export, last 12–24 months, CSV.\n\
- PrimeMLS active/pending export.\n\
- Subject beds, baths, sqft, year, lot; condition and updates; view, water, frontage; any comps to exclude (family, non-arm's-length, unpermitted).\n\
Export steps: docs/mls-export.md.\n\
Rerun: report --address \"<address>\" --csv solds.csv --active-csv actives.csv --subject-sqft <sqft> --desktop\n\n";

fn section_active_comps(out: &mut String, data: &ReportData) {
    let failed = data
        .gaps
        .iter()
        .any(|gap| gap.section == "Active competition");
    if data.active_comps.is_none() && !failed {
        return;
    }
    let Some(active) = &data.active_comps else {
        out.push_str("## Active competition\n\n");
        out.push_str("No active comps were read. See the gaps below.\n\n");
        gaps_for(out, data, "Active competition");
        return;
    };
    let date = data
        .active_comps_retrieved_at
        .as_deref()
        .unwrap_or(&data.generated_at);
    out.push_str("## Active competition\n\n");
    let _ = writeln!(
        out,
        "Source: MLS active/pending CSV export. Retrieved {date}."
    );
    let _ = writeln!(
        out,
        "Read {}. Kept {}. Excluded for status: {}. Excluded for a zero list price: {}. Duplicates dropped: {}.\n",
        active.counts.read,
        active.counts.kept,
        active.counts.excluded_status,
        active.counts.excluded_zero_price,
        active.counts.dropped_duplicate
    );

    let stats = &active.stats;
    let _ = writeln!(
        out,
        "Count {}; median list price {}; median $/sqft {}; median DOM {}.\n",
        stats.count,
        money_float(stats.median_list_price),
        money_float(stats.median_price_per_sqft),
        number(stats.median_dom)
    );

    if active.comps.is_empty() {
        out.push_str("No active or pending listings reached the set.\n\n");
    } else {
        let rows: Vec<Vec<String>> = active
            .comps
            .iter()
            .map(|comp| {
                let price_per_sqft = comp
                    .list_price
                    .zip(comp.sqft)
                    .filter(|(_, sqft)| *sqft > 0.0)
                    .map(|(list, sqft)| money_float(Some(list / sqft)))
                    .unwrap_or_else(|| "not reported".to_string());
                vec![
                    comp.address.clone(),
                    comp.listing_date
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                    comp.list_price
                        .map(|price| format!("${}", money(price as i64)))
                        .unwrap_or_else(|| "not reported".to_string()),
                    price_per_sqft,
                    comp.beds
                        .map(trim_number)
                        .unwrap_or_else(|| "not reported".to_string()),
                    comp.baths
                        .map(trim_number)
                        .unwrap_or_else(|| "not reported".to_string()),
                    comp.sqft
                        .map(trim_number)
                        .unwrap_or_else(|| "not reported".to_string()),
                    comp.dom
                        .map(|dom| dom.to_string())
                        .unwrap_or_else(|| "not reported".to_string()),
                    comp.property_type
                        .clone()
                        .unwrap_or_else(|| "not reported".to_string()),
                ]
            })
            .collect();
        table(
            out,
            &[
                "Address",
                "Listing date",
                "List price",
                "$/sqft",
                "Beds",
                "Baths",
                "Sqft",
                "DOM",
                "Type",
            ],
            &rows,
        );
    }

    for gap in &active.gaps {
        let _ = writeln!(out, "- {}", gap.message);
    }
    if !active.gaps.is_empty() {
        out.push('\n');
    }
    gaps_for(out, data, "Active competition");
}

fn section_rentals(out: &mut String, data: &ReportData) {
    out.push_str("## Rentals\n\n");
    match &data.rentals {
        Some(rentals) => {
            let date = data
                .rentals_retrieved_at
                .as_deref()
                .unwrap_or(&data.generated_at);
            let source = "rental CSV";
            let path = data.rentals_csv_path.as_deref().unwrap_or("not reported");
            let _ = writeln!(
                out,
                "Source: {source} export at `{path}`. Retrieved {date}."
            );
            out.push('\n');
            let _ = writeln!(out, "{}", rentals.summary_line());
            out.push('\n');

            if rentals.comps.is_empty() {
                out.push_str("No rental comps reached the rental set.\n\n");
            } else {
                let rows: Vec<Vec<String>> = rentals
                    .comps
                    .iter()
                    .map(|comp| {
                        let rent_per_sqft = comp
                            .sqft
                            .filter(|sqft| *sqft > 0.0)
                            .map(|sqft| money_float(Some(comp.rent / sqft)))
                            .unwrap_or_else(|| "not reported".to_string());
                        vec![
                            comp.address.clone(),
                            money_float(Some(comp.rent)),
                            comp.beds
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.baths
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            comp.sqft
                                .map(trim_number)
                                .unwrap_or_else(|| "not reported".to_string()),
                            rent_per_sqft,
                            comp.date
                                .clone()
                                .unwrap_or_else(|| "not reported".to_string()),
                        ]
                    })
                    .collect();
                table(
                    out,
                    &[
                        "Address",
                        "Rent",
                        "Beds",
                        "Baths",
                        "Sqft",
                        "Rent/sqft",
                        "Date",
                    ],
                    &rows,
                );
            }

            for gap in &rentals.gaps {
                let _ = writeln!(out, "- {}", gap.message);
            }
            if !rentals.gaps.is_empty() {
                out.push('\n');
            }
        }
        None => {
            let has_gap = data.gaps.iter().any(|gap| gap.section == "Rentals");
            if !has_gap {
                out.push_str(
                    "No rental CSV was supplied. Export rental comps and pass --rentals-csv.\n\n",
                );
            }
            gaps_for(out, data, "Rentals");
        }
    }
}

fn section_market(out: &mut String, data: &ReportData) {
    out.push_str("## Market\n\n");
    match &data.market {
        Some(market) => {
            if market.points.is_empty() {
                let _ = writeln!(out, "ZIP {}.", market.zip);
                out.push('\n');
                out.push_str("No market points were returned.\n\n");
                if let Some(sentence) = market_gap_sentence(&market.gaps) {
                    let _ = writeln!(out, "{sentence}");
                    out.push('\n');
                }
            } else {
                let retrieved = market.points[0].retrieved_at.as_str();
                match market_county(&market.points) {
                    Some(county) => {
                        let _ = writeln!(
                            out,
                            "ZIP {}, {}. Market data retrieved {}.",
                            market.zip, county, retrieved
                        );
                    }
                    None => {
                        let _ = writeln!(
                            out,
                            "ZIP {}. Market data retrieved {}.",
                            market.zip, retrieved
                        );
                    }
                }
                out.push('\n');
                let rows: Vec<Vec<String>> = market
                    .points
                    .iter()
                    .map(|point| {
                        vec![
                            market_metric_label(&point.metric, &point.geo),
                            market_area(&point.metric, &point.geo),
                            market_value(&point.metric, point.value),
                            market_yoy(point.yoy_pct),
                            market_date(&point.date),
                            market_source(&point.source).to_string(),
                        ]
                    })
                    .collect();
                table(
                    out,
                    &[
                        "Metric",
                        "Area",
                        "Value",
                        "Year over year",
                        "As of",
                        "Source",
                    ],
                    &rows,
                );
                if let Some(sentence) = market_gap_sentence(&market.gaps) {
                    let _ = writeln!(out, "{sentence}");
                    out.push('\n');
                }
                let sources = market_sources(&market.points, &market.gaps);
                let _ = writeln!(out, "Source: {sources}. Retrieved {retrieved}.");
                out.push('\n');
            }
        }
        None => out.push_str(
            "Market data was skipped: the address has no ZIP and --zip was not given.\n\n",
        ),
    }
    gaps_for(out, data, "Market");
}

fn section_build(out: &mut String, data: &ReportData) {
    out.push_str("## Build\n\n");
    match &data.build {
        Some(build) => {
            let _ = writeln!(
                out,
                "Tier `{}` at {} sqft. Planning ranges, not bids. Local worksheet dated {}.",
                build.tier,
                money(i64::from(build.sqft)),
                crate::report::WORKSHEET_DATE
            );
            out.push('\n');
            let rows = vec![
                cost_row(
                    "Chosen tier",
                    build.chosen_tier.low,
                    build.chosen_tier.high,
                    &build.chosen_tier.retrieved_at,
                ),
                cost_row(
                    "Component sum",
                    build.component_sum.low,
                    build.component_sum.high,
                    &build.chosen_tier.retrieved_at,
                ),
                cost_row(
                    "Owner-managed",
                    build.owner_managed.low,
                    build.owner_managed.high,
                    &build.chosen_tier.retrieved_at,
                ),
                cost_row(
                    "Full contract",
                    build.full_contract.low,
                    build.full_contract.high,
                    &build.chosen_tier.retrieved_at,
                ),
            ];
            table(out, &["Figure", "Value", "Source", "Retrieved"], &rows);
            let _ = writeln!(
                out,
                "Contingency: add {} to {} percent to any all-in figure. Shown but not applied.",
                build.contingency.low_pct, build.contingency.high_pct
            );
            out.push('\n');
        }
        None => out.push_str("No build stack was requested. Pass --sqft to add one.\n\n"),
    }
    gaps_for(out, data, "Build");
}

fn cost_row(label: &str, low: i64, high: i64, retrieved_at: &str) -> Vec<String> {
    vec![
        label.to_string(),
        format!("${} to ${}", money(low), money(high)),
        "build-cost worksheet".to_string(),
        retrieved_at.to_string(),
    ]
}

fn section_flood(out: &mut String, data: &ReportData) {
    out.push_str("## Flood\n\n");
    match &data.flood {
        Some(flood) => {
            if let Some(gap) = &flood.gap {
                let _ = writeln!(out, "{gap}.");
                out.push_str(
                    "That is a data gap, not a finding that the property is outside a flood hazard area.\n\n",
                );
            } else {
                let date = flood.retrieved_at.as_str();
                let rows = vec![
                    vec![
                        "Flood zone".to_string(),
                        flood
                            .zone_label()
                            .unwrap_or_else(|| "not reported".to_string()),
                        "FEMA NFHL".to_string(),
                        date.to_string(),
                    ],
                    vec![
                        "Subtype".to_string(),
                        flood
                            .subtype
                            .clone()
                            .unwrap_or_else(|| "not reported".to_string()),
                        "FEMA NFHL".to_string(),
                        date.to_string(),
                    ],
                    vec![
                        "Special Flood Hazard Area".to_string(),
                        flood
                            .sfha
                            .map(|value| if value { "Yes" } else { "No" }.to_string())
                            .unwrap_or_else(|| "not reported".to_string()),
                        "FEMA NFHL".to_string(),
                        date.to_string(),
                    ],
                    vec![
                        "Base flood elevation".to_string(),
                        flood
                            .base_flood_elevation
                            .map(trim_number)
                            .unwrap_or_else(|| "not reported".to_string()),
                        "FEMA NFHL".to_string(),
                        date.to_string(),
                    ],
                ];
                table(out, &["Field", "Value", "Source", "Retrieved"], &rows);
                if let Some(note) = &flood.sample_note {
                    let _ = writeln!(out, "Note: {note}");
                }
            }
        }
        None => out.push_str("No flood lookup was returned. See the gaps below.\n\n"),
    }
    gaps_for(out, data, "Flood");
}

fn section_offline(out: &mut String, data: &ReportData) {
    out.push_str("## Data not on the net\n\n");
    match &data.offline {
        Some(offline) => {
            let _ = writeln!(
                out,
                "Source: offline checklist, retrieved {}. {} items; the same list applies to every property.",
                offline.retrieved_at,
                offline.items.len()
            );
            out.push('\n');
            for bucket in Bucket::all() {
                let items = offline.items_in(bucket);
                let _ = writeln!(out, "### {} ({})\n", bucket.label(), items.len());
                for item in items {
                    let _ = writeln!(
                        out,
                        "{}. **{}** — Where: {}. Route: {}",
                        item.number, item.item, item.where_, item.route
                    );
                    if let Some(note) = data.offline_notes.get(&item.number) {
                        let _ = writeln!(out, "   - Note: {note}");
                    }
                }
                out.push('\n');
            }
        }
        None => out.push_str("No offline checklist was loaded.\n\n"),
    }
    gaps_for(out, data, "Data not on the net");
}

fn section_sources(out: &mut String, data: &ReportData) {
    out.push_str("## Sources\n\n");
    let rows: Vec<Vec<String>> = data
        .unique_sources()
        .into_iter()
        .map(|source| {
            vec![
                source.source,
                source.figure,
                if source.url.is_empty() {
                    "local worksheet".to_string()
                } else {
                    source.url
                },
                source.retrieved_at,
            ]
        })
        .collect();
    table(out, &["Source", "Figure", "URL", "Retrieved"], &rows);
}

fn section_limits(out: &mut String) {
    out.push_str("## Limits\n\n");
    out.push_str("- This is not an appraisal. It is public-record research for planning.\n");
    out.push_str("- The MLS CSV is licensed data. Keep it inside the licensed workspace.\n");
    out.push_str(
        "- Free public data has gaps. A missing value is named as a gap; it is never filled with a zero.\n",
    );
    out.push_str("- Figures are planning ranges, not bids, quotes, or guarantees.\n\n");
}

fn stat_row(label: &str, value: String, source: &str, date: &str) -> Vec<String> {
    vec![
        label.to_string(),
        value,
        source.to_string(),
        date.to_string(),
    ]
}

fn number(value: Option<f64>) -> String {
    value
        .map(trim_number)
        .unwrap_or_else(|| "not reported".to_string())
}

fn ratio(value: Option<f64>) -> String {
    value
        .map(|value| format!("{value:.2}"))
        .unwrap_or_else(|| "not reported".to_string())
}

fn deed(transfer: &crate::types::Transfer) -> String {
    match (&transfer.deed_book, &transfer.deed_page) {
        (Some(book), Some(page)) => format!("{book}/{page}"),
        (Some(book), None) => book.clone(),
        (None, Some(page)) => page.clone(),
        (None, None) => "not reported".to_string(),
    }
}

fn gaps_for(out: &mut String, data: &ReportData, section: &str) {
    let gaps: Vec<&crate::report::ReportGap> = data
        .gaps
        .iter()
        .filter(|gap| gap.section == section)
        .collect();
    if gaps.is_empty() {
        return;
    }
    out.push_str("Gaps:\n\n");
    for gap in gaps {
        let _ = writeln!(out, "- {}", gap.message);
    }
    out.push('\n');
}

fn table(out: &mut String, headers: &[&str], rows: &[Vec<String>]) {
    out.push('|');
    for header in headers {
        let _ = write!(out, " {} |", md_cell(header));
    }
    out.push('\n');
    out.push('|');
    for _ in headers {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in rows {
        out.push('|');
        for cell in row {
            let _ = write!(out, " {} |", md_cell(cell));
        }
        out.push('\n');
    }
    out.push('\n');
}

fn md_cell(value: &str) -> String {
    value.replace('|', "\\|").replace(['\n', '\r'], " ")
}
