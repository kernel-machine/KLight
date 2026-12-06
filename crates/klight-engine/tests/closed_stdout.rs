//! The engine must run when nobody reads its stdout any more (the supervisor's
//! reader stopped). Before the fix the `PROGRESS` lines panicked the main
//! thread at every start, and the `HEARTBEAT` lines the housekeeping thread.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const QXF: &str = r##"<?xml version="1.0"?>
<FixtureDefinition xmlns="http://www.qlcplus.org/FixtureDefinition">
 <Manufacturer>Acme</Manufacturer><Model>MODEL</Model><Type>Dimmer</Type>
 <Channel Name="Dimmer" Preset="IntensityMasterDimmer"/>
 <Mode Name="1ch"><Channel Number="0">Dimmer</Channel></Mode>
</FixtureDefinition>"##;

#[test]
fn the_engine_runs_with_a_closed_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = dir.path().join("fixtures");
    std::fs::create_dir_all(&fixtures).unwrap();
    for i in 0..20 {
        std::fs::write(
            fixtures.join(format!("f{i}.qxf")),
            QXF.replace("MODEL", &format!("M{i}")),
        )
        .unwrap();
    }
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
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
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Nobody reads the output.
    drop(engine.stdout.take());
    let mut stderr = engine.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut err = String::new();
        let _ = stderr.read_to_string(&mut err);
        err
    });

    let start = Instant::now();
    let mut listening = false;
    while start.elapsed() < Duration::from_secs(20) && engine.try_wait().unwrap().is_none() {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            listening = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // A few heartbeats go out meanwhile.
    std::thread::sleep(Duration::from_secs(1));
    let running = engine.try_wait().unwrap().is_none();
    let _ = engine.kill();
    let _ = engine.wait();
    let err = reader.join().unwrap();
    assert!(listening && running, "the engine stopped: {err}");
    assert!(!err.contains("panicked"), "{err}");
}
