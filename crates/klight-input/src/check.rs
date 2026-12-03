//! `klight-engine --check-profiles`: validates profile files and prints the
//! bytes they produce, so a profile written from a manufacturer document can
//! be compared with it without the controller.

use std::fmt::Write as _;
use std::path::Path;

use klight_model::input_map::InputMessage;
use klight_model::Rgb8;

use crate::feedback::{ControllerProfile, ProfileKind, WidgetState};
use crate::{load_profiles_checked, load_qxi_profiles_checked};

/// How the QLC+ profiles of a directory convert.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct QxiCoverage {
    /// With a color table.
    pub palette: usize,
    /// With only a feedback range.
    pub on_off: usize,
    /// Without feedback (not offered).
    pub no_feedback: usize,
    pub rejected: usize,
}

pub fn qxi_coverage(dir: &Path) -> QxiCoverage {
    let mut c = QxiCoverage::default();
    for (_, _, result) in load_qxi_profiles_checked(dir) {
        match result {
            Ok(Some(p)) => match p.kind {
                ProfileKind::Palette { .. } => c.palette += 1,
                _ => c.on_off += 1,
            },
            Ok(None) => c.no_feedback += 1,
            Err(_) => c.rejected += 1,
        }
    }
    c
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The bytes a profile sends for the pad `note 11`, per color and state.
pub fn byte_table(p: &ControllerProfile) -> String {
    let pad = InputMessage::MidiNote {
        channel: 0,
        note: 11,
    };
    let colors = [
        ("red", Rgb8::new(255, 0, 0)),
        ("green", Rgb8::new(0, 255, 0)),
        ("blue", Rgb8::new(0, 0, 255)),
        ("white", Rgb8::new(255, 255, 255)),
    ];
    let mut out = String::new();
    for (name, color) in colors {
        for (state, label) in [
            (WidgetState::Active, "active"),
            (WidgetState::Inactive, "inactive"),
        ] {
            let bytes = p.render(&pad, state, color, true).map(|b| hex(&b));
            let _ = writeln!(
                out,
                "  {name:<6} {label:<9} {}",
                bytes.unwrap_or_else(|| "-".into())
            );
        }
    }
    let dark = p.render_dark(&pad).map(|b| hex(&b));
    let _ = writeln!(
        out,
        "  dark             {}",
        dark.unwrap_or_else(|| "-".into())
    );
    out
}

/// The report for `path` (a profile file or a directory) and, when given, the
/// QLC+ directory. The flag is `false` when any file was rejected.
pub fn check_report(path: &Path, qlcplus: Option<&Path>) -> (String, bool) {
    let mut out = String::new();
    let mut ok = true;
    let files = load_profiles_checked(path);
    if files.is_empty() {
        let _ = writeln!(out, "ERROR {}: no .toml profiles found", path.display());
        ok = false;
    }
    for l in files {
        match l.result {
            Ok(p) => {
                let _ = writeln!(out, "OK {}", l.id);
                let _ = writeln!(out, "  name {}", p.name);
                let _ = writeln!(out, "  source {}", p.source.as_deref().unwrap_or("(none)"));
                let _ = writeln!(out, "  tested_on_hardware {}", p.tested_on_hardware);
                out.push_str(&byte_table(&p));
            }
            Err(e) => {
                ok = false;
                let _ = writeln!(out, "ERROR {}: {e}", l.path.display());
            }
        }
    }
    if let Some(dir) = qlcplus {
        let c = qxi_coverage(dir);
        let _ = writeln!(
            out,
            "QLC+ profiles in {}: {} with colors, {} on/off only, {} without feedback, {} rejected",
            dir.display(),
            c.palette,
            c.on_off,
            c.no_feedback,
            c.rejected
        );
    }
    (out, ok)
}
