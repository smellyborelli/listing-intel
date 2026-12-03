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
