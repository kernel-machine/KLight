//! Every QLC+ definition shipped in `fixtures/qlcplus` must load.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::{Path, PathBuf};

fn qxf_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            qxf_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "qxf") {
            out.push(p);
        }
    }
}

#[test]
fn all_qlcplus_definitions_parse() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/qlcplus");
    // The library is downloaded, not versioned: scripts/update-qlcplus-fixtures.sh
    if !dir.join("LICENSE").exists() {
        eprintln!(
            "SKIPPED: fixtures/qlcplus not downloaded (run scripts/update-qlcplus-fixtures.sh)"
        );
        return;
    }
    let mut files = Vec::new();
    qxf_files(&dir, &mut files);
    assert!(files.len() > 1000, "library missing: {} files", files.len());
    let mut failures = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        if let Err(e) = klight_fixtures::parse_qxf(&text) {
            failures.push(format!("{}: {e}", f.display()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n{}",
        failures.len(),
        files.len(),
        failures.join("\n")
    );
}

/// Round trip over the whole library: parse → write → parse gives the same
/// definition. The few that do not are listed here with the reason.
#[test]
fn all_qlcplus_definitions_round_trip_through_the_writer() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/qlcplus");
    if !dir.join("LICENSE").exists() {
        eprintln!("SKIPPED: fixtures/qlcplus not downloaded");
        return;
    }
    let mut files = Vec::new();
    qxf_files(&dir, &mut files);
    let mut differing = Vec::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let Ok(first) = klight_fixtures::parse_qxf(&text) else {
            continue;
        };
        let written = klight_fixtures::write_qxf(&first);
        match klight_fixtures::parse_qxf(&written) {
            Ok(second) if second == first => {}
            Ok(second) => differing.push(format!("{}: {}", f.display(), diff(&first, &second))),
            Err(e) => differing.push(format!("{}: written file does not parse: {e}", f.display())),
        }
    }
    assert!(
        differing.is_empty(),
        "{} of {} do not round-trip:\n{}",
        differing.len(),
        files.len(),
        differing.join("\n")
    );
}

fn diff(a: &klight_model::FixtureDefinition, b: &klight_model::FixtureDefinition) -> String {
    if a.channels != b.channels {
        for (i, (x, y)) in a.channels.iter().zip(&b.channels).enumerate() {
            if x != y {
                return format!("channel {i}: {x:?} became {y:?}");
            }
        }
        return "channel count".into();
    }
    if a.modes != b.modes {
        return "modes".into();
    }
    if a.physical != b.physical {
        return "physical".into();
    }
    "header".into()
}
