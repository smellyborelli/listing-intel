//! Greyscale, print-friendly HTML rendering. Inline CSS, no JavaScript.

use std::fmt::Write as _;

use crate::offline::Bucket;
use crate::report::{
    ParcelLinks, RecordCategory, ReportData, WORKSHEET_DATE, deal_sheet_rows, market_area,
    market_county, market_date, market_gap_sentence, market_metric_label, market_source,
    market_sources, market_value, market_yoy, money, money_float, trim_number,
};
use crate::town::assessor::AssessorCard;
use crate::town::permits::{PermitProject, PermitStatus};
use crate::town::{LAND_SURVEY_URL, PARCEL_VIEWER_URL};

/// Render the whole pack as one self-contained HTML document.
pub fn render(data: &ReportData) -> String {
    let mut out = String::new();

    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n");
    out.push_str("<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(
        out,
        "<title>Property research pack — {}</title>",
        esc(&data.address)
    );
    out.push_str("<style>\n");
    out.push_str(
        ":root { color-scheme: light; }\n\
         body { background: #fff; color: #111; font-family: Georgia, 'Times New Roman', serif;\n\
         max-width: 54rem; margin: 2rem auto; padding: 0 1rem; line-height: 1.5; }\n\
         h1 { font-size: 1.8rem; font-weight: 600; margin-bottom: 0.25rem; }\n\
         h2 { font-size: 1.25rem; font-weight: 600; margin-top: 2rem; border-bottom: 1px solid #999; padding-bottom: 0.2rem; }\n\
         h3 { font-size: 1rem; font-weight: 600; margin-top: 1.25rem; }\n\
         p, li { font-size: 0.95rem; }\n\
         table { width: 100%; border-collapse: collapse; margin: 0.75rem 0 1.25rem; font-size: 0.85rem; }\n\
         th, td { border-bottom: 1px solid #bbb; padding: 0.35rem 0.45rem; text-align: left; vertical-align: top; }\n\
         th { background: #eee; font-weight: 600; }\n\
         .meta { color: #333; }\n\
         .gap { border-left: 3px solid #777; padding-left: 0.75rem; color: #333; }\n\
         pre { background: #f5f5f5; border: 1px solid #ddd; padding: 0.5rem; overflow-x: auto;\n\
         font-size: 0.8rem; white-space: pre-wrap; }\n\
         @media print { body { margin: 0; max-width: none; } h2 { break-after: avoid; } table { break-inside: auto; } tr { break-inside: avoid; } }\n",
    );
    out.push_str("</style>\n</head>\n<body>\n");

    out.push_str("<h1>Property research pack</h1>\n");
    let _ = writeln!(
        out,
        "<p class=\"meta\"><strong>Address:</strong> {}</p>",
        esc(&data.address)
    );
    let _ = writeln!(
        out,
        "<p class=\"meta\"><strong>Generated:</strong> {}</p>",
        esc(&data.generated_at)
    );
    let _ = writeln!(
        out,
        "<p class=\"meta\"><strong>ZIP:</strong> {}</p>",
        esc(data.zip.as_deref().unwrap_or("not given"))
    );

    section_deal_sheet(&mut out, data);
    section_subject(&mut out, data);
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

    out.push_str("</body>\n</html>\n");
    out
}

fn section_deal_sheet(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Deal sheet</h2>\n");
    table(out, &["Item", "Value", "Source"], deal_sheet_rows(data));
}

fn section_records(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Records</h2>\n");
    out.push_str(
        "<p>Folder: <code>records/</code>. Manifest: <code>records/manifest.csv</code>.</p>\n",
    );
    let links = data.parcel_links();

    match &data.records {
        Some(records) => {
            let mut sorted: Vec<&crate::report::RecordRow> = records.rows.iter().collect();
            sorted.sort_by_key(|row| row.category);
            let rows = sorted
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
                rows,
            );
            let text_extracts = records
                .rows
                .iter()
                .filter(|row| row.source == "text extract")
                .count();
            let _ = writeln!(out, "<p>Text extracts: {text_extracts} files</p>");

            if records.missing.is_empty() {
                out.push_str("<p><strong>Missing:</strong> none.</p>\n");
            } else {
                out.push_str("<p><strong>Missing:</strong></p>\n<ul>\n");
                for category in RecordCategory::ALL {
                    for record in records
                        .missing
                        .iter()
                        .filter(|record| record.category == category)
                    {
                        let _ = writeln!(
                            out,
                            "<li>{}: {} — {}</li>",
                            esc(category.label()),
                            esc(&record.display),
                            esc(&record.instruction)
                        );
                    }
                }
                out.push_str("</ul>\n");
            }
        }
        None => {
            out.push_str("<p>No record staging ran. See <code>records/manifest.csv</code>.</p>\n")
        }
    }

    records_links(out, &links);
    gaps_for(out, data, "Records");
}

