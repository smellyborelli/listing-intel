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
