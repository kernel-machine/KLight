//! The engine tells the desktop app how far it has read the fixture library,
//! for the loading screen. The shell's reader (`src-tauri/src/progress.rs`,
//! not part of the workspace) is included here and checked against what the
//! real engine prints.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

#[path = "../../../src-tauri/src/progress.rs"]
mod progress;

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Duration;

use progress::{parse, script, Progress};

const QXF: &str = r##"<?xml version="1.0"?>
<FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition">
 <Manufacturer>Acme</Manufacturer><Model>MODEL</Model><Type>Dimmer</Type>
 <Channel Name="Dimmer" Preset="IntensityMasterDimmer"/>
 <Mode Name="1ch"><Channel Number="0">Dimmer</Channel></Mode>
</FixtureDefinition>"##;

#[test]
fn the_shell_reads_the_progress_lines_and_nothing_else() {
    assert_eq!(
        parse("PROGRESS fixtures 812 1789"),
        Some(Progress {
            done: 812,
            total: 1789
        })
    );
    for other in [
        "HEARTBEAT 12",
        "PROGRESS fixtures 1",
        "PROGRESS fixtures a b",
        "PROGRESS fixtures 1 2 3",
        "PROGRESS shows 1 2",
        "",
    ] {
        assert_eq!(parse(other), None, "{other:?}");
    }
    assert_eq!(
        Progress {
            done: 812,
            total: 1789
        }
        .percent(),
        45
    );
    assert_eq!(Progress { done: 0, total: 0 }.percent(), 100);
    assert_eq!(Progress { done: 9, total: 3 }.percent(), 100);
    assert_eq!(
        script(Progress { done: 1, total: 4 }),
        "window.__klightProgress && window.__klightProgress(1, 4, 25)"
    );
}

#[test]
fn the_engine_reports_the_fixtures_read_from_zero_to_all() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = dir.path().join("fixtures");
    std::fs::create_dir_all(&fixtures).unwrap();
    for i in 0..250 {
        std::fs::write(
            fixtures.join(format!("f{i}.qxf")),
            QXF.replace("MODEL", &format!("M{i}")),
        )
        .unwrap();
    }
    // The port is taken: the engine reads the library, then gives up.
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut engine = Command::new(env!("CARGO_BIN_EXE_klight-engine"))
        .arg("--show")
        .arg(dir.path().join("show.json"))
        .args(["--bind", &format!("127.0.0.1:{port}")])
        .arg("--fixtures")
        .arg(&fixtures)
        .arg("--profiles")
        .arg(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = String::new();
    let mut stdout = engine.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        stdout.read_to_string(&mut out).unwrap();
        out
    });
    let mut exited = false;
    for _ in 0..400 {
        if engine.try_wait().unwrap().is_some() {
            exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if !exited {
        let _ = engine.kill();
    }
    let out = reader.join().unwrap();
    let seen: Vec<Progress> = out.lines().filter_map(parse).collect();
    assert_eq!(
        seen.first(),
        Some(&Progress {
            done: 0,
            total: 250
        }),
        "{out}"
    );
    assert_eq!(
        seen.last(),
        Some(&Progress {
            done: 250,
            total: 250
        }),
        "{out}"
    );
    // One line per percent at most, not one per file.
    assert!(seen.len() <= 101, "{} lines", seen.len());
    assert!(seen.windows(2).all(|w| w[0].done < w[1].done), "{out}");
}
