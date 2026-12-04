#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Golden tables: the bytes each shipped profile sends per color and state, in
//! `tests/golden/profiles/<id>.txt`. A change of a profile (or of the rendering)
//! shows as a diff there. Regenerate with `KLIGHT_UPDATE_GOLDEN=1` and review it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use klight_input::{load_profiles, ControllerProfile, WidgetState};
use klight_model::input_map::InputMessage;
use klight_model::Rgb8;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn hex(bytes: Option<Vec<u8>>) -> String {
    match bytes {
        Some(b) => b
            .iter()
            .map(|x| format!("{x:02X}"))
            .collect::<Vec<_>>()
            .join(" "),
        None => "-".into(),
    }
}

/// One line per case, for a pad and for the first plain-LED control.
fn table(p: &ControllerProfile) -> String {
    let colors = [
        ("red", Rgb8::new(255, 0, 0)),
        ("green", Rgb8::new(0, 255, 0)),
        ("blue", Rgb8::new(0, 0, 255)),
        ("white", Rgb8::new(255, 255, 255)),
        ("orange", Rgb8::new(255, 128, 0)),
        ("purple", Rgb8::new(128, 0, 255)),
    ];
    let states = [
        ("active", WidgetState::Active, true),
        ("inactive", WidgetState::Inactive, true),
        ("armed-on", WidgetState::Armed, true),
        ("armed-off", WidgetState::Armed, false),
    ];
    let mut controls = vec![(
        "pad",
        InputMessage::MidiNote {
            channel: 0,
            note: 11,
        },
    )];
    if let Some(s) = p.simple_leds.first() {
        let message = if s.note {
            InputMessage::MidiNote {
                channel: 0,
                note: s.index,
            }
        } else {
            InputMessage::MidiCc {
                channel: 0,
                controller: s.index,
            }
        };
        controls.push(("simple", message));
    }
    let mut out = String::new();
    for (control, message) in &controls {
        for (color_name, color) in colors {
            for (state_name, state, blink) in states {
                let bytes = p.render(message, state, color, blink);
                let _ = writeln!(out, "{control} {color_name} {state_name}: {}", hex(bytes));
            }
        }
        let _ = writeln!(out, "{control} dark: {}", hex(p.render_dark(message)));
    }
    out
}

#[test]
fn shipped_profiles_send_the_bytes_of_their_golden_table() {
    let dir = root().join("profiles/controllers");
    let golden = root().join("tests/golden/profiles");
    let update = std::env::var_os("KLIGHT_UPDATE_GOLDEN").is_some();
    std::fs::create_dir_all(&golden).unwrap();
    let mut failures = Vec::new();
    let profiles = load_profiles(&dir);
    assert!(!profiles.is_empty());
    for (id, p) in &profiles {
        let path = golden.join(format!("{id}.txt"));
        let actual = table(p);
        if update || !path.exists() {
            std::fs::write(&path, &actual).unwrap();
            if !update {
                failures.push(format!(
                    "{} was missing and has been created; review and commit it",
                    path.display()
                ));
            }
            continue;
        }
        let expected = std::fs::read_to_string(&path).unwrap();
        // Compared by lines: a Windows checkout may have turned `\n` into `\r\n`.
        if !expected.lines().eq(actual.lines()) {
            let diff = expected
                .lines()
                .zip(actual.lines())
                .find(|(e, a)| e != a)
                .map(|(e, a)| format!("expected {e:?}, got {a:?}"))
                .unwrap_or_else(|| "different number of lines".into());
            failures.push(format!("{id}: {diff}"));
        }
    }
    // A golden table of a profile that is gone is stale.
    for entry in std::fs::read_dir(&golden).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".txt") {
            if !profiles.contains_key(id) && !update {
                failures.push(format!("{name} has no profile"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
