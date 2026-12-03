//! `report` — assemble the property research pack.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use listing_intel_core::sources::{fema, fred, zillow};
use listing_intel_core::{
    CERTIFICATE_OF_OCCUPANCY_FILE, CamaCard, CompsOptions, CsvSource, DEED_FILE, DeedReport, Error,
    HttpTransport, MarketReport, PERMITS_FILE, ParcelLinks, PermitQuery, PermitReport,
    PermitStatus, RecordContext, RecordFacts, RecordSources, RentalCsvSource, RentalsOptions,
    ReportData, ReportGap, Result, SURVEY_FILE, TownHttp, Transfer, VcgiClient, WELL_LOG_FILE,
    ZONING_FILE, analyze, analyze_rentals, build_stack, canonical_zip_url, collect_town_text,
    default_cache_dir, default_town_cache_dir, load_active, lookup_town, not_configured_gap,
    parse_assessor_card, parse_deed_paste, parse_permit_page, prepare_records, retrieved_at_today,
    slug_from_address, supplied_canonical, title_case_town, town_config, town_hint, town_sources,
    transfers_for_span, zip_from_address,
};

use super::cards::WWDOCS_ORIGIN;
use super::fixtures_dir;

/// Everything the `report` subcommand accepts.
#[derive(Debug, Clone)]
pub struct ReportArgs {
    pub address: String,
    pub town: Option<String>,
    pub zip: Option<String>,
    pub csv: Option<PathBuf>,
    pub active_csv: Option<PathBuf>,
    pub rentals_csv: Option<PathBuf>,
    pub subject_sqft: Option<f64>,
    pub sqft: Option<u32>,
    /// Listing facts the agent copied from the MLS or listing page. They fill
    /// the existing-building table with source `requested`.
    pub list_price: Option<i64>,
    pub year: Option<i64>,
    pub beds: Option<f64>,
    pub baths: Option<f64>,
    /// The listing page and MLS id those facts came from. They make the
    /// listing rows traceable inside the pack.
    pub listing_url: Option<String>,
    pub mls_id: Option<String>,
    /// Deal-sheet facts copied from a record or the listing. They fill the
    /// deal sheet with source `requested` when no live source supplies a row.
    pub span: Option<String>,
    pub owner: Option<String>,
    pub acres: Option<f64>,
    pub assessed: Option<i64>,
    pub building_value: Option<i64>,
    pub land_value: Option<i64>,
    pub last_sale_date: Option<String>,
    pub last_sale_price: Option<i64>,
    pub book: Option<String>,
    pub page: Option<String>,
    pub tax: Option<f64>,
    /// The town record page the tax, last sale, and current deed came from.
    pub town_record_url: Option<String>,
    /// The name shown as that page's source, for example `City assessor record`.
    pub town_record_label: String,
    /// The page and name for each town-record fact when they came from
    /// different documents. `None` falls back to the town record page.
    pub tax_source_url: Option<String>,
    pub tax_source_label: Option<String>,
    pub sale_source_url: Option<String>,
    pub sale_source_label: Option<String>,
    pub deed_source_url: Option<String>,
    pub deed_source_label: Option<String>,
    /// True when the annual tax is an estimate, not the bill.
    pub tax_estimated: bool,
    /// The CAMA card note and the exact card URL the caller read.
    pub cama_note: Option<String>,
    pub cama_source_url: Option<String>,
    /// How the estimated annual tax was built: split, rates, benefit charges.
    pub tax_basis: Option<String>,
    /// The current deed, when it differs from the last-sale deed.
    pub deed_date: Option<String>,
    pub deed_book: Option<String>,
    pub deed_page: Option<String>,
    /// The cost-stack tier, only when the caller asked for a new-build stack.
    pub tier: Option<String>,
    pub ptt_year: Option<u16>,
    pub assessor_paste: Option<PathBuf>,
    pub permits_paste: Option<PathBuf>,
    pub deed_paste: Option<PathBuf>,
    pub assessor_pdf: Option<PathBuf>,
    pub permits_pdf: Option<PathBuf>,
    pub plans_dir: Option<PathBuf>,
    pub deed_pdf: Option<PathBuf>,
    /// Folder of saved records, copied into the matching categories.
    pub records_dir: Option<PathBuf>,
    /// Skip text extraction for saved PDFs and images.
    pub no_ocr: bool,
    pub no_town: bool,
    pub out: Option<PathBuf>,
    /// Write the pack to ~/Desktop/listing-intel-<slug>/.
    pub desktop: bool,
    pub json: bool,
    pub offline: bool,
}