fn records_links(out: &mut String, links: &ParcelLinks) {
    out.push_str("<h3>Links</h3>\n<ul>\n");
    if !links.span.is_empty() {
        let _ = writeln!(
            out,
            "<li><a href=\"{}\">Vermont Parcel Viewer</a> — Search SPAN {} (the viewer has no documented deep link).</li>",
            esc(PARCEL_VIEWER_URL),
            esc(&links.span)
        );
        if let (Some(url), Some(form)) = (&links.vgsi_url, &links.vgsi_form) {
            let _ = writeln!(
                out,
                "<li><a href=\"{}\">VGSI card</a> — Mblu {}.</li>",
                esc(url),
                esc(form)
            );
        }
        let _ = writeln!(
            out,
            "<li><a href=\"{}\">WWDocs</a> — SPAN {}.</li>",
            esc(&links.wwdocs_url),
            esc(&links.wwdocs_search)
        );
        if let Some(url) = &links.deed_url {
            let book_page = links
                .book_page
                .as_deref()
                .map(|value| format!("Book/page {value}"))
                .unwrap_or_else(|| "search by owner or address".to_string());
            let _ = writeln!(
                out,
                "<li><a href=\"{}\">RECORDhub</a> — {}.</li>",
                esc(url),
                esc(&book_page)
            );
        }
        let _ = writeln!(
            out,
            "<li><a href=\"{}\">Vermont Land Survey Library</a> — search the town and address for recorded surveys.</li>",
            esc(LAND_SURVEY_URL)
        );
    }
    if let Some(url) = &links.permit_portal_url {
        let _ = writeln!(
            out,
            "<li><a href=\"{}\">Town permit portal</a>.</li>",
            esc(url)
        );
    }
    out.push_str("</ul>\n");
}

