use std::path::PathBuf;
use std::process::Command;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("listing-intel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn install_script_copies_the_skill_and_binaries_and_prints_the_path() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let home = temp_dir("install-home");

    let output = Command::new("bash")
        .arg(root.join("scripts/install-skill.sh"))
        .current_dir(&root)
        .env("HOME", &home)
        .output()
        .expect("run install-skill.sh");

    assert!(
        output.status.success(),
        "installer failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let dest = home.join(".agents/skills/listing-intel");
    assert!(dest.join("SKILL.md").is_file());
    assert!(dest.join("bin/listing-intel").is_file());
    assert!(dest.join("bin/listing-intel-ocr").is_file());

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(&format!("Installed: {}", dest.join("SKILL.md").display())));

    let _ = std::fs::remove_dir_all(&home);
}
