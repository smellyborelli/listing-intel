use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use listing_intel_core::{
    Error, FredHttp, HttpTransport, ParcelReport, Result, TownHttp, Transfer, VcgiClient,
    ZillowHttp, default_cache_dir, doctor, doctor_full, transfers_for_span,
};

mod commands;

use commands::build::BuildArgs;
use commands::cards::CardsArgs;
use commands::comps::CompsArgs;
use commands::fixtures_dir;
use commands::market::MarketArgs;
use commands::offline::OfflineArgs;
use commands::rentals::RentalsArgs;
use commands::report::ReportArgs;
use commands::town::TownArgs;

/// Property research packs for Vermont listings and buyers.
#[derive(Debug, Parser)]
#[command(name = "listing-intel", version, about)]
struct Cli {
    /// Use bundled VCGI fixtures and skip network sources.
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
// The report variant carries the most flags; the enum is built once at startup.
#[allow(clippy::large_enum_variant)]
enum Command {
    /// Resolve an address to a parcel and its recorded transfers.
    Parcel {
        #[arg(long)]
        address: String,
        #[arg(long)]
        town: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Look up one year of Vermont PTT archive records for a SPAN.
    Ptt {
        #[arg(long)]
        span: String,
        #[arg(long)]
        year: u16,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        cache_dir: Option<PathBuf>,
    },
    /// Filter and summarize the agent's MLS CSV export.
    Comps {
        /// Path to the MLS CSV export.
        #[arg(long)]
        csv: PathBuf,
        /// Path to the MLS active/pending CSV export.
        #[arg(long)]
        active_csv: Option<PathBuf>,
        /// Remove this address from the comp set and report it as the subject.
        #[arg(long)]
        subject_address: Option<String>,
        /// Subject living area. Enables the size-only naive adjustment.
        #[arg(long)]
        subject_sqft: Option<f64>,
        /// Window length in months, counted back from --as-of.
        #[arg(long)]
        months: Option<u32>,
        /// Window end date in YYYY-MM-DD. Defaults to today.
        #[arg(long)]
        as_of: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Summarize the agent's rental CSV export.
    Rentals {
        /// Path to the rental CSV export.
        #[arg(long)]
        csv: PathBuf,
        /// Remove this address from the rental set.
        #[arg(long)]
        subject_address: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Read FRED and Zillow market history for a ZIP.
    Market {
        #[arg(long)]
        zip: String,
        #[arg(long)]
        json: bool,
        /// Download the Zillow files even when a cache file exists.
        #[arg(long)]
        refresh: bool,
    },
    /// Planning cost stack for one living area and build tier.
    Build {
        /// Living area in square feet. Greater than 0 and at most 6000.
        #[arg(long)]
        sqft: u32,
        /// builder_grade, production, custom, timber, or modular.
        #[arg(long, default_value = "custom")]
        tier: String,
        /// Add the well adder to the site items.
        #[arg(long)]
        well: bool,
        /// Add the power service upgrade adder to the site items.
        #[arg(long)]
        power: bool,
        #[arg(long)]
        json: bool,
    },
    /// The 15-item "not on the net" checklist with a route for each item.
    Offline {
        #[arg(long)]
        address: String,
        #[arg(long)]
        json: bool,
    },
    /// The town's grand list assessment and current tax rates.
    Town {
        #[arg(long)]
        address: String,
        #[arg(long)]
        town: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Print the paste-assisted source cards for one parcel.
    Cards {
        #[arg(long)]
        address: String,
        #[arg(long)]
        town: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Assemble the full property research pack.
    Report {
        #[arg(long)]
        address: String,
        #[arg(long)]
        town: Option<String>,
        #[arg(long)]
        zip: Option<String>,
        /// Path to the MLS CSV export.
        #[arg(long)]
        csv: Option<PathBuf>,
        /// Path to the MLS active/pending CSV export.
        #[arg(long)]
        active_csv: Option<PathBuf>,
        /// Path to the rental CSV export.
        #[arg(long)]
        rentals_csv: Option<PathBuf>,
        /// Subject living area for the size-only comp adjustment.
        #[arg(long)]
        subject_sqft: Option<f64>,
        /// Living area for the build cost stack.
        #[arg(long)]
        sqft: Option<u32>,
        /// List price in dollars, copied from the MLS or listing page.
        #[arg(long)]
        list_price: Option<i64>,
        /// Year built, copied from the MLS or listing page.
        #[arg(long)]
        year: Option<i64>,
        /// Bedrooms, copied from the MLS or listing page.
        #[arg(long)]
        beds: Option<f64>,
        /// Bathrooms, copied from the MLS or listing page.
        #[arg(long)]
        baths: Option<f64>,
        /// The listing page URL the listing facts came from.
        #[arg(long)]
        listing_url: Option<String>,
        /// The MLS id shown on that listing page.
        #[arg(long)]
        mls_id: Option<String>,
        /// SPAN, copied from a record when VCGI did not resolve one.
        #[arg(long)]
        span: Option<String>,
        /// Owner of record, copied from a record.
        #[arg(long)]
        owner: Option<String>,
        /// Acreage, copied from a record.
        #[arg(long)]
        acres: Option<f64>,
        /// Total assessed value in dollars.
        #[arg(long)]
        assessed: Option<i64>,
        /// Building value in dollars.
        #[arg(long)]
        building_value: Option<i64>,
        /// Land value in dollars.
        #[arg(long)]
        land_value: Option<i64>,
        /// Last sale date, for example 2021-06-15.
        #[arg(long)]
        last_sale_date: Option<String>,
        /// Last sale price in dollars.
        #[arg(long)]
        last_sale_price: Option<i64>,
        /// Deed book.
        #[arg(long)]
        book: Option<String>,
        /// Deed page.
        #[arg(long)]
        page: Option<String>,
        /// Annual tax in dollars.
        #[arg(long)]
        tax: Option<f64>,
        /// The town record page the tax, last sale, and current deed came from.
        #[arg(long)]
        town_record_url: Option<String>,
        /// The source name shown for that page. Defaults to "town record".
        #[arg(long, default_value = "town record")]
        town_record_label: String,
        /// The source name for the annual tax when it came from another page.
        #[arg(long)]
        tax_source_label: Option<String>,
        /// The page the annual tax came from. Defaults to --town-record-url.
        #[arg(long)]
        tax_source_url: Option<String>,
        /// True when the annual tax is an estimate, not the bill.
        #[arg(long)]
        tax_estimated: bool,
        /// The CAMA card note: owner, sale, beds, or stale values the card shows.
        #[arg(long)]
        cama_note: Option<String>,
        /// The exact property-record-card (CAMA) URL.
        #[arg(long)]
        cama_source_url: Option<String>,
        /// How the annual tax estimate was built: the class split, the rates,
        /// and any benefit charges the rate card states.
        #[arg(long)]
        tax_basis: Option<String>,
        /// The source name for the last sale when it came from another page.
        #[arg(long)]
        sale_source_label: Option<String>,
        /// The page the last sale came from. Defaults to --town-record-url.
        #[arg(long)]
        sale_source_url: Option<String>,
        /// The source name for the current deed when it came from another page.
        #[arg(long)]
        deed_source_label: Option<String>,
        /// The page the current deed came from. Defaults to --town-record-url.
        #[arg(long)]
        deed_source_url: Option<String>,
        /// Current deed date, for example 2012-07-02.
        #[arg(long)]
        deed_date: Option<String>,
        /// Current deed book.
        #[arg(long)]
        deed_book: Option<String>,
        /// Current deed page.
        #[arg(long)]
        deed_page: Option<String>,
        /// builder_grade, production, custom, timber, or modular. Adds the
        /// new-construction stack; needs --sqft.
        #[arg(long)]
        tier: Option<String>,
        /// Add one year of Vermont PTT archive records.
        #[arg(long)]
        ptt_year: Option<u16>,
        /// Saved VGSI assessor parcel page.
        #[arg(long)]
        assessor_paste: Option<PathBuf>,
        /// Saved VTDEC WWDocs results or project page.
        #[arg(long)]
        permits_paste: Option<PathBuf>,
        /// RECORDhub index rows copied into a TSV or CSV.
        #[arg(long)]
        deed_paste: Option<PathBuf>,
        /// Saved VGSI property card PDF copied into records/assessor/.
        #[arg(long)]
        assessor_pdf: Option<PathBuf>,
        /// Saved WWDocs project page PDF copied into records/permits/.
        #[arg(long)]
        permits_pdf: Option<PathBuf>,
        /// Folder of plan PDFs downloaded from WWDocs, copied into records/permits/plans/.
        #[arg(long)]
        plans_dir: Option<PathBuf>,
        /// Saved RECORDhub index PDF copied into records/deed/.
        #[arg(long)]
        deed_pdf: Option<PathBuf>,
        /// Folder of saved records, copied into the matching category folders.
        #[arg(long)]
        records_dir: Option<PathBuf>,
        /// Do not extract text from saved PDFs and images.
        #[arg(long)]
        no_ocr: bool,
        /// Skip the town grand list and tax record.
        #[arg(long)]
        no_town: bool,
        /// Output directory. Defaults to reports/<address-slug>/.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Write the pack to ~/Desktop/listing-intel-<slug>/.
        #[arg(long)]
        desktop: bool,
        #[arg(long)]
        json: bool,
    },
    /// Check the VCGI endpoints, plus all sources with --full.
    Doctor {
        /// Also check FEMA NFHL, FRED, and Zillow ZHVI.
        #[arg(long)]
        full: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(error.exit_code() as u8)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let offline = cli.offline;
    match cli.command {
        Command::Parcel {
            address,
            town,
            json,
        } => run_parcel(&address, town.as_deref(), json, offline),
        Command::Ptt {
            span,
            year,
            json,
            cache_dir,
        } => run_ptt(&span, year, json, cache_dir),
        Command::Comps {
            csv,
            active_csv,
            subject_address,
            subject_sqft,
            months,
            as_of,
            json,
        } => commands::comps::run(CompsArgs {
            csv,
            active_csv,
            subject_address,
            subject_sqft,
            months,
            as_of,
            json,
        }),
        Command::Rentals {
            csv,
            subject_address,
            json,
        } => commands::rentals::run(RentalsArgs {
            csv,
            subject_address,
            json,
        }),
        Command::Market { zip, json, refresh } => {
            commands::market::run(MarketArgs { zip, json, refresh })
        }
        Command::Build {
            sqft,
            tier,
            well,
            power,
            json,
        } => commands::build::run(BuildArgs {
            sqft,
            tier,
            well,
            power,
            json,
        }),
        Command::Offline { address, json } => commands::offline::run(OfflineArgs { address, json }),
        Command::Town {
            address,
            town,
            json,
        } => commands::town::run(TownArgs {
            address,
            town,
            json,
        }),
        Command::Cards {
            address,
            town,
            json,
        } => commands::cards::run(CardsArgs {
            address,
            town,
            json,
        }),
        Command::Report {
            address,
            town,
            zip,
            csv,
            active_csv,
            rentals_csv,
            subject_sqft,
            sqft,
            list_price,
            year,
            beds,
            baths,
            listing_url,
            mls_id,
            span,
            owner,
            acres,
            assessed,
            building_value,
            land_value,
            last_sale_date,
            last_sale_price,
            book,
            page,
            tax,
            town_record_url,
            town_record_label,
            tax_source_label,
            tax_source_url,
            tax_estimated,
            cama_note,
            cama_source_url,
            tax_basis,
            sale_source_label,
            sale_source_url,
            deed_source_label,
            deed_source_url,
            deed_date,
            deed_book,
            deed_page,
            tier,
            ptt_year,
            assessor_paste,
            permits_paste,
            deed_paste,
            assessor_pdf,
            permits_pdf,
            plans_dir,
            deed_pdf,
            records_dir,
            no_ocr,
            no_town,
            out,
            desktop,
            json,
        } => commands::report::run(ReportArgs {
            address,
            town,
            zip,
            csv,
            active_csv,
            rentals_csv,
            subject_sqft,
            sqft,
            list_price,
            year,
            beds,
            baths,
            listing_url,
            mls_id,
            span,
            owner,
            acres,
            assessed,
            building_value,
            land_value,
            last_sale_date,
            last_sale_price,
            book,
            page,
            tax,
            town_record_url,
            town_record_label,
            tax_source_label,
            tax_source_url,
            tax_estimated,
            cama_note,
            cama_source_url,
            tax_basis,
            sale_source_label,
            sale_source_url,
            deed_source_label,
            deed_source_url,
            deed_date,
            deed_book,
            deed_page,
            tier,
            ptt_year,
            assessor_paste,
            permits_paste,
            deed_paste,
            assessor_pdf,
            permits_pdf,
            plans_dir,
            deed_pdf,
            records_dir,
            no_ocr,
            no_town,
            out,
            desktop,
            json,
            offline,
        }),
        Command::Doctor { full } => run_doctor(full),
    }
}

fn run_ptt(span: &str, year: u16, json: bool, cache_dir: Option<PathBuf>) -> Result<()> {
    let cache_dir = cache_dir.unwrap_or_else(default_cache_dir);
    let lookup = transfers_for_span(year, span, &cache_dir)?;

    eprintln!(
        "zip: {} ({})",
        lookup.archive.path.display(),
        if lookup.archive.from_cache {
            "from cache"
        } else {
            "downloaded"
        }
    );

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&lookup.transfers)
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
    } else {
        print_ptt(&lookup.transfers, span, year);
    }
    Ok(())
}

fn print_ptt(transfers: &[Transfer], span: &str, year: u16) {
    if transfers.is_empty() {
        println!("No PTT records for {span} in {year}.");
        return;
    }

    for (index, transfer) in transfers.iter().enumerate() {
        if index > 0 {
            println!();
        }
        println!(
            "{}  {}  {}",
            transfer.close_date.as_deref().unwrap_or("-"),
            transfer
                .price
                .map(|price| format!("${}", with_commas(price as i64)))
                .unwrap_or_else(|| "-".to_string()),
            transfer.span
        );
        println!("  Street: {}", transfer.street.as_deref().unwrap_or("-"));
        println!("  Town: {}", transfer.town.as_deref().unwrap_or("-"));
        println!("  Seller: {}", transfer.seller.as_deref().unwrap_or("-"));
        println!("  Buyer: {}", transfer.buyer.as_deref().unwrap_or("-"));
        println!("  DLN: {}", transfer.dln.as_deref().unwrap_or("-"));
        println!("  Source: {}", transfer.source);
    }
}

fn run_parcel(address: &str, town: Option<&str>, json: bool, offline: bool) -> Result<()> {
    let transport = HttpTransport::new()?;
    let client = if offline {
        VcgiClient::with_fixtures(transport, fixtures_dir())
    } else {
        VcgiClient::online(transport)
    };

    let report = client.parcel(address, town)?;
    if json {
        println!("{}", report.to_json_pretty()?);
    } else {
        print_human(&report);
    }
    Ok(())
}

fn print_human(report: &ParcelReport) {
    let parcel = &report.parcel;

    println!("Address: {}", parcel.address);
    println!("SPAN: {}", parcel.span);
    println!("Town: {}", parcel.town);
    println!("Owner: {}", parcel.owner.as_deref().unwrap_or("unknown"));
    println!(
        "Acres: {}",
        parcel
            .acres
            .map(|acres| acres.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    );
    println!(
        "{}",
        value_line("Land value", parcel.land_value, parcel.gl_year)
    );
    println!(
        "{}",
        value_line(
            "Improvement value",
            parcel.improvement_value,
            parcel.gl_year
        )
    );
    println!(
        "{}",
        value_line("Total value", parcel.total_value, parcel.gl_year)
    );
    println!();

    println!("Transfers:");
    if report.transfers.is_empty() {
        println!("  none recorded");
    } else {
        println!("  {:<12} {:>12}  {:<14} Exemption", "Date", "Price", "Deed");
        for transfer in &report.transfers {
            let date = transfer.close_date.as_deref().unwrap_or("-");
            let price = transfer
                .price
                .map(|price| format!("${}", with_commas(price as i64)))
                .unwrap_or_else(|| "-".to_string());
            let deed = match (&transfer.deed_book, &transfer.deed_page) {
                (Some(book), Some(page)) => format!("{book}/{page}"),
                (Some(book), None) => book.clone(),
                (None, Some(page)) => page.clone(),
                (None, None) => "-".to_string(),
            };
            println!(
                "  {:<12} {:>12}  {:<14} {}",
                date,
                price,
                deed,
                transfer.exemption.as_deref().unwrap_or("-")
            );
        }
    }
    println!();

    println!("Sources:");
    for source in &report.sources {
        println!("  {} (retrieved {})", source.url, source.retrieved_at);
    }
}

fn value_line(label: &str, value: Option<i64>, year: Option<i32>) -> String {
    let amount = value
        .map(|value| format!("${}", with_commas(value)))
        .unwrap_or_else(|| "unknown".to_string());
    let year = year
        .map(|year| year.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    format!("{label}: {amount} (Value year {year})")
}

fn with_commas(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    if value < 0 { format!("-{out}") } else { out }
}

fn run_doctor(full: bool) -> Result<()> {
    let transport = HttpTransport::new()?;
    let checks = if full {
        let fred = FredHttp::new()?;
        let zillow = ZillowHttp::new()?;
        let town = TownHttp::new()?;
        doctor_full(&transport, &fred, &zillow, &town)
    } else {
        doctor(&transport)
    };
    let passed = checks.iter().filter(|check| check.ok).count();

    for check in &checks {
        let verdict = if check.ok { "OK" } else { "FAIL" };
        let status = check
            .status
            .map(|status| format!("HTTP {status}"))
            .unwrap_or_else(|| "no status".to_string());
        println!("{}: {} ({})", check.name, verdict, status);
        if let Some(error) = &check.error {
            println!("  {error}");
        }
    }
    println!("{passed} of {} OK", checks.len());

    if passed == checks.len() {
        Ok(())
    } else {
        Err(Error::BadInput(format!(
            "{} of {} endpoints OK",
            passed,
            checks.len()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_parses_the_listing_fact_flags() {
        let cli = Cli::try_parse_from([
            "listing-intel",
            "report",
            "--address",
            "10523 Route 12",
            "--sqft",
            "1988",
            "--list-price",
            "275000",
            "--year",
            "1969",
            "--beds",
            "3",
            "--baths",
            "2",
            "--listing-url",
            "https://www.prime.one/property/7321456",
            "--mls-id",
            "7321456",
        ])
        .expect("listing flags parse");

        match cli.command {
            Command::Report {
                sqft,
                list_price,
                year,
                beds,
                baths,
                listing_url,
                mls_id,
                ..
            } => {
                assert_eq!(sqft, Some(1988));
                assert_eq!(list_price, Some(275_000));
                assert_eq!(year, Some(1969));
                assert_eq!(beds, Some(3.0));
                assert_eq!(baths, Some(2.0));
                assert_eq!(
                    listing_url.as_deref(),
                    Some("https://www.prime.one/property/7321456")
                );
                assert_eq!(mls_id.as_deref(), Some("7321456"));
            }
            other => panic!("expected report, got {other:?}"),
        }
    }

    #[test]
    fn report_parses_the_town_record_flags() {
        let cli = Cli::try_parse_from([
            "listing-intel",
            "report",
            "--address",
            "1 Test Road",
            "--town-record-url",
            "https://example.test/record",
            "--town-record-label",
            "city record",
            "--deed-date",
            "2012-07-02",
            "--deed-book",
            "1180",
            "--deed-page",
            "272",
        ])
        .expect("town record flags parse");

        match cli.command {
            Command::Report {
                town_record_url,
                town_record_label,
                deed_date,
                deed_book,
                deed_page,
                ..
            } => {
                assert_eq!(
                    town_record_url.as_deref(),
                    Some("https://example.test/record")
                );
                assert_eq!(town_record_label, "city record");
                assert_eq!(deed_date.as_deref(), Some("2012-07-02"));
                assert_eq!(deed_book.as_deref(), Some("1180"));
                assert_eq!(deed_page.as_deref(), Some("272"));
            }
            other => panic!("expected report, got {other:?}"),
        }
    }

    #[test]
    fn report_parses_the_per_fact_source_flags_and_the_estimate_flag() {
        let cli = Cli::try_parse_from([
            "listing-intel",
            "report",
            "--address",
            "1 Test Road",
            "--tax-source-label",
            "rate card",
            "--tax-source-url",
            "https://example.test/rate-card",
            "--sale-source-label",
            "sales report",
            "--sale-source-url",
            "https://example.test/sales",
            "--deed-source-label",
            "VCGI transfers",
            "--deed-source-url",
            "https://example.test/transfers",
            "--tax-estimated",
        ])
        .expect("per-fact source flags parse");

        match cli.command {
            Command::Report {
                tax_source_label,
                tax_source_url,
                sale_source_label,
                sale_source_url,
                deed_source_label,
                deed_source_url,
                tax_estimated,
                ..
            } => {
                assert_eq!(tax_source_label.as_deref(), Some("rate card"));
                assert_eq!(
                    tax_source_url.as_deref(),
                    Some("https://example.test/rate-card")
                );
                assert_eq!(sale_source_label.as_deref(), Some("sales report"));
                assert_eq!(
                    sale_source_url.as_deref(),
                    Some("https://example.test/sales")
                );
                assert_eq!(deed_source_label.as_deref(), Some("VCGI transfers"));
                assert_eq!(
                    deed_source_url.as_deref(),
                    Some("https://example.test/transfers")
                );
                assert!(tax_estimated);
            }
            other => panic!("expected report, got {other:?}"),
        }
    }

    #[test]
    fn the_per_fact_sources_default_to_nothing_and_the_tax_to_a_bill() {
        let cli = Cli::try_parse_from(["listing-intel", "report", "--address", "1 Test Road"])
            .expect("report parses");

        match cli.command {
            Command::Report {
                tax_source_url,
                tax_source_label,
                sale_source_url,
                sale_source_label,
                deed_source_url,
                deed_source_label,
                tax_estimated,
                ..
            } => {
                assert!(tax_source_url.is_none());
                assert!(tax_source_label.is_none());
                assert!(sale_source_url.is_none());
                assert!(sale_source_label.is_none());
                assert!(deed_source_url.is_none());
                assert!(deed_source_label.is_none());
                assert!(!tax_estimated);
            }
            other => panic!("expected report, got {other:?}"),
        }
    }

    #[test]
    fn the_town_record_label_defaults_to_the_plain_name() {
        let cli = Cli::try_parse_from(["listing-intel", "report", "--address", "1 Test Road"])
            .expect("report parses");

        match cli.command {
            Command::Report {
                town_record_label,
                town_record_url,
                ..
            } => {
                assert_eq!(town_record_label, "town record");
                assert!(town_record_url.is_none());
            }
            other => panic!("expected report, got {other:?}"),
        }
    }
}
