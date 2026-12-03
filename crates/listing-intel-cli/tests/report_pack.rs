use std::path::PathBuf;
use std::process::Command;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("listing-intel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn report_prints_the_pack_path_as_the_last_line() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = temp_dir("report-pack");
    let out = temp.join("pack");

    let output = Command::new(env!("CARGO_BIN_EXE_listing-intel"))
        .current_dir(&root)
        .args(["--offline", "report", "--address", "1 Test Road", "--out"])
        .arg(&out)
        .output()
        .expect("run report");

    assert!(
        output.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout.lines().last().expect("last stdout line");
    let pack = std::fs::canonicalize(&out).expect("canonical pack path");
    assert_eq!(last, format!("Pack: {}", pack.display()));
    assert!(pack.is_dir());

    let report = std::fs::read_to_string(out.join("report.md")).expect("report.md");
    assert!(!report.contains("## Assessor card (CAMA)"));
    assert!(!report.contains("Tax basis:"));
    let data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("data.json")).expect("data.json"))
            .expect("parse data.json");
    assert!(data["cama"]["note"].is_null());
    assert!(data["cama"]["url"].is_null());
    assert!(data["requested_tax_basis"].is_null());

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn a_pack_carries_the_cama_note_card_url_and_tax_basis() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = temp_dir("cama-tax-basis");
    let out = temp.join("pack");
    let note = "Owner SAMPLE OWNER TWO; sale 2019-05-01 $210,000; card beds 3";
    let card = "https://cards.example.test/parcel/999-999-10003";
    let basis = "homestead $333,000 at 1.7000; nonhomestead at 1.9000; benefit charges none";

    let output = Command::new(env!("CARGO_BIN_EXE_listing-intel"))
        .current_dir(&root)
        .args([
            "--offline",
            "report",
            "--address",
            "248 Test Lane, Montpelier, VT 05602",
            "--tax",
            "8188",
            "--tax-estimated",
            "--cama-note",
            note,
            "--cama-source-url",
            card,
            "--tax-basis",
            basis,
            "--out",
        ])
        .arg(&out)
        .output()
        .expect("run report");

    assert!(
        output.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let markdown = std::fs::read_to_string(out.join("report.md")).expect("report.md");
    assert!(markdown.contains("## Assessor card (CAMA)"));
    assert!(markdown.contains(note));
    assert!(markdown.contains(card));
    assert!(markdown.contains(&format!("Tax basis: {basis}")));

    let html = std::fs::read_to_string(out.join("report.html")).expect("report.html");
    assert!(html.contains("<h2>Assessor card (CAMA)</h2>"));
    assert!(html.contains(note));
    assert!(html.contains(card));
    assert!(html.contains(&format!("Tax basis: {basis}")));

    let data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("data.json")).expect("data.json"))
            .expect("parse data.json");
    assert_eq!(data["cama"]["note"], note);
    assert_eq!(data["cama"]["url"], card);
    assert_eq!(data["requested_tax_basis"], basis);

    let sources = std::fs::read_to_string(out.join("sources.csv")).expect("sources.csv");
    assert_eq!(sources.matches("Property record card (CAMA)").count(), 1);
    assert!(sources.contains(card));

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn a_registry_town_pack_names_its_property_card_and_cama_source() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = temp_dir("registry-gap");
    let out = temp.join("pack");

    let output = Command::new(env!("CARGO_BIN_EXE_listing-intel"))
        .current_dir(&root)
        .args([
            "--offline",
            "report",
            "--address",
            "248 Test Lane, Montpelier, VT 05602",
            "--out",
        ])
        .arg(&out)
        .output()
        .expect("run report");

    assert!(
        output.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("data.json")).expect("data.json"))
            .expect("parse data.json");

    let assessor = data["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .find(|gap| gap["section"] == "Assessor card")
        .expect("assessor gap");
    let message = assessor["message"].as_str().expect("message");
    assert!(!message.contains("No VGSI card was supplied"));
    assert!(message.contains("City assessor"));
    assert!(message.contains("http://montpeliervt.patriotproperties.com/default.asp"));

    let cama = data["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["source"] == "Property record card (CAMA)")
        .expect("CAMA source row");
    assert_eq!(
        cama["url"],
        "http://montpeliervt.patriotproperties.com/default.asp"
    );

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn a_brattleboro_pack_links_its_records_and_carries_an_unread_card_note() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = temp_dir("brattleboro-registry");
    let out = temp.join("pack");
    let note = "AxisGIS property card: session unreadable; the card was not read.";

    let output = Command::new(env!("CARGO_BIN_EXE_listing-intel"))
        .current_dir(&root)
        .args([
            "--offline",
            "report",
            "--address",
            "1 Test Hill, Brattleboro, VT 05301",
            "--town",
            "Brattleboro",
            "--cama-note",
            note,
            "--out",
        ])
        .arg(&out)
        .output()
        .expect("run report");

    assert!(
        output.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let markdown = std::fs::read_to_string(out.join("report.md")).expect("report.md");
    for line in [
        "- Assessor: [Town assessor](https://brattleboro.gov/assessors-listers).",
        "- Property cards: [AxisGIS property cards](https://www.axisgis.com/BrattleboroVT/).",
        "- Grand list: [2026 As Billed grand list](https://drive.google.com/file/d/1OwqdHxZ8PyQJfJ5UCFkS-OxWEEy3veHE/view).",
        "- Deed: [Town clerk land records](https://brattleboro.gov/land-records).",
        "- Permits, zoning, CO: [Planning and ZBA](https://brattleboro.gov/planning-services).",
        "- Tax: [Town office](https://brattleboro.gov/tax-rates-and-tax-bills).",
    ] {
        assert!(markdown.contains(line), "missing {line}\n{markdown}");
    }
    assert!(markdown.contains("## Assessor card (CAMA)"));
    assert!(markdown.contains(note));
    assert!(markdown.contains("| Card | https://www.axisgis.com/BrattleboroVT/ |"));
    assert!(!markdown.contains("town lister"));
    assert!(!markdown.contains("VGSI"));

    let sources = std::fs::read_to_string(out.join("sources.csv")).expect("sources.csv");
    assert_eq!(sources.matches("Property record card (CAMA)").count(), 1);
    assert!(sources.contains("https://www.axisgis.com/BrattleboroVT/"));

    let data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("data.json")).expect("data.json"))
            .expect("parse data.json");
    let assessor = data["gaps"]
        .as_array()
        .expect("gaps")
        .iter()
        .find(|gap| gap["section"] == "Assessor card")
        .expect("assessor gap");
    let message = assessor["message"].as_str().expect("message");
    assert!(message.contains("Brattleboro"));
    assert!(message.contains("AxisGIS property cards"));
    assert!(!message.contains("town lister"));
    assert!(!message.contains("VGSI"));

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn the_tax_rate_page_is_the_tax_source_and_the_grand_list_is_not() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let temp = temp_dir("tax-source");
    let out = temp.join("pack");
    let grand_list = "https://records.example.test/grand-list-2026";
    let rates = "https://records.example.test/tax-rates-fy2027";

    let output = Command::new(env!("CARGO_BIN_EXE_listing-intel"))
        .current_dir(&root)
        .args([
            "--offline",
            "report",
            "--address",
            "1 Test Road, Killington, VT 05751",
            "--town-record-url",
            grand_list,
            "--town-record-label",
            "Killington grand list 2026",
            "--tax",
            "8188",
            "--tax-source-label",
            "Killington tax rates",
            "--tax-source-url",
            rates,
            "--deed-date",
            "2012-07-02",
            "--deed-book",
            "1180",
            "--deed-page",
            "272",
            "--out",
        ])
        .arg(&out)
        .output()
        .expect("run report");

    assert!(
        output.status.success(),
        "report failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let markdown = std::fs::read_to_string(out.join("report.md")).expect("report.md");
    assert!(markdown.contains("| Annual tax | $8,188 | Killington tax rates |"));

    let data: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("data.json")).expect("data.json"))
            .expect("parse data.json");
    assert_eq!(data["tax_source_label"], "Killington tax rates");
    assert_eq!(data["tax_source_url"], rates);

    let sources = data["sources"].as_array().expect("sources");
    let tax = sources
        .iter()
        .find(|row| row["source"] == "Killington tax rates")
        .expect("tax source row");
    assert_eq!(tax["figure"], "Tax $8,188");
    assert_eq!(tax["url"], rates);

    let grand = sources
        .iter()
        .find(|row| row["url"] == grand_list)
        .expect("grand list row");
    assert_eq!(grand["source"], "Killington grand list 2026");
    let figure = grand["figure"].as_str().expect("grand list figure");
    assert!(figure.contains("current deed"));
    assert!(
        !figure.contains("Tax"),
        "the grand list carried the tax figure"
    );

    let _ = std::fs::remove_dir_all(&temp);
}
