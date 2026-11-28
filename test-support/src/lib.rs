//! Helpers for tests that use private reference files in `testdata/private/`.
//!
//! Those files are git-ignored, so public CI never has them. Tests must skip
//! cleanly when a file is absent; use [`private_file`] or [`require_private!`].

use std::path::PathBuf;

/// Directory holding private reference files (`<workspace>/testdata/private`).
pub fn private_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("testdata")
        .join("private")
}

/// Path to a private reference file, or `None` if it is not present.
pub fn private_file(name: &str) -> Option<PathBuf> {
    let path = private_dir().join(name);
    path.is_file().then_some(path)
}

/// Read a private reference file, or `None` if it is not present.
pub fn read_private(name: &str) -> Option<Vec<u8>> {
    private_file(name).and_then(|p| std::fs::read(p).ok())
}

/// Read a private file or return from the current test with a skip note.
///
/// ```ignore
/// let rom = test_support::require_private!("STAR.ROM");
/// ```
#[macro_export]
macro_rules! require_private {
    ($name:expr) => {
        match $crate::read_private($name) {
            Some(bytes) => bytes,
            None => {
                eprintln!("skipped: private test file {} not present", $name);
                return;
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_none() {
        assert!(private_file("definitely-not-here.bin").is_none());
    }

    #[test]
    fn require_private_skips_when_absent() {
        let mut reached = false;
        let mut run = || {
            let _bytes = require_private!("definitely-not-here.bin");
            reached = true;
        };
        run();
        assert!(!reached);
    }
}
