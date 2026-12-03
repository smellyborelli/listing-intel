//! Greyscale, print-friendly HTML rendering. Inline CSS, no JavaScript.

use std::fmt::Write as _;

use crate::report::{
    ParcelLinks, RecordStatus, ReportData, WORKSHEET_DATE, deal_sheet_rows, empty_sales_note,
    existing_building, market_area, market_date, market_metric_label, market_source,
    market_sources, market_value, market_yoy, money, money_float, town_class_label,
    town_class_source, town_record_sale_line, trim_number,
};
use crate::town::assessor::AssessorCard;
use crate::town::permits::{PermitProject, PermitStatus};
use crate::town::{LAND_SURVEY_URL, TOWN_HIGHWAY_MAP_URL, title_case_town};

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
    section_cama(&mut out, data);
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
    section_sources(&mut out, data);

    out.push_str("</body>\n</html>\n");
    out
}

fn section_deal_sheet(out: &mut String, data: &ReportData) {
    let rows = deal_sheet_rows(data);
    if rows.is_empty() {
        return;
    }
    out.push_str("<h2>Deal sheet</h2>\n");
    table(out, &["Item", "Value", "Source"], rows);
    if let Some(basis) = data
        .requested_tax_basis
        .as_deref()
        .map(str::trim)
        .filter(|basis| !basis.is_empty())
    {
        let _ = writeln!(out, "<p>Tax basis: {}</p>", esc(basis));
    }
}