pub fn run(args: ReportArgs) -> Result<()> {
    let address = args.address.trim().to_string();
    if address.is_empty() {
        return Err(Error::BadInput("--address is empty".to_string()));
    }

    let generated_at = retrieved_at_today();
    let zip = zip_from_address(&address).or_else(|| {
        args.zip
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    });
    let mut gaps = Vec::new();
    let out = match (&args.out, args.desktop) {
        (Some(out), false) => out.clone(),
        (None, true) => desktop_pack_dir(&address)?,
        (Some(_), true) => {
            return Err(Error::BadInput(
                "--out and --desktop are mutually exclusive".to_string(),
            ));
        }
        (None, false) => PathBuf::from("reports").join(slug_from_address(&address)),
    };

    let parcel_client = if args.offline {
        VcgiClient::with_fixtures(HttpTransport::new()?, fixtures_dir())
    } else {
        VcgiClient::online(HttpTransport::new()?)
    };
    let mut parcel = None;
    let mut parcel_retrieved_at = None;
    let mut transfers = Vec::new();
    let mut transfers_retrieved_at = None;
    match parcel_client.parcel(&address, args.town.as_deref()) {
        Ok(report) => {
            parcel_retrieved_at = report
                .sources
                .first()
                .map(|source| source.retrieved_at.clone());
            transfers_retrieved_at = report
                .sources
                .last()
                .map(|source| source.retrieved_at.clone());
            if let Some(gap) = match_note_gap(report.match_note.as_deref()) {
                gaps.push(gap);
            }
            parcel = Some(report.parcel);
            transfers = report.transfers;
        }
        Err(error) => gaps.push(ReportGap {
            section: "Subject".to_string(),
            message: error.to_string(),
        }),
    }

    // The county comes from the live boundary layers, never a table: the town
    // polygon carries the county code, and the county polygon carries the name
    // and FIPS the FRED county series needs. It runs before the market fetch.
    let mut county = None;
    if args.offline {
        gaps.push(ReportGap {
            section: "Market".to_string(),
            message: "Offline mode: the county was not looked up from the VCGI boundary layers."
                .to_string(),
        });
    } else if let Some(parcel) = parcel.as_ref() {
        match parcel_client.county_for_town(&parcel.town) {
            Ok(Some(found)) => county = Some(found),
            Ok(None) => gaps.push(ReportGap {
                section: "Market".to_string(),
                message: format!(
                    "No VCGI county polygon matched town {}; the county house price index was skipped.",
                    parcel.town
                ),
            }),
            Err(error) => gaps.push(ReportGap {
                section: "Market".to_string(),
                message: error.to_string(),
            }),
        }
    }

    let mut town = None;
    if args.offline && !args.no_town {
        gaps.push(ReportGap {
            section: "Town assessment and tax".to_string(),
            message: "Offline mode: the town grand list and tax record were not fetched."
                .to_string(),
        });
    } else if !args.no_town {
        match parcel.as_ref() {
            Some(parcel) => {
                let town_transport = TownHttp::new()?;
                let cache_dir = default_town_cache_dir(&parcel.town);
                match lookup_town(
                    &town_transport,
                    &parcel.town,
                    parcel,
                    &cache_dir,
                    &generated_at,
                ) {
                    Ok(Some(record)) => town = Some(record),
                    Ok(None) => gaps.push(ReportGap {
                        section: "Town assessment and tax".to_string(),
                        message: not_configured_gap(
                            &parcel.town,
                            args.tax.is_some() || town_record_supplied(&args.town_record_url),
                        ),
                    }),
                    Err(error) => gaps.push(ReportGap {
                        section: "Town assessment and tax".to_string(),
                        message: error.to_string(),
                    }),
                }
            }
            None => gaps.push(ReportGap {
                section: "Town assessment and tax".to_string(),
                message: "No SPAN was resolved, so the town record was skipped.".to_string(),
            }),
        }
    }

    if let Some(gap) = zero_value_gap(
        parcel.as_ref().and_then(|parcel| parcel.total_value),
        town.as_ref().and_then(|record| record.current.assessed),
    ) {
        gaps.push(gap);
    }

    let mut ptt_url = None;
    if let Some(year) = args.ptt_year {
        if args.offline {
            gaps.push(ReportGap {
                section: "Sale history".to_string(),
                message: format!("Offline mode: PTT year {year} was not fetched."),
            });
        } else {
            match parcel.as_ref() {
                Some(parcel) => {
                    let cache_dir = default_cache_dir();
                    match transfers_for_span(year, &parcel.span, &cache_dir) {
                        Ok(lookup) => {
                            ptt_url = Some(canonical_zip_url(year));
                            for transfer in lookup.transfers {
                                if !has_same_sale(&transfers, &transfer) {
                                    transfers.push(transfer);
                                }
                            }
                        }
                        Err(error) => gaps.push(ReportGap {
                            section: "Sale history".to_string(),
                            message: error.to_string(),
                        }),
                    }
                }
                None => gaps.push(ReportGap {
                    section: "Sale history".to_string(),
                    message: format!("PTT year {year} was skipped: no SPAN was resolved"),
                }),
            }
        }
    }
    transfers.sort_by(|left, right| right.close_date.cmp(&left.close_date));

    let mut comps = None;
    let mut comps_retrieved_at = None;
    let csv_path = args
        .csv
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    if let Some(csv) = &args.csv {
        let source = CsvSource::new(csv.clone());
        let options = CompsOptions {
            subject_address: Some(address.clone()),
            subject_sqft: args.subject_sqft,
            months: None,
            as_of: None,
        };
        match analyze(&source, &options) {
            Ok(report) => {
                comps = Some(report);
                comps_retrieved_at = Some(generated_at.clone());
            }
            Err(error) => gaps.push(ReportGap {
                section: "Comps".to_string(),
                message: error.to_string(),
            }),
        }
    } else {
        gaps.push(missing_comps_gap());
    }

    let mut active_comps = None;
    let mut active_comps_retrieved_at = None;
    if let Some(csv) = &args.active_csv {
        match load_active(csv) {
            Ok(report) => {
                active_comps = Some(report);
                active_comps_retrieved_at = Some(generated_at.clone());
            }
            Err(error) => gaps.push(ReportGap {
                section: "Active competition".to_string(),
                message: error.to_string(),
            }),
        }
    }

    let mut rentals = None;
    let mut rentals_retrieved_at = None;
    let rentals_csv_path = args
        .rentals_csv
        .as_ref()
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned());
    if let Some(csv) = &args.rentals_csv {
        let source = RentalCsvSource::new(csv.clone());
        let options = RentalsOptions {
            subject_address: Some(address.clone()),
        };
        match analyze_rentals(&source, &options) {
            Ok(report) => {
                rentals = Some(report);
                rentals_retrieved_at = Some(generated_at.clone());
            }
            Err(error) => gaps.push(ReportGap {
                section: "Rentals".to_string(),
                message: error.to_string(),
            }),
        }
    } else {
        gaps.push(missing_rentals_gap());
    }

    let market = if args.offline {
        gaps.push(ReportGap {
            section: "Market".to_string(),
            message: "Offline mode: market history was not fetched.".to_string(),
        });
        None
    } else {
        match &zip {
            Some(zip) => {
                let fred_transport = fred::FredHttp::new()?;
                let fred_batch = fred::fetch_all(&fred_transport, &generated_at, county.as_ref());
                let zillow_transport = zillow::ZillowHttp::new()?;
                let zillow_batch = zillow::fetch_all(
                    &zillow_transport,
                    zip,
                    &zillow::default_zillow_cache_dir(),
                    false,
                    &generated_at,
                );
                Some(MarketReport {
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
                    county: county.clone(),
                })
            }
            None => {
                gaps.push(ReportGap {
                    section: "Market".to_string(),
                    message: "no ZIP was found in the address and --zip was not given".to_string(),
                });
                None
            }
        }
    };

    let build = match (args.tier.as_deref(), args.sqft) {
        (Some(tier), Some(sqft)) => Some(build_stack(sqft, tier, false, false)?),
        (Some(_), None) => {
            gaps.push(ReportGap {
                section: "Build".to_string(),
                message: "The new-construction stack was not built: no living area was supplied."
                    .to_string(),
            });
            None
        }
        (None, _) => None,
    };

    let flood = if args.offline {
        gaps.push(ReportGap {
            section: "Flood".to_string(),
            message: "Offline mode: the FEMA flood lookup was not run.".to_string(),
        });
        None
    } else {
        let flood_transport = HttpTransport::new()?;
        match fema::flood_lookup(
            &flood_transport,
            &address,
            args.town.as_deref(),
            &generated_at,
        ) {
            Ok(flood) => Some(flood),
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Flood".to_string(),
                    message: error.to_string(),
                });
                None
            }
        }
    };

    let assessor_paste = args.assessor_paste.as_deref().map(paste_name);
    let assessor = match &args.assessor_paste {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(html) => {
                let span = parcel
                    .as_ref()
                    .map(|parcel| parcel.span.clone())
                    .unwrap_or_default();
                match parse_assessor_card(&html, &span) {
                    Ok(card) => Some(card),
                    Err(error) => {
                        gaps.push(ReportGap {
                            section: "Assessor card".to_string(),
                            message: error.to_string(),
                        });
                        None
                    }
                }
            }
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Assessor card".to_string(),
                    message: format!("could not read {}: {error}", paste_name(path)),
                });
                None
            }
        },
        None => {
            let town = parcel
                .as_ref()
                .map(|parcel| parcel.town.clone())
                .or_else(|| args.town.clone())
                .or_else(|| town_hint(&address))
                .unwrap_or_default();
            gaps.push(ReportGap {
                section: "Assessor card".to_string(),
                message: assessor_gap(&town),
            });
            None
        }
    };

    let permits_paste = args.permits_paste.as_deref().map(paste_name);
    let permits = match &args.permits_paste {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(html) => {
                let query = PermitQuery {
                    span: parcel
                        .as_ref()
                        .map(|parcel| parcel.span.clone())
                        .unwrap_or_default(),
                    address: parcel.as_ref().map(|parcel| parcel.address.clone()),
                    town: parcel.as_ref().map(|parcel| parcel.town.clone()),
                };
                match parse_permit_page(&html, query, WWDOCS_ORIGIN) {
                    Ok(report) => Some(report),
                    Err(error) => {
                        gaps.push(ReportGap {
                            section: "Permits and plans".to_string(),
                            message: error.to_string(),
                        });
                        None
                    }
                }
            }
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Permits and plans".to_string(),
                    message: format!("could not read {}: {error}", paste_name(path)),
                });
                None
            }
        },
        None => {
            gaps.push(ReportGap {
                section: "Permits and plans".to_string(),
                message: "No WWDocs page was supplied.".to_string(),
            });
            None
        }
    };

    let town_name = parcel
        .as_ref()
        .map(|parcel| parcel.town.clone())
        .or_else(|| args.town.clone())
        .or_else(|| town_hint(&address))
        .unwrap_or_default();
    let coverage = town_config(&town_name);
    let (coverage_from, coverage_thru, deed_source) = match &coverage {
        Some(config) => (
            config.deed_index_from.clone(),
            config.deed_index_thru.clone(),
            format!("Cott RECORDhub ({} VT)", config.name),
        ),
        None => (
            String::new(),
            String::new(),
            format!("Town clerk ({town_name})"),
        ),
    };

    let deed_paste = args.deed_paste.as_deref().map(paste_name);
    let deed = match &args.deed_paste {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => match parse_deed_paste(&text) {
                Ok(rows) if !rows.is_empty() => Some(DeedReport::queried(
                    rows,
                    coverage_from.clone(),
                    coverage_thru.clone(),
                    deed_source.clone(),
                    generated_at.clone(),
                )),
                Ok(_) => {
                    gaps.push(ReportGap {
                        section: "Deed index".to_string(),
                        message: format!(
                            "The saved deed index at {} had no data rows.",
                            paste_name(path)
                        ),
                    });
                    None
                }
                Err(error) => {
                    gaps.push(ReportGap {
                        section: "Deed index".to_string(),
                        message: error.to_string(),
                    });
                    None
                }
            },
            Err(error) => {
                gaps.push(ReportGap {
                    section: "Deed index".to_string(),
                    message: format!("could not read {}: {error}", paste_name(path)),
                });
                None
            }
        },
        None => Some(DeedReport::not_queried(
            coverage_from,
            coverage_thru,
            deed_source,
            generated_at.clone(),
        )),
    };

    let record_book_page = latest_deed_book_page(&transfers).or_else(|| {
        assessor.as_ref().and_then(|card| {
            card.book
                .clone()
                .zip(card.page.clone())
                .map(|(book, page)| format!("{book}/{page}"))
        })
    });
    let record_links = ParcelLinks::for_town(
        &town_name,
        parcel
            .as_ref()
            .map(|parcel| parcel.span.as_str())
            .unwrap_or_default(),
        record_book_page.as_deref(),
    );
    let permit_plan_documents = permits
        .as_ref()
        .map(|report| {
            report
                .projects
                .iter()
                .map(|project| project.documents_in("Approved Plans"))
                .sum()
        })
        .unwrap_or(0);
    let prepared_records = prepare_records(
        &out,
        &RecordSources {
            assessor_pdf: args.assessor_pdf.clone(),
            permits_pdf: args.permits_pdf.clone(),
            plans_dir: args.plans_dir.clone(),
            deed_pdf: args.deed_pdf.clone(),
            records_dir: args.records_dir.clone(),
            no_ocr: args.no_ocr,
        },
        &RecordContext {
            generated_at: generated_at.clone(),
            links: record_links,
            permit_plan_documents,
        },
    )?;
    gaps.extend(prepared_records.gaps);
    let records = Some(prepared_records.report);

    let town_owner = town
        .as_ref()
        .map(|record| record.current.owner.as_str())
        .or_else(|| parcel.as_ref().and_then(|parcel| parcel.owner.as_deref()));
    let town_address = parcel
        .as_ref()
        .map(|parcel| parcel.address.as_str())
        .unwrap_or(address.as_str());
    let town_text = collect_town_text(&out, town_owner, Some(town_address));

    let supplied = supplied_canonical(&out);
    let offline_notes = build_offline_notes(
        &town_name,
        permits.as_ref(),
        latest_deed_book_page(&transfers).as_deref(),
        &generated_at,
        &supplied,
    );

    let data = ReportData {
        address: address.clone(),
        town_name: (!town_name.is_empty()).then(|| town_name.clone()),
        generated_at,
        zip,
        parcel,
        parcel_retrieved_at,
        town,
        assessor,
        assessor_paste,
        permits,
        permits_paste,
        deed,
        deed_paste,
        transfers,
        transfers_retrieved_at,
        ptt_url,
        comps,
        comps_retrieved_at,
        csv_path,
        active_comps,
        active_comps_retrieved_at,
        rentals,
        rentals_retrieved_at,
        rentals_csv_path,
        market,
        build,
        requested_sqft: args.sqft,
        requested_list_price: args.list_price,
        requested_year: args.year,
        requested_beds: args.beds,
        requested_baths: args.baths,
        requested_mls_id: args.mls_id.clone(),
        requested_listing_url: args.listing_url.clone(),
        requested_span: args.span.clone(),
        requested_owner: args.owner.clone(),
        requested_acres: args.acres,
        requested_assessed: args.assessed,
        requested_building_value: args.building_value,
        requested_land_value: args.land_value,
        requested_last_sale_date: args.last_sale_date.clone(),
        requested_last_sale_price: args.last_sale_price,
        requested_book: args.book.clone(),
        requested_page: args.page.clone(),
        requested_tax: args.tax,
        cama: CamaCard {
            note: clean_flag(args.cama_note),
            url: clean_flag(args.cama_source_url),
        },
        requested_tax_basis: clean_flag(args.tax_basis),
        town_record_url: args.town_record_url.clone(),
        town_record_label: args.town_record_label.clone(),
        tax_source_url: args.tax_source_url.clone(),
        tax_source_label: args.tax_source_label.clone(),
        sale_source_url: args.sale_source_url.clone(),
        sale_source_label: args.sale_source_label.clone(),
        deed_source_url: args.deed_source_url.clone(),
        deed_source_label: args.deed_source_label.clone(),
        tax_estimated: args.tax_estimated,
        requested_deed_date: args.deed_date.clone(),
        requested_deed_book: args.deed_book.clone(),
        requested_deed_page: args.deed_page.clone(),
        // The extracted text lives in the pack. `prepare_records` copied the
        // files and wrote `<out>/records/<category>/text/`; the source folder
        // the user passed has only the PDFs.
        records_facts: pack_records_facts(&out, &address),
        flood,
        offline_notes,
        records,
        town_text,
        gaps,
    };

    let paths = data.write(&out)?;

    if args.json {
        println!(
            "{}",
            data.to_json_pretty()
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
        eprintln!("wrote {}", paths.markdown.display());
        eprintln!("wrote {}", paths.html.display());
        eprintln!("wrote {}", paths.json.display());
        eprintln!("wrote {}", paths.sources.display());
    } else {
        println!("Wrote {}", paths.markdown.display());
        println!("Wrote {}", paths.html.display());
        println!("Wrote {}", paths.json.display());
        println!("Wrote {}", paths.sources.display());
    }

    let pack = std::fs::canonicalize(&out).unwrap_or_else(|_| out.clone());
    println!("Pack: {}", pack.display());

    Ok(())
}