fn section_subject(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Subject</h2>\n");
    match &data.parcel {
        Some(parcel) => {
            let date = data
                .parcel_retrieved_at
                .as_deref()
                .unwrap_or(&data.generated_at);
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
            table(out, &["Field", "Value", "Source", "Retrieved"], rows);
        }
        None => out.push_str(
            "<p>No parcel record was returned for this address. See the gaps below.</p>\n",
        ),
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
    out.push_str("<h2>Reappraisal</h2>\n");
    let _ = writeln!(
        out,
        "<p>Killington completed a {} reappraisal. The assessment moved from ${} to ${} ({delta:+.1}%). Compare tax, not rate.</p>",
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
    out.push_str("<h2>Town assessment and tax</h2>\n");
    table(
        out,
        &["Field", "Value", "Source", "Retrieved"],
        town_rows(town, &data.generated_at),
    );
    if !town.conflicts.is_empty() {
        out.push_str(
            "<div class=\"gap\">\n<p><strong>Conflicts shown, not resolved</strong></p>\n<ul>\n",
        );
        for conflict in &town.conflicts {
            let _ = writeln!(out, "<li>{}</li>", esc(conflict));
        }
        out.push_str("</ul>\n</div>\n");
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

    out.push_str("<h2>Town documents (text)</h2>\n");
    let summary = if matched_warrants > 0 {
        format!(
            "Source: records/town/text/. {total} text files; {matched_warrants} warrant pages matched."
        )
    } else {
        format!("Source: records/town/text/. {total} text files.")
    };
    let _ = writeln!(out, "<p class=\"meta\">{}</p>", esc(&summary));
    for document in documents {
        let _ = writeln!(out, "<h3>{}</h3>", esc(&document.label));
        let _ = writeln!(out, "<pre>{}</pre>", esc(&document.excerpt));
        let _ = writeln!(
            out,
            "<p class=\"meta\">Full text: {} ({} lines, {})</p>",
            esc(&document.file),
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
    out.push_str("<h2>Assessor card</h2>\n");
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
            table(out, &["Field", "Value", "Source", "Retrieved"], rows);

            let conflicts = assessor_conflicts(card, data);
            if !conflicts.is_empty() {
                out.push_str(
                    "<div class=\"gap\">\n<p><strong>Conflicts shown, not resolved</strong></p>\n<ul>\n",
                );
                for conflict in &conflicts {
                    let _ = writeln!(out, "<li>{}</li>", esc(conflict));
                }
                out.push_str("</ul>\n</div>\n");
            }

            if !card.sales.is_empty() {
                let sales = card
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
                    sales,
                );
            }
        }
        None => {
            if data.assessor_paste.is_some() {
                out.push_str(
                    "<p>The saved assessor page could not be read. See the gaps below.</p>\n",
                );
            } else {
                out.push_str("<p>No saved assessor card was supplied. See the gaps below.</p>\n");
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
    out.push_str("<h2>Permits and plans</h2>\n");
    match &data.permits {
        Some(report) => match report.status {
            PermitStatus::NoneOnFile => {
                let _ = writeln!(
                    out,
                    "<p>State wastewater (VTDEC WWDocs), SPAN {}: No wastewater permit on file for this SPAN.</p>",
                    esc(&report.queried.span)
                );
            }
            PermitStatus::Found => {
                let _ = writeln!(
                    out,
                    "<p>State wastewater (VTDEC WWDocs), SPAN {}: {} permit(s) on file.</p>",
                    esc(&report.queried.span),
                    report.projects.len()
                );
                for project in &report.projects {
                    project_html(out, project);
                }
            }
        },
        None => {
            if data.permits_paste.is_some() {
                out.push_str(
                    "<p>The saved WWDocs page could not be read. See the gaps below.</p>\n",
                );
            } else {
                out.push_str("<p>No saved WWDocs page was supplied. See the gaps below.</p>\n");
            }
        }
    }
    gaps_for(out, data, "Permits and plans");
}

fn project_html(out: &mut String, project: &PermitProject) {
    let _ = writeln!(out, "<h3>{}</h3>", esc(&project.project_id));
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
    table(out, &["Field", "Value"], rows);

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
        "<p>Documents: {} total ({}); {} approved plans; installation certificate {}.</p>",
        project.files.len(),
        esc(&folders),
        project.documents_in("Approved Plans"),
        certificate
    );

    if !project.files.is_empty() {
        let rows = project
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
            rows,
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
    out.push_str("<h2>Sale history</h2>\n");
    if data.transfers.is_empty() {
        out.push_str("<p>No recorded transfers were found for the parcel.</p>\n");
    } else {
        let date = data
            .transfers_retrieved_at
            .as_deref()
            .unwrap_or(&data.generated_at);
        let rows = data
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
            rows,
        );
    }
    gaps_for(out, data, "Sale history");
}

fn section_deed(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Deed index</h2>\n");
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
                "<p>Source: {}. Index coverage {} to {} is the portal's published coverage; re-check it before relying on a missing instrument. Retrieved {}.</p>",
                esc(&deed.source),
                esc(&deed.coverage_from),
                esc(&deed.coverage_thru),
                esc(&deed.retrieved_at)
            );
            let rows = deed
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
                rows,
            );
            if latest_deed_transfer(data).is_none() {
                let _ = writeln!(out, "<p>{}</p>", esc(&recorded));
            }
        }
        Some(deed) => {
            if deed.coverage_from.is_empty() || deed.coverage_thru.is_empty() {
                let _ = writeln!(
                    out,
                    "<p>Not queried. No RECORDhub deed index is configured for {}. The town clerk handles land records.</p>",
                    esc(town)
                );
            } else {
                let _ = writeln!(
                    out,
                    "<p>Not queried. RECORDhub Killington needs a free account; the index is free and images are paid. Deed {} is within coverage {} to {}.</p>",
                    esc(&recorded),
                    esc(&deed.coverage_from),
                    esc(&deed.coverage_thru)
                );
            }
        }
        None => {
            if data.deed_paste.is_some() {
                out.push_str("<p>The deed paste could not be read. See the gaps below.</p>\n");
            } else {
                out.push_str(
                    "<p>Not queried. No RECORDhub deed index was supplied. Run <code>cards</code> for the book/page and paste the index rows.</p>\n",
                );
            }
        }
    }
    gaps_for(out, data, "Deed index");
}