fn section_records(out: &mut String, data: &ReportData) {
    out.push_str("<h2>Records</h2>\n");
    let links = data.parcel_links();

    if let Some(records) = &data.records {
        let mut sorted: Vec<&crate::report::RecordRow> = records
            .rows
            .iter()
            .filter(|row| row.status == RecordStatus::Present)
            .collect();
        sorted.sort_by_key(|row| row.category);
        if !sorted.is_empty() {
            let rows = sorted
                .iter()
                .map(|row| {
                    vec![
                        row.category.label().to_string(),
                        row.display.clone(),
                        row.file.clone(),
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
        }
        let text_extracts = records
            .rows
            .iter()
            .filter(|row| row.status == RecordStatus::Present && row.source == "text extract")
            .count();
        if text_extracts > 0 {
            let _ = writeln!(out, "<p>Text extracts: {text_extracts} files</p>");
        }
    }

    let missing = data
        .records
        .as_ref()
        .is_none_or(|records| !records.missing.is_empty() || records.missing_count() > 0);
    if missing {
        pull_these_yourself(out, data, &links);
    }
    gaps_for(out, data, "Records");
}

fn pull_these_yourself(out: &mut String, data: &ReportData, links: &ParcelLinks) {
    out.push_str("<h3>Pull these yourself</h3>\n<ul>\n");
    let saved: std::collections::BTreeSet<&str> = data
        .records
        .as_ref()
        .map(|records| {
            records
                .rows
                .iter()
                .filter(|row| row.status == RecordStatus::Present)
                .map(|row| row.record.as_str())
                .collect()
        })
        .unwrap_or_default();

    if !saved.contains("assessor-card") {
        match &links.assessor_url {
            Some(url) => {
                let label = links.assessor_label.as_deref().unwrap_or("town lister");
                let _ = writeln!(
                    out,
                    "<li>Assessor: <a href=\"{}\">{}</a>.</li>",
                    esc(url),
                    esc(label)
                );
            }
            None => match &links.listers_url {
                Some(url) => {
                    let _ = writeln!(
                        out,
                        "<li>Assessor: <a href=\"{}\">town lister</a>.</li>",
                        esc(url)
                    );
                }
                None => {
                    let label = links.assessor_label.as_deref().unwrap_or("town lister");
                    let _ = writeln!(out, "<li>Assessor: {}.</li>", esc(label));
                }
            },
        }
    }

    if let (Some(url), Some(label)) = (&links.property_cards_url, &links.property_cards_label) {
        let _ = writeln!(
            out,
            "<li>Property cards: <a href=\"{}\">{}</a>.</li>",
            esc(url),
            esc(label)
        );
    }

    if let (Some(url), Some(label)) = (&links.grand_list_url, &links.grand_list_label) {
        let _ = writeln!(
            out,
            "<li>Grand list: <a href=\"{}\">{}</a>.</li>",
            esc(url),
            esc(label)
        );
    }

    if let (Some(url), Some(label)) = (&links.rate_card_url, &links.rate_card_label) {
        let _ = writeln!(
            out,
            "<li>Tax rate card: <a href=\"{}\">{}</a>.</li>",
            esc(url),
            esc(label)
        );
    }

    if !(saved.contains("wwdocs-project") && saved.contains("plans")) {
        if links.span.is_empty() {
            let _ = writeln!(
                out,
                "<li>Wastewater and plans: <a href=\"{}\">WWDocs</a>.</li>",
                esc(&links.wwdocs_url)
            );
        } else {
            let _ = writeln!(
                out,
                "<li>Wastewater and plans: <a href=\"{}\">WWDocs</a> — SPAN {}.</li>",
                esc(&links.wwdocs_url),
                esc(&links.span)
            );
        }
    }

    if !saved.contains("deed-index") {
        match &links.land_records_url {
            Some(url) => {
                let label = links.land_records_label.as_deref().unwrap_or("town clerk");
                let _ = writeln!(
                    out,
                    "<li>Deed: <a href=\"{}\">{}</a>.</li>",
                    esc(url),
                    esc(label)
                );
            }
            None => match &links.deed_url {
                Some(url) => {
                    let _ = writeln!(
                        out,
                        "<li>Deed: <a href=\"{}\">RECORDhub</a>.</li>",
                        esc(url)
                    );
                }
                None => out.push_str("<li>Deed: town clerk.</li>\n"),
            },
        }
    }

    // A town portal serves permits, zoning, and the CO. It is not the tax
    // bill, so it gets its own bullet instead of riding the tax route.
    if !(saved.contains("zoning") && saved.contains("certificate-of-occupancy"))
        && let Some(url) = links.permit_portal_url.as_deref()
    {
        let label = links
            .permit_portal_label
            .as_deref()
            .unwrap_or("permit portal");
        let _ = writeln!(
            out,
            "<li>Permits, zoning, CO: <a href=\"{}\">{}</a>.</li>",
            esc(url),
            esc(label)
        );
    }

    if !saved.contains("tax-bill") {
        match &links.tax_url {
            Some(url) => {
                let label = links.tax_label.as_deref().unwrap_or("town office");
                let _ = writeln!(
                    out,
                    "<li>Tax: <a href=\"{}\">{}</a>.</li>",
                    esc(url),
                    esc(label)
                );
            }
            None => match &links.town_office_url {
                Some(url) => {
                    let _ = writeln!(
                        out,
                        "<li>Tax: <a href=\"{}\">town office</a>.</li>",
                        esc(url)
                    );
                }
                None => out.push_str("<li>Tax: town office.</li>\n"),
            },
        }
    }

    if !saved.contains("road-class") {
        let _ = writeln!(
            out,
            "<li>Road class: <a href=\"{}\">VTrans town highway map</a>.</li>",
            esc(TOWN_HIGHWAY_MAP_URL)
        );
    }

    if !saved.contains("survey") {
        let _ = writeln!(
            out,
            "<li>Survey: <a href=\"{}\">Vermont Land Survey Library</a>.</li>",
            esc(LAND_SURVEY_URL)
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
            ];
            if let Some(parcid) = parcel
                .parcid
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                rows.push(sourced_row("Parcel ID", parcid, "VCGI parcels", date));
            }
            rows.push(sourced_row("Town", &parcel.town, "VCGI parcels", date));
            match &data.town {
                Some(town) => {
                    let source = format!(
                        "{} grand list {}",
                        title_case_town(&town.town),
                        data.grand_list_year().unwrap_or(town.current.year)
                    );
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
                        &data
                            .grand_list_year()
                            .unwrap_or(town.current.year)
                            .to_string(),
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
                    let grand_list_year = data.grand_list_year();
                    let year_value = grand_list_year
                        .map(|year| year.to_string())
                        .unwrap_or_else(|| "not reported".to_string());
                    let (year_source, year_date) = if data
                        .town_sources()
                        .is_some_and(|s| s.grand_list_year.is_some())
                    {
                        (
                            format!("{} grand list", title_case_town(&parcel.town)),
                            data.generated_at.as_str(),
                        )
                    } else {
                        ("VCGI parcels".to_string(), date)
                    };
                    rows.push(sourced_row(
                        "Grand list year",
                        &year_value,
                        &year_source,
                        year_date,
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
        return;
    };
    out.push_str("<h2>Town assessment and tax</h2>\n");
    table(
        out,
        &["Field", "Value", "Source", "Retrieved"],
        town_rows(
            town,
            &data.generated_at,
            data.grand_list_year(),
            data.parcel_retrieved_at.as_deref(),
        ),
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
    let matched = data
        .town_text
        .iter()
        .filter(|document| document.matched)
        .count();
    let mut documents: Vec<&crate::report::TownText> = data.town_text.iter().collect();
    documents.sort_by_key(|document| town_text_priority(&document.label));
    let documents: Vec<&crate::report::TownText> = documents
        .into_iter()
        .filter(|document| document.matched)
        .collect();
    if documents.is_empty() {
        return;
    }
    let shown = documents.len();

    out.push_str("<h2>Town documents (text)</h2>\n");
    let summary = format!(
        "Source: records/town/text/. {total} text files; {matched} matched; {shown} shown."
    );
    let _ = writeln!(out, "<p class=\"meta\">{}</p>", esc(&summary));
    for document in documents {
        let _ = writeln!(out, "<h3>{}</h3>", esc(&document.label));
        let _ = writeln!(out, "<pre>{}</pre>", esc(&document.excerpt));
        let _ = writeln!(
            out,
            "<p class=\"meta\">Full text: {} ({} lines, matched)</p>",
            esc(&document.file),
            document.lines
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

fn town_rows(
    town: &crate::town::TownRecord,
    generated_at: &str,
    grand_list_year: Option<i32>,
    parcel_retrieved_at: Option<&str>,
) -> Vec<Vec<String>> {
    let town_name = title_case_town(&town.town);
    let current_source = format!(
        "{town_name} grand list {}",
        grand_list_year.unwrap_or(town.current.year)
    );
    let current_date = town.current.retrieved_at.as_str();
    let prior = town.prior.as_ref();
    let prior_source = prior
        .map(|row| format!("{town_name} grand list {}", row.year))
        .unwrap_or_else(|| format!("{town_name} grand list"));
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
    let class = town_class_label(town);
    let class_source = town_class_source(town).unwrap_or(tax_source);
    let class_date = if town.homestead_declared.is_some() {
        parcel_retrieved_at.unwrap_or(generated_at)
    } else if town.prior.as_ref().and_then(|row| row.cat).is_some() {
        prior_date
    } else {
        tax_date
    };
    let class_row = if town.homestead_declared.is_some() {
        "Class used (HSDECL)"
    } else {
        "Class used (prior CAT)"
    };
    let resident_label = format!("FY{} rate, resident", town.rates.fy);
    let nonresident_label = format!("FY{} rate, non-resident", town.rates.fy);

    vec![
        sourced_row(
            "Grand list year",
            &grand_list_year.unwrap_or(town.current.year).to_string(),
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
        sourced_row(class_row, &class, class_source, class_date),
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

/// The CAMA card note and page the caller read. Data only: no save or fetch
/// instructions. The section appears only when a CAMA flag was passed; the
/// registry's card page alone does not open it.
fn section_cama(out: &mut String, data: &ReportData) {
    if data.cama.is_empty() {
        return;
    }
    out.push_str("<h2>Assessor card (CAMA)</h2>\n");
    let mut rows = Vec::new();
    if let Some(note) = data
        .cama
        .note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
    {
        rows.push(vec!["Note".to_string(), note.to_string()]);
    }
    if let Some(url) = data.cama_url() {
        rows.push(vec!["Card".to_string(), url]);
    }
    table(out, &["Field", "Value"], rows);
}

fn section_assessor(out: &mut String, data: &ReportData) {
    let Some(card) = &data.assessor else {
        return;
    };
    out.push_str("<h2>Assessor card</h2>\n");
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
    let Some(report) = &data.permits else {
        return;
    };
    out.push_str("<h2>Permits and plans</h2>\n");
    match report.status {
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
    let has_gap = data.gaps.iter().any(|gap| gap.section == "Sale history");
    let town_line = town_record_sale_line(data);
    if data.transfers.is_empty() && has_gap && town_line.is_none() {
        return;
    }
    out.push_str("<h2>Sale history</h2>\n");
    if data.transfers.is_empty() {
        if let Some(line) = town_line {
            let _ = writeln!(out, "<p>{}</p>", esc(&line));
        }
        let _ = writeln!(out, "<p>{}</p>", esc(empty_sales_note(data)));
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
    let queried = data
        .deed
        .as_ref()
        .is_some_and(|deed| deed.status == crate::town::deed::DeedStatus::Queried);
    let has_rows = data.deed.as_ref().is_some_and(|deed| !deed.rows.is_empty());
    if !queried && !has_rows {
        return;
    }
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
                let links = data.parcel_links();
                match (&links.land_records_url, &links.land_records_label) {
                    (Some(url), Some(label)) => {
                        let _ = writeln!(
                            out,
                            "<p>Not queried. Land records: <a href=\"{}\">{}</a>.</p>",
                            esc(url),
                            esc(label)
                        );
                    }
                    _ => {
                        let _ = writeln!(
                            out,
                            "<p>Not queried. No RECORDhub deed index is configured for {}. The town clerk handles land records.</p>",
                            esc(town)
                        );
                    }
                }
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
        None => {}
    }
    gaps_for(out, data, "Deed index");
}

fn section_comps(out: &mut String, data: &ReportData) {
    let Some(comps) = &data.comps else {
        return;
    };
    if comps.comps.is_empty() {
        return;
    }
    out.push_str("<h2>Comps</h2>\n");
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
    gaps_for(out, data, "Comps");
    out.push_str(CMA_REVIEW_HTML);
}

const CMA_REVIEW_HTML: &str = "<h3>CMA review</h3>\n\
<p>The range is size-only; review condition, view, water, lot, and time, and compare the active list prices before setting a price.</p>\n";

fn section_active_comps(out: &mut String, data: &ReportData) {
    let Some(active) = &data.active_comps else {
        return;
    };
    if active.comps.is_empty() {
        return;
    }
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
    let Some(rentals) = &data.rentals else {
        return;
    };
    if rentals.comps.is_empty() {
        return;
    }
    out.push_str("<h2>Rentals</h2>\n");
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

    for gap in &rentals.gaps {
        let _ = writeln!(out, "<p class=\"gap\">{}</p>", esc(&gap.message));
    }
}

fn section_market(out: &mut String, data: &ReportData) {
    let Some(market) = &data.market else {
        return;
    };
    if market.points.is_empty() {
        return;
    }
    out.push_str("<h2>Market</h2>\n");
    let retrieved = market.points[0].retrieved_at.as_str();
    match market.county.as_ref() {
        Some(county) => {
            let _ = writeln!(
                out,
                "<p>ZIP {}, {}. Market data retrieved {}.</p>",
                esc(&market.zip),
                esc(&county.name),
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
    let sources = market_sources(&market.points, &market.gaps);
    let _ = writeln!(
        out,
        "<p>Source: {}. Retrieved {}.</p>",
        esc(&sources),
        esc(retrieved)
    );
    gaps_for(out, data, "Market");
}

fn section_build(out: &mut String, data: &ReportData) {
    let (existing, present) = existing_building(data);
    if !present && data.build.is_none() {
        return;
    }
    out.push_str("<h2>Build</h2>\n");
    if present {
        out.push_str("<h3>Existing building</h3>\n");
        table(out, &["Item", "Value", "Source"], existing);
    }
    if let Some(build) = &data.build {
        out.push_str("<h3>New construction</h3>\n");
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
    gaps_for(out, data, "Build");
}

fn section_flood(out: &mut String, data: &ReportData) {
    let Some(flood) = &data.flood else {
        return;
    };
    if flood.gap.is_some() {
        return;
    }
    let date = flood.retrieved_at.as_str();
    let mut rows = Vec::new();
    if let Some(zone) = flood.zone_label() {
        rows.push(flood_row("Flood zone", zone, date));
    }
    if let Some(subtype) = &flood.subtype {
        rows.push(flood_row("Subtype", subtype.clone(), date));
    }
    if let Some(sfha) = flood.sfha {
        rows.push(flood_row(
            "Special Flood Hazard Area",
            if sfha { "Yes" } else { "No" }.to_string(),
            date,
        ));
    }
    if let Some(elevation) = flood.base_flood_elevation {
        rows.push(flood_row(
            "Base flood elevation",
            trim_number(elevation),
            date,
        ));
    }
    if rows.is_empty() {
        return;
    }
    out.push_str("<h2>Flood</h2>\n");
    table(out, &["Field", "Value", "Source", "Retrieved"], rows);
    if let Some(note) = &flood.sample_note {
        let _ = writeln!(out, "<p>Note: {}</p>", esc(note));
    }
    gaps_for(out, data, "Flood");
}

fn flood_row(label: &str, value: String, date: &str) -> Vec<String> {
    vec![
        label.to_string(),
        value,
        "FEMA NFHL".to_string(),
        date.to_string(),
    ]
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
