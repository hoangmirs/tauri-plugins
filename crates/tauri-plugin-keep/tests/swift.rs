//! The Swift cloud code's own decisions, run on the Mac that builds the crate.
#![cfg(target_os = "macos")]

use std::path::Path;
use std::process::Command;

/// Compiles `tests/swift/<name>.swift` with the cloud code, runs it and
/// returns what it printed. A program that exits non-zero fails the test.
fn run(name: &str) -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("swift-{name}"));
    let built = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-parse-as-library",
            "-swift-version",
            "5",
            "-o",
        ])
        .arg(&out)
        .arg(dir.join("ios/Sources/Cloud.swift"))
        .arg(dir.join(format!("tests/swift/{name}.swift")))
        .status()
        .expect("swiftc runs. Install Xcode or its command line tools");
    assert!(built.success(), "swiftc failed on tests/swift/{name}.swift");
    let ran = Command::new(&out).output().expect("the test program runs");
    let printed = String::from_utf8_lossy(&ran.stdout).into_owned();
    assert!(ran.status.success(), "{printed}");
    printed
}

#[test]
fn a_record_cloudkit_cannot_find_counts_as_no_record_even_inside_a_partial_failure() {
    run("missing");
}

#[test]
fn every_cloud_answer_swift_sends_passes_the_rust_checks() {
    let lines: Vec<serde_json::Value> = run("read")
        .lines()
        .map(|l| serde_json::from_str(l).expect("a line of JSON"))
        .collect();
    let [none, empty, full, saved] = lines.as_slice() else {
        panic!("four answers, got {lines:?}");
    };
    for read in [none, empty, full] {
        assert!(
            tauri_plugin_keep::check_cloud_read(read).is_ok(),
            "refused {read}"
        );
    }
    assert_eq!(saved.get("tag"), Some(&serde_json::Value::Null));
}