fn section_comps(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Comps</h2>\n");
    match &data.comps {
        Some(comps) => {
            let date = data
                .comps_retrieved_at
                .as_deref()
                .unwrap_or(&data.generated_at);
            let source = "MLS CSV (licensed)";
            let _ = writeln!(
                out,
                "<p>Source: {source} export at <code>{}</code>. Retrieved {}.</p>",
                esc(data.csv_path.as_deref().unwrap_or("not reported")),
                esc(date)
            );
            let _ = writeln!(
                out,
                "<p>Read {}. Kept {}. Excluded for status: {}. Excluded for a zero price: {}. Out of window: {}. Duplicates dropped: {}.</p>",
                comps.counts.read,
                comps.counts.kept,
                comps.counts.excluded_status,
                comps.counts.excluded_zero_price,
                comps.counts.excluded_out_of_window,
                comps.counts.dropped_duplicate
            );

            let stats = &comps.stats;
            let stat_rows = vec![
                vec![
                    "Median close price".to_string(),
                    money_float(stats.median_price),
                    source.to_string(),
                    date.to_string(),
                ],
                vec![
                    "Mean close price".to_string(),
                    money_float(stats.mean_price),
                    source.to_string(),
                    date.to_string(),
                ],
                vec![
                    "Median price per square foot".to_string(),
                    money_float(stats.median_price_per_sqft),
                    source.to_string(),
                    date.to_string(),
                ],
                vec![
                    "Median days on market".to_string(),
                    number(stats.median_dom),
                    source.to_string(),
                    date.to_string(),
                ],
                vec![
                    "Median sold/list".to_string(),
                    ratio(stats.median_list_to_sale_ratio),
                    source.to_string(),
                    date.to_string(),
                ],
            ];
            table(out, &["Figure", "Value", "Source", "Retrieved"], stat_rows);

            if comps.comps.is_empty() {
                out.push_str("<p>No sold comps reached the comp set.</p>\n");
            } else {
                let rows = comps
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
                    rows,
                );
            }

            if let (Some(low), Some(high), Some(median)) = (
                stats.lower_quartile_size_adjusted_price,
                stats.upper_quartile_size_adjusted_price,
                stats.median_size_adjusted_price,
            ) {
                let _ = writeln!(
                    out,
                    "<p>Suggested range (size-only): {} – {}; median {}. Not adjusted for condition, view, water, lot, or time; the agent must review.</p>",
                    money_float(Some(low)),
                    money_float(Some(high)),
                    money_float(Some(median))
                );
            }

            for gap in &comps.gaps {
                let _ = writeln!(out, "<p class=\"gap\">{}</p>", esc(&gap.message));
            }
        }
        None => out.push_str("<p>No comps were read. See the gaps below.</p>\n"),
    }
    gaps_for(out, data, "Comps");
    if data.comps.is_some() && data.active_comps.is_some() {
        out.push_str(CMA_REVIEW_HTML);
    } else {
        out.push_str(FULL_CMA_HTML);
    }
}

const CMA_REVIEW_HTML: &str = "<h3>CMA review</h3>\n\
<p>The sold and active data are in. The range is size-only; review condition, view, water, lot, and time, and compare the active list prices before setting a price.</p>\n";

const FULL_CMA_HTML: &str = "<h3>Full CMA</h3>\n\
<p>The public record is not a CMA. To complete one, provide:</p>\n\
<ul>\n\
<li>PrimeMLS sold export, last 12–24 months, CSV.</li>\n\
<li>PrimeMLS active/pending export.</li>\n\
<li>Subject beds, baths, sqft, year, lot; condition and updates; view, water, frontage; any comps to exclude (family, non-arm's-length, unpermitted).</li>\n\
</ul>\n\
<p>Export steps: docs/mls-export.md.</p>\n\
<p>Rerun: report --address \"&lt;address&gt;\" --csv solds.csv --active-csv actives.csv --subject-sqft &lt;sqft&gt; --desktop</p>\n";