/// Notes under numbered offline items. Item 1 follows any parsed WWDocs report,
/// in any town. The deed and grievance notes are Killington only: no other town
/// has a RECORDhub tenant or this grievance calendar, so those items keep
/// their normal route with no note.
fn build_offline_notes(
    town: &str,
    permits: Option<&PermitReport>,
    deed_book_page: Option<&str>,
    generated_at: &str,
    supplied: &BTreeSet<String>,
) -> BTreeMap<u8, String> {
    let mut notes = BTreeMap::new();

    if let Some(permits) = permits {
        let span = &permits.queried.span;
        let note = match permits.status {
            PermitStatus::NoneOnFile => format!(
                "Checked via WWDocs on {generated_at}: no wastewater permit on file for SPAN {span}."
            ),
            PermitStatus::Found => {
                let numbers = permits
                    .projects
                    .iter()
                    .map(|project| project.project_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let numbers = if numbers.is_empty() {
                    "not reported".to_string()
                } else {
                    numbers
                };
                let certificate = if permits
                    .projects
                    .iter()
                    .any(|project| project.installation_certificate_present)
                {
                    "present"
                } else {
                    "absent"
                };
                format!(
                    "Checked via WWDocs on {generated_at}: permit {numbers}; installation certificate {certificate}."
                )
            }
        };
        notes.insert(1, note);
    }

    if town.eq_ignore_ascii_case("KILLINGTON") {
        if let Some(book_page) = deed_book_page {
            notes.insert(
                3,
                format!(
                    "Deed {book_page} located. Boundary and monuments still require a licensed surveyor."
                ),
            );
            notes.insert(
                4,
                format!(
                    "Deed index card issued for {book_page}. Easement text still requires the clerk or a title search."
                ),
            );
        }

        notes.insert(
            15,
            "2026 grievance window closed 2026-06-05. No per-parcel appeal list is published; confirm with listers@killingtontown.com."
                .to_string(),
        );
    }

    add_supplied(&mut notes, 1, PERMITS_FILE, supplied);
    add_supplied(&mut notes, 2, WELL_LOG_FILE, supplied);
    add_supplied(&mut notes, 3, SURVEY_FILE, supplied);
    add_supplied(&mut notes, 4, DEED_FILE, supplied);
    add_supplied(&mut notes, 6, ZONING_FILE, supplied);
    add_supplied(&mut notes, 7, CERTIFICATE_OF_OCCUPANCY_FILE, supplied);

    notes
}

fn add_supplied(
    notes: &mut BTreeMap<u8, String>,
    number: u8,
    file: &str,
    supplied: &BTreeSet<String>,
) {
    if !supplied.contains(file) {
        return;
    }
    let addition = format!("Supplied: {file}");
    match notes.get_mut(&number) {
        Some(note) => {
            note.push(' ');
            note.push_str(&addition);
        }
        None => {
            notes.insert(number, addition);
        }
    }
}

fn latest_deed_book_page(transfers: &[Transfer]) -> Option<String> {
    transfers
        .iter()
        .filter(|transfer| transfer.deed_book.is_some() && transfer.deed_page.is_some())
        .max_by(|left, right| left.close_date.cmp(&right.close_date))
        .map(|transfer| {
            format!(
                "{}/{}",
                transfer.deed_book.as_deref().unwrap_or_default(),
                transfer.deed_page.as_deref().unwrap_or_default()
            )
        })
}

/// A resolver match note becomes a Subject gap. The note names the stored
/// address, so a person confirms it before relying on the parcel.
fn match_note_gap(note: Option<&str>) -> Option<ReportGap> {
    note.map(|note| ReportGap {
        section: "Subject".to_string(),
        message: note.to_string(),
    })
}

/// The Assessor card gap. A registry town names its own assessor and property
/// card system; "No VGSI card was supplied" is wrong for a city whose cards
/// live on a Patriot Properties tenant.
fn assessor_gap(town: &str) -> String {
    let Some(sources) = town_sources(town) else {
        return "No VGSI card was supplied.".to_string();
    };
    let name = title_case_town(&sources.name);
    let cards_url = sources.property_cards_url.trim();
    if !cards_url.is_empty() {
        return format!(
            "No property card was supplied. {name} publishes its property cards through the {} at {} ({cards_url}); save the card and pass --assessor-paste.",
            sources.assessor_label.trim(),
            sources.property_cards_label.trim()
        );
    }
    let assessor_url = sources.assessor_url.trim();
    if !assessor_url.is_empty() {
        return format!(
            "No property card was supplied. {name} publishes the assessor record at {} ({assessor_url}); save the card and pass --assessor-paste.",
            sources.assessor_label.trim()
        );
    }
    format!(
        "No property card was supplied. {name} has no configured assessor page; ask the town lister or assessor for the card."
    )
}

fn missing_comps_gap() -> ReportGap {
    ReportGap {
        section: "Comps".to_string(),
        message: "No MLS export supplied.".to_string(),
    }
}

fn missing_rentals_gap() -> ReportGap {
    ReportGap {
        section: "Rentals".to_string(),
        message: "No rental CSV supplied.".to_string(),
    }
}

fn zero_value_gap(vcgi_total: Option<i64>, town_assessed: Option<i64>) -> Option<ReportGap> {
    if vcgi_total != Some(0) {
        return None;
    }
    match town_assessed {
        Some(0) => Some(ReportGap {
            section: "Subject".to_string(),
            message: "VCGI and the town record both show 0; confirm the listed value with the town lister.".to_string(),
        }),
        Some(_) => None,
        None => Some(ReportGap {
            section: "Subject".to_string(),
            message: "The grand list shows 0 for land and improvements. Confirm the listed value with the town lister.".to_string(),
        }),
    }
}

/// The facts read from the saved records.
///
/// They come from the pack, never from the source folder: `prepare_records`
/// copies the files into `<out>/records/` and writes the extracted text under
/// `<out>/records/<category>/text/`, so the pack root is the only tree that
/// carries both.
fn pack_records_facts(out: &Path, address: &str) -> Option<RecordFacts> {
    listing_intel_core::collect_record_facts(out, Some(address))
}

/// The paste path is reported by file name only; the full path would leak the
/// operator's directory layout into the pack.
fn paste_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "paste".to_string())
}

