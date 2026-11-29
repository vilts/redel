//! Build facts for the About box: build time, commit and library versions.

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    for path in [
        "build.rs",
        "src",
        "assets",
        "../Cargo.lock",
        "../.git/HEAD",
        "../.git/index",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let secs = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        });
    println!("cargo:rustc-env=REDEL_BUILD_TIME={}", utc(secs));
    println!("cargo:rustc-env=REDEL_COMMIT={}", commit());
    println!("cargo:rustc-env=REDEL_RUSTC={}", rustc());

    let lock = std::fs::read_to_string("../Cargo.lock").unwrap_or_default();
    for (name, var) in [
        ("eframe", "REDEL_EFRAME"),
        ("egui", "REDEL_EGUI"),
        ("egui_extras", "REDEL_EGUI_EXTRAS"),
        ("rfd", "REDEL_RFD"),
    ] {
        println!("cargo:rustc-env={var}={}", locked_version(&lock, name));
    }
}

/// `secs` since 1970 as "YYYY-MM-DD HH:MM UTC".
fn utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    // Days to civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60
    )
}

/// Short commit hash, "-dirty" with uncommitted changes to tracked files.
fn commit() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    match git(&["rev-parse", "--short", "HEAD"]) {
        Some(hash) => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
                .is_some_and(|s| !s.is_empty());
            if dirty { format!("{hash}-dirty") } else { hash }
        }
        None => std::env::var("GITHUB_SHA")
            .map(|s| s.chars().take(7).collect())
            .unwrap_or_else(|_| "unknown".to_owned()),
    }
}

fn rustc() -> String {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
    Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Version of package `name` in Cargo.lock.
fn locked_version(lock: &str, name: &str) -> String {
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line == format!("name = \"{name}\"") {
            if let Some(v) = lines
                .next()
                .and_then(|l| l.strip_prefix("version = \""))
                .and_then(|l| l.strip_suffix('"'))
            {
                return v.to_owned();
            }
        }
    }
    "unknown".to_owned()
}