fn section_active_comps(out: &mut String, data: &ReportData) {
    let failed = data
        .gaps
        .iter()
        .any(|gap| gap.section == "Active competition");
    if data.active_comps.is_none() && !failed {
        return;
    }
    let Some(active) = &data.active_comps else {
        out.push_str("<h2>Active competition</h2>\n");
        out.push_str("<p>No active comps were read. See the gaps below.</p>\n");
        gaps_for(out, data, "Active competition");
        return;
    };
    let date = data
        .active_comps_retrieved_at
        .as_deref()
        .unwrap_or(&data.generated_at);
    out.push_str("<h2>Active competition</h2>\n");
    let _ = writeln!(
        out,
        "<p>Source: MLS active/pending CSV export. Retrieved {}.</p>",
        esc(date)
    );
    let _ = writeln!(
        out,
        "<p>Read {}. Kept {}. Excluded for status: {}. Excluded for a zero list price: {}. Duplicates dropped: {}.</p>",
        active.counts.read,
        active.counts.kept,
        active.counts.excluded_status,
        active.counts.excluded_zero_price,
        active.counts.dropped_duplicate
    );

    let stats = &active.stats;
    let _ = writeln!(
        out,
        "<p>Count {}; median list price {}; median $/sqft {}; median DOM {}.</p>",
        stats.count,
        money_float(stats.median_list_price),
        money_float(stats.median_price_per_sqft),
        number(stats.median_dom)
    );

    if active.comps.is_empty() {
        out.push_str("<p>No active or pending listings reached the set.</p>\n");
    } else {
        let rows = active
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
            rows,
        );
    }

    for gap in &active.gaps {
        let _ = writeln!(out, "<p class=\"gap\">{}</p>", esc(&gap.message));
    }
    gaps_for(out, data, "Active competition");
}

fn section_rentals(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Rentals</h2>\n");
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
                "<p>Source: {source} export at <code>{}</code>. Retrieved {}.</p>",
                esc(path),
                esc(date)
            );
            let _ = writeln!(out, "<p>{}</p>", esc(&rentals.summary_line()));

            if rentals.comps.is_empty() {
                out.push_str("<p>No rental comps reached the rental set.</p>\n");
            } else {
                let rows = rentals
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
                    rows,
                );
            }

            for gap in &rentals.gaps {
                let _ = writeln!(out, "<p class=\"gap\">{}</p>", esc(&gap.message));
            }
        }
        None => {
            let has_gap = data.gaps.iter().any(|gap| gap.section == "Rentals");
            if !has_gap {
                out.push_str(
                    "<p class=\"gap\">No rental CSV was supplied. Export rental comps and pass --rentals-csv.</p>\n",
                );
            }
            gaps_for(out, data, "Rentals");
        }
    }
}

fn section_market(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Market</h2>\n");
    match &data.market {
        Some(market) => {
            if market.points.is_empty() {
                let _ = writeln!(out, "<p>ZIP {}.</p>", esc(&market.zip));
                out.push_str("<p>No market points were returned.</p>\n");
                if let Some(sentence) = market_gap_sentence(&market.gaps) {
                    let _ = writeln!(out, "<p class=\"gap\">{}</p>", esc(&sentence));
                }
            } else {
                let retrieved = market.points[0].retrieved_at.as_str();
                match market_county(&market.points) {
                    Some(county) => {
                        let _ = writeln!(
                            out,
                            "<p>ZIP {}, {}. Market data retrieved {}.</p>",
                            esc(&market.zip),
                            esc(&county),
                            esc(retrieved)
                        );
                    }
                    None => {
                        let _ = writeln!(
                            out,
                            "<p>ZIP {}. Market data retrieved {}.</p>",
                            esc(&market.zip),
                            esc(retrieved)
                        );
                    }
                }
                let rows = market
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
                    rows,
                );
                if let Some(sentence) = market_gap_sentence(&market.gaps) {
                    let _ = writeln!(out, "<p class=\"gap\">{}</p>", esc(&sentence));
                }
                let sources = market_sources(&market.points, &market.gaps);
                let _ = writeln!(
                    out,
                    "<p>Source: {}. Retrieved {}.</p>",
                    esc(&sources),
                    esc(retrieved)
                );
            }
        }
        None => out.push_str(
            "<p>Market data was skipped: the address has no ZIP and --zip was not given.</p>\n",
        ),
    }
    gaps_for(out, data, "Market");
}

