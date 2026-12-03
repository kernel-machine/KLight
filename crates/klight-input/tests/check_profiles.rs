#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `load_profiles_checked` and the `--check-profiles` report.

use std::path::{Path, PathBuf};

use klight_input::check::{check_report, qxi_coverage};
use klight_input::{load_profiles, load_profiles_checked};

/// A fresh directory per test (tests run in parallel).
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("klight-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shipped() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/controllers")
}

#[test]
fn checked_loader_reports_the_bad_file_and_keeps_the_good_one() {
    let dir = temp_dir("loader");
    std::fs::write(
        dir.join("good.toml"),
        "name = \"Good\"\nkind = \"on_off\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("bad.toml"),
        "name = \"Bad\"\nkind = \"palette\"\ncolors = []\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes.txt"), "ignored").unwrap();
    let files = load_profiles_checked(&dir);
    assert_eq!(files.len(), 2);
    let bad = files.iter().find(|f| f.id == "bad").unwrap();
    assert!(bad
        .result
        .as_ref()
        .unwrap_err()
        .contains("palette needs colors"));
    assert!(files
        .iter()
        .find(|f| f.id == "good")
        .unwrap()
        .result
        .is_ok());
    // The plain loader behaves as before: it only keeps the good one.
    let loaded = load_profiles(&dir);
    assert_eq!(loaded.keys().collect::<Vec<_>>(), ["good"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn report_prints_bytes_and_fails_on_a_bad_file() {
    let (text, ok) = check_report(&shipped(), None);
    assert!(ok, "{text}");
    assert!(text.contains("OK novation-launchpad-x"), "{text}");
    // green, active, on pad 11, from the Launchpad X manual.
    assert!(
        text.contains("green  active    F0 00 20 29 02 0C 03 03 0B 00 7F 00 F7"),
        "{text}"
    );

    let dir = temp_dir("report");
    std::fs::write(
        dir.join("bad.toml"),
        "name = \"Bad\"\nkind = \"none\"\ninactive_brightness = 2.0\n",
    )
    .unwrap();
    let (text, ok) = check_report(&dir, None);
    assert!(!ok);
    assert!(
        text.contains("ERROR") && text.contains("bad.toml") && text.contains("between 0 and 1"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn report_on_an_empty_directory_is_an_error() {
    let dir = temp_dir("empty");
    assert!(!check_report(&dir, None).1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn coverage_counts_each_kind() {
    let dir = temp_dir("coverage");
    let qxi = |name: &str, body: &str| {
        let text = format!(
            "<?xml version=\"1.0\"?><InputProfile xmlns=\"http://www.qlcplus.org/InputProfile\">\
             <Manufacturer>M</Manufacturer><Model>{name}</Model><Type>MIDI</Type>{body}</InputProfile>"
        );
        std::fs::write(dir.join(format!("{name}.qxi")), text).unwrap();
    };
    qxi(
        "nofeedback",
        "<Channel Number=\"1\"><Name>a</Name><Type>Button</Type></Channel>",
    );
    qxi(
        "onoff",
        "<Channel Number=\"1\"><Name>a</Name><Type>Button</Type><Feedback LowerValue=\"0\" UpperValue=\"127\"/></Channel>",
    );
    std::fs::write(dir.join("broken.qxi"), "not xml").unwrap();
    let c = qxi_coverage(&dir);
    assert_eq!((c.on_off, c.no_feedback, c.rejected), (1, 1, 1), "{c:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
