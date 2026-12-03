//! `town` — resolve a parcel and print the town's assessment and tax record.

use listing_intel_core::{
    Error, HttpTransport, Result, TownHttp, TownRecord, VcgiClient, default_town_cache_dir,
    lookup_town, retrieved_at_today,
};

/// Everything the `town` subcommand accepts.
#[derive(Debug, Clone)]
pub struct TownArgs {
    pub address: String,
    pub town: Option<String>,
    pub json: bool,
}

pub fn run(args: TownArgs) -> Result<()> {
    let address = args.address.trim().to_string();
    if address.is_empty() {
        return Err(Error::BadInput("--address is empty".to_string()));
    }

    let parcel = VcgiClient::online(HttpTransport::new()?)
        .parcel(&address, args.town.as_deref())?
        .parcel;
    let town_name = args
        .town
        .as_deref()
        .map(str::trim)
        .filter(|town| !town.is_empty())
        .unwrap_or(&parcel.town)
        .to_string();
    let transport = TownHttp::new()?;
    let cache_dir = default_town_cache_dir(&town_name);
    let record = lookup_town(
        &transport,
        &town_name,
        &parcel,
        &cache_dir,
        &retrieved_at_today(),
    )?
    .ok_or_else(|| Error::TownGap(format!("No town adapter is configured for {town_name}.")))?;

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&record)
                .map_err(|error| Error::BadInput(error.to_string()))?
        );
    } else {
        print_record(&record);
    }
    Ok(())
}

fn print_record(record: &TownRecord) {
    println!("{} town record", record.town);
    println!(
        "Grand list {}: {} (parcel {}, SPAN suffix {})",
        record.current.year,
        record.current.address,
        record.current.parcel_no,
        record.current.span_suffix
    );
    println!("Owner: {}", record.current.owner);
    println!(
        "Assessed: {} (homestead {})",
        money_int_option(record.current.assessed),
        money_int_option(record.current.homestead)
    );
    println!("Acres: {}", number_option(record.current.acres));
    if let Some(prior) = &record.prior {
        println!(
            "Prior {}: assessed {}, total tax {}",
            prior.year,
            money_int_option(prior.assessed),
            money_option(prior.total_tax)
        );
    }
    println!(
        "FY{} rates: resident {}; non-resident {}",
        record.rates.fy, record.rates.resident, record.rates.nonresident
    );
    println!(
        "Annual estimate: resident {}; non-resident {}",
        money_option(record.resident_estimate),
        money_option(record.nonresident_estimate)
    );
    let class_basis = if record.homestead_declared.is_some() {
        "HSDECL"
    } else {
        "prior CAT"
    };
    println!("Class from {class_basis}: {}", record.class);
    println!(
        "Tax change at that class: {}",
        percent_option(record.tax_delta_pct)
    );
    if !record.conflicts.is_empty() {
        println!("Conflicts:");
        for conflict in &record.conflicts {
            println!("  - {conflict}");
        }
    }
    println!("Sources:");
    for source in &record.sources {
        println!(
            "  {} ({}; retrieved {})",
            source.name, source.url, source.retrieved_at
        );
    }
}

fn money_int_option(value: Option<i64>) -> String {
    value
        .map(|value| format!("${}", with_commas(value)))
        .unwrap_or_else(|| "not reported".to_string())
}

fn money_option(value: Option<f64>) -> String {
    match value {
        Some(value) => {
            let cents = (value * 100.0).round() as i64;
            format!("${}.{:02}", with_commas(cents / 100), (cents % 100).abs())
        }
        None => "not reported".to_string(),
    }
}

fn number_option(value: Option<f64>) -> String {
    match value {
        Some(value) if value.fract() == 0.0 => format!("{}", value as i64),
        Some(value) => format!("{value:.2}"),
        None => "not reported".to_string(),
    }
}

fn percent_option(value: Option<f64>) -> String {
    match value {
        Some(value) => format!("{value:+.1}%"),
        None => "not reported".to_string(),
    }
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