fn section_build(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Build</h2>\n");
    match &data.build {
        Some(build) => {
            let _ = writeln!(
                out,
                "<p>Tier <code>{}</code> at {} sqft. Planning ranges, not bids. Local worksheet dated {}.</p>",
                esc(&build.tier),
                money(i64::from(build.sqft)),
                WORKSHEET_DATE
            );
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
            table(out, &["Figure", "Value", "Source", "Retrieved"], rows);
            let _ = writeln!(
                out,
                "<p>Contingency: add {} to {} percent to any all-in figure. Shown but not applied.</p>",
                build.contingency.low_pct, build.contingency.high_pct
            );
        }
        None => out.push_str("<p>No build stack was requested. Pass --sqft to add one.</p>\n"),
    }
    gaps_for(out, data, "Build");
}

fn section_flood(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Flood</h2>\n");
    match &data.flood {
        Some(flood) => {
            if let Some(gap) = &flood.gap {
                let _ = writeln!(out, "<p>{}</p>", esc(gap));
                out.push_str(
                    "<p>That is a data gap, not a finding that the property is outside a flood hazard area.</p>\n",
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
                table(out, &["Field", "Value", "Source", "Retrieved"], rows);
                if let Some(note) = &flood.sample_note {
                    let _ = writeln!(out, "<p>Note: {}</p>", esc(note));
                }
            }
        }
        None => out.push_str("<p>No flood lookup was returned. See the gaps below.</p>\n"),
    }
    gaps_for(out, data, "Flood");
}

fn section_offline(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Data not on the net</h2>\n");
    match &data.offline {
        Some(offline) => {
            let _ = writeln!(
                out,
                "<p>Source: offline checklist, retrieved {}. {} items; the same list applies to every property.</p>",
                esc(&offline.retrieved_at),
                offline.items.len()
            );
            for bucket in Bucket::all() {
                let items = offline.items_in(bucket);
                let _ = writeln!(out, "<h3>{} ({})</h3>", esc(bucket.label()), items.len());
                out.push_str("<ol>\n");
                for item in items {
                    let _ = write!(
                        out,
                        "<li value=\"{}\"><strong>{}</strong> — Where: {}. Route: {}",
                        item.number,
                        esc(&item.item),
                        esc(&item.where_),
                        esc(&item.route)
                    );
                    if let Some(note) = data.offline_notes.get(&item.number) {
                        let _ = write!(out, "<div class=\"note\">Note: {}</div>", esc(note));
                    }
                    out.push_str("</li>\n");
                }
                out.push_str("</ol>\n");
            }
        }
        None => out.push_str("<p>No offline checklist was loaded.</p>\n"),
    }
    gaps_for(out, data, "Data not on the net");
}

fn section_sources(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Sources</h2>\n");
    let rows = data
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
    table(out, &["Source", "Figure", "URL", "Retrieved"], rows);
}

fn section_limits(out: &mut String) {
    out.push_str("<h2>Limits</h2>\n<ul>\n");
    out.push_str("<li>This is not an appraisal. It is public-record research for planning.</li>\n");
    out.push_str("<li>The MLS CSV is licensed data. Keep it inside the licensed workspace.</li>\n");
    out.push_str(
        "<li>Free public data has gaps. A missing value is named as a gap; it is never filled with a zero.</li>\n",
    );
    out.push_str("<li>Figures are planning ranges, not bids, quotes, or guarantees.</li>\n");
    out.push_str("</ul>\n");
}

fn cost_row(label: &str, low: i64, high: i64, retrieved_at: &str) -> Vec<String> {
    vec![
        label.to_string(),
        format!("${} to ${}", money(low), money(high)),
        "build-cost worksheet".to_string(),
        retrieved_at.to_string(),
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
    out.push_str("<div class=\"gap\">\n<p><strong>Gaps</strong></p>\n<ul>\n");
    for gap in gaps {
        let _ = writeln!(out, "<li>{}</li>", esc(&gap.message));
    }
    out.push_str("</ul>\n</div>\n");
}

fn table(out: &mut String, headers: &[&str], rows: Vec<Vec<String>>) {
    out.push_str("<table>\n<thead><tr>");
    for header in headers {
        let _ = write!(out, "<th>{}</th>", esc(header));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            let _ = write!(out, "<td>{}</td>", esc(&cell));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n");
}

fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
