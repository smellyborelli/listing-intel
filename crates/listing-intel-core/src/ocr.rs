//! Text extraction from saved PDFs and images.
//!
//! The native helper does the work. This module only locates the helper and
//! runs it once per file. A missing helper is a soft failure: the records are
//! still copied and indexed, and the report names one gap.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::{Error, Result};

/// Name of the native helper binary.
pub const HELPER_NAME: &str = "listing-intel-ocr";

/// Find the helper next to the current executable, then on `PATH`.
pub fn helper_path() -> Option<PathBuf> {
    if let Ok(executable) = std::env::current_exe()
        && let Some(directory) = executable.parent()
    {
        let candidate = directory.join(HELPER_NAME);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(HELPER_NAME);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let local = std::env::current_dir().ok()?.join("bin").join(HELPER_NAME);
    local.is_file().then_some(local)
}

/// Run the helper on one file. The helper writes the text to `output`.
///
/// The helper inherits stderr, so a scan problem reaches the terminal. A
/// non-zero exit becomes an error that the records import turns into a named
/// gap for this file.
pub fn extract_text(helper: &Path, input: &Path, output: &Path) -> Result<()> {
    let status = Command::new(helper)
        .arg("--output")
        .arg(output)
        .arg(input)
        .status()
        .map_err(|error| {
            Error::BadInput(format!("could not run the text extraction helper: {error}"))
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(Error::BadInput(format!(
            "the text extraction helper exited with {status}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use super::*;

    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "listing-intel-ocr-test-{}-{test}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn stub(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("listing-intel-ocr");
        fs::write(&path, body).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&path, permissions).unwrap();
        path
    }

    #[test]
    fn extract_text_runs_the_helper_and_writes_its_output() {
        let dir = temp_dir("success");
        let helper = stub(&dir, "#!/bin/sh\nprintf 'OCR TEXT\\n' > \"$2\"\n");
        let input = dir.join("input.jpg");
        let output = dir.join("output.txt");
        fs::write(&input, b"image").unwrap();

        extract_text(&helper, &input, &output).expect("extract");

        assert_eq!(fs::read_to_string(&output).unwrap(), "OCR TEXT\n");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failing_helper_returns_an_error() {
        let dir = temp_dir("failure");
        let helper = stub(&dir, "#!/bin/sh\nexit 1\n");
        let input = dir.join("input.pdf");
        let output = dir.join("output.txt");
        fs::write(&input, b"pdf").unwrap();

        let error = extract_text(&helper, &input, &output).expect_err("helper fails");

        assert!(error.to_string().contains("exited with"));
        let _ = fs::remove_dir_all(dir);
    }
}