/// A flag is data only when it has a non-blank value.
fn clean_flag(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// True when the caller named a town record page; an empty flag counts as none.
fn town_record_supplied(url: &Option<String>) -> bool {
    url.as_deref()
        .map(str::trim)
        .is_some_and(|url| !url.is_empty())
}

fn has_same_sale(transfers: &[Transfer], candidate: &Transfer) -> bool {
    transfers.iter().any(|transfer| {
        transfer.close_date == candidate.close_date && transfer.price == candidate.price
    })
}

fn desktop_pack_dir(address: &str) -> Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or_else(|| {
            Error::BadInput("cannot find the home directory for --desktop".to_string())
        })?;
    Ok(pack_dir_in(Path::new(&home), address))
}

fn pack_dir_in(home: &Path, address: &str) -> PathBuf {
    home.join("Desktop")
        .join(format!("listing-intel-{}", slug_from_address(address)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolver_match_note_becomes_a_subject_gap() {
        let gap = match_note_gap(Some(
            "Address matched E911 \"1 US ROUTE 4\" by house number; confirm the stored address.",
        ))
        .expect("gap");

        assert_eq!(gap.section, "Subject");
        assert!(gap.message.contains("confirm the stored address"));
        assert!(match_note_gap(None).is_none());
    }

    #[test]
    fn the_assessor_gap_names_the_registry_property_cards() {
        let message = assessor_gap("MONTPELIER");

        assert!(!message.contains("No VGSI card was supplied"));
        assert!(message.contains("City assessor"));
        assert!(message.contains("City property cards"));
        assert!(message.contains("http://montpeliervt.patriotproperties.com/default.asp"));
    }

    #[test]
    fn the_assessor_gap_keeps_the_vgsi_sentence_where_no_registry_entry_exists() {
        assert_eq!(assessor_gap("KILLINGTON"), "No VGSI card was supplied.");
        assert_eq!(assessor_gap("EXAMPLE"), "No VGSI card was supplied.");
    }

    #[test]
    fn missing_csv_adds_a_comps_gap() {
        let gap = missing_comps_gap();

        assert_eq!(gap.section, "Comps");
        assert_eq!(gap.message, "No MLS export supplied.");
    }

    #[test]
    fn missing_rental_csv_adds_the_named_rentals_gap() {
        let gap = missing_rentals_gap();

        assert_eq!(gap.section, "Rentals");
        assert_eq!(gap.message, "No rental CSV supplied.");
    }

    #[test]
    fn desktop_pack_dir_uses_the_address_slug() {
        let dir = pack_dir_in(Path::new("/Users/test"), "1 Test Road, Killington, VT");

        assert_eq!(
            dir,
            PathBuf::from("/Users/test/Desktop/listing-intel-1-test-road-killington-vt")
        );
    }

    fn permit_fixture(name: &str, span: &str) -> PermitReport {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/town")
            .join(name);
        let html = std::fs::read_to_string(path).expect("fixture");
        parse_permit_page(
            &html,
            PermitQuery {
                span: span.to_string(),
                address: None,
                town: None,
            },
            "https://example.test",
        )
        .expect("permit report")
    }

    #[test]
    fn a_no_permit_paste_notes_that_wwdocs_was_checked() {
        let permits = permit_fixture("wwdocs-none.html", "999-999-10001");
        let notes = build_offline_notes(
            "KILLINGTON",
            Some(&permits),
            None,
            "2026-12-01",
            &BTreeSet::new(),
        );

        let note = notes.get(&1).expect("item 1 note");
        assert!(note.contains("Checked via WWDocs on 2026-12-01"));
        assert!(note.contains("no wastewater permit on file"));
        assert!(note.contains("SPAN 999-999-10001"));
    }

    #[test]
    fn a_found_permit_paste_notes_the_number_and_certificate() {
        let permits = permit_fixture("wwdocs-permit.html", "999-999-10002");
        let notes = build_offline_notes(
            "KILLINGTON",
            Some(&permits),
            None,
            "2026-12-01",
            &BTreeSet::new(),
        );

        let note = notes.get(&1).expect("item 1 note");
        assert!(note.contains("permit WW-9-9999"));
        assert!(note.contains("installation certificate absent"));
    }

    #[test]
    fn the_tax_appeal_note_is_killington_only() {
        let killington =
            build_offline_notes("KILLINGTON", None, None, "2026-12-01", &BTreeSet::new());
        let other_town = build_offline_notes("EXAMPLE", None, None, "2026-12-01", &BTreeSet::new());

        assert!(
            killington
                .get(&15)
                .is_some_and(|note| note.contains("2026-06-05"))
        );
        assert!(other_town.is_empty());
    }

    #[test]
    fn a_non_killington_permit_paste_still_gets_the_wwdocs_note() {
        let permits = permit_fixture("wwdocs-permit.html", "999-999-10002");
        let notes = build_offline_notes(
            "EXAMPLE",
            Some(&permits),
            None,
            "2026-12-01",
            &BTreeSet::new(),
        );

        let note = notes.get(&1).expect("item 1 note");
        assert!(note.contains("Checked via WWDocs on 2026-12-01"));
        assert!(note.contains("permit WW-9-9999"));
        assert!(!notes.contains_key(&15));
    }

    #[test]
    fn supplied_town_site_and_permit_files_are_named_in_the_notes() {
        let mut supplied = BTreeSet::new();
        supplied.insert(PERMITS_FILE.to_string());
        supplied.insert(SURVEY_FILE.to_string());
        supplied.insert(ZONING_FILE.to_string());

        let notes = build_offline_notes("EXAMPLE", None, None, "2026-12-01", &supplied);

        assert_eq!(
            notes.get(&1).map(String::as_str),
            Some("Supplied: records/permits/wwdocs-project.pdf")
        );
        assert_eq!(
            notes.get(&3).map(String::as_str),
            Some("Supplied: records/site/survey.pdf")
        );
        assert_eq!(
            notes.get(&6).map(String::as_str),
            Some("Supplied: records/town/zoning.pdf")
        );
        assert!(!notes.contains_key(&7));
    }

    #[test]
    fn a_supplied_file_appends_to_an_existing_note() {
        let permits = permit_fixture("wwdocs-permit.html", "999-999-10002");
        let mut supplied = BTreeSet::new();
        supplied.insert(PERMITS_FILE.to_string());

        let notes = build_offline_notes("EXAMPLE", Some(&permits), None, "2026-12-01", &supplied);

        let note = notes.get(&1).expect("item 1 note");
        assert!(note.contains("Checked via WWDocs"));
        assert!(note.contains("Supplied: records/permits/wwdocs-project.pdf"));
    }

    #[test]
    fn a_zero_vcgi_value_is_suppressed_when_the_town_has_a_value() {
        assert!(zero_value_gap(Some(0), Some(300_000)).is_none());
        assert!(zero_value_gap(Some(1), None).is_none());
        assert!(zero_value_gap(None, Some(0)).is_none());
    }

    #[test]
    fn a_zero_on_both_sides_is_a_named_gap() {
        let gap = zero_value_gap(Some(0), Some(0)).expect("gap");
        assert_eq!(gap.section, "Subject");
        assert!(gap.message.contains("VCGI and the town record both show 0"));

        let gap = zero_value_gap(Some(0), None).expect("gap");
        assert!(gap.message.contains("grand list shows 0"));
    }

    #[test]
    fn paste_paths_are_reduced_to_the_file_name() {
        assert_eq!(
            paste_name(Path::new("/Users/someone/private/card.html")),
            "card.html"
        );
        assert_eq!(paste_name(Path::new("")), "paste");
    }

    const PACK_GRAND_LIST: &str = "\
--- page 1 ---
SAMPLE TOWN 2026 GRAND LIST
----------------------------------------------------------------
TEST OWNER ONE & TEST OWNER TWO | MUNICIPAL HOMESTEAD NONHOMESTEAD
PO BOX 44 |
|TOTAL REAL 300,000 300,000
EXAMPLE VT 05000-0044 |SPEC EXEMPTION 0
TAX MAP: 02-2002 |
PROP DESC: 101 1 FAMILY |
911 ADDR: 9 TEST ROAD |
PARCEL ID: TESTID/ SPAN: 999-999-10002 |
HOUSESITE: 240,000 ACRES: 3.00 R1 NS |GRAND LIST 3,000.00 3,000.00
";

    const PACK_TAX_RATES: &str = "\
FY2026 Tax Rates
set the homestead tax rates at $1.7000 and the non-resident tax rate at $1.9000
";

    #[test]
    fn the_deal_sheet_reads_the_extracted_text_from_the_pack() {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-report-pack-{}-{}",
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let out = dir.join("pack");
        std::fs::create_dir_all(out.join("records/town/text")).unwrap();
        std::fs::write(
            out.join("records/town/text/grand-list.txt"),
            PACK_GRAND_LIST,
        )
        .unwrap();
        std::fs::write(out.join("records/town/text/tax-rates.txt"), PACK_TAX_RATES).unwrap();

        // The source folder carries the saved PDFs only; the extracted text is
        // written into the pack.
        let saved = dir.join("saved");
        std::fs::create_dir_all(saved.join("town")).unwrap();
        std::fs::write(
            saved.join("town/grand-list.pdf"),
            b"%PDF synthetic grand list",
        )
        .unwrap();
        std::fs::write(
            saved.join("town/tax-rates.pdf"),
            b"%PDF synthetic tax rates",
        )
        .unwrap();

        run(ReportArgs {
            address: "9 Test Road, Example, VT 05000".to_string(),
            town: None,
            zip: None,
            csv: None,
            active_csv: None,
            rentals_csv: None,
            subject_sqft: None,
            sqft: None,
            list_price: None,
            year: None,
            beds: None,
            baths: None,
            listing_url: None,
            mls_id: None,
            span: None,
            owner: None,
            acres: None,
            assessed: None,
            building_value: None,
            land_value: None,
            last_sale_date: None,
            last_sale_price: None,
            book: None,
            page: None,
            tax: None,
            town_record_url: None,
            town_record_label: "town record".to_string(),
            tax_source_url: None,
            tax_source_label: None,
            sale_source_url: None,
            sale_source_label: None,
            deed_source_url: None,
            deed_source_label: None,
            tax_estimated: false,
            cama_note: None,
            cama_source_url: None,
            tax_basis: None,
            deed_date: None,
            deed_book: None,
            deed_page: None,
            tier: None,
            ptt_year: None,
            assessor_paste: None,
            permits_paste: None,
            deed_paste: None,
            assessor_pdf: None,
            permits_pdf: None,
            plans_dir: None,
            deed_pdf: None,
            records_dir: Some(saved),
            no_ocr: true,
            no_town: true,
            out: Some(out.clone()),
            desktop: false,
            json: false,
            offline: true,
        })
        .expect("report");

        let markdown = std::fs::read_to_string(out.join("report.md")).expect("markdown");
        assert!(
            markdown.contains("current $300,000"),
            "deal sheet misses the assessed value: {markdown}"
        );
        assert!(
            markdown.contains("FY2026 resident estimate $5,100 at rate 1.7000"),
            "deal sheet misses the annual tax: {markdown}"
        );

        let data: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(out.join("data.json")).unwrap())
                .expect("data json");
        assert_eq!(data["records_facts"]["assessed"].as_i64(), Some(300_000));
        assert_eq!(data["records_facts"]["tax"].as_f64(), Some(5_100.0));

        let _ = std::fs::remove_dir_all(dir);
    }
}
