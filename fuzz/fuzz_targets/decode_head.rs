#![no_main]
// Arbitrary DMX bytes against every fixture mode of the test library: a frame
// of any length, for any head (also one that does not exist), never panics.
use std::sync::OnceLock;

use klight_fixtures::{decode_head, Converter, FixtureProfile};
use klight_model::{FixtureDefinition, Orientation};

fn library() -> &'static Vec<FixtureDefinition> {
    static LIB: OnceLock<Vec<FixtureDefinition>> = OnceLock::new();
    LIB.get_or_init(|| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
        let mut out = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "qxf") {
                    if let Ok(s) = std::fs::read_to_string(&p) {
                        if let Ok(d) = klight_fixtures::parse_qxf(&s) {
                            out.push(d);
                        }
                    }
                }
            }
        }
        out
    })
}

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let (flags, frame) = match data.split_first() {
        Some(x) => x,
        None => return,
    };
    let o = Orientation {
        invert_pan: flags & 1 != 0,
        invert_tilt: flags & 2 != 0,
        swap_pan_tilt: flags & 4 != 0,
        upside_down: flags & 8 != 0,
    };
    for def in library() {
        for mode in &def.modes {
            let profile = FixtureProfile::build(def, mode);
            let conv = Converter {
                def,
                profile: &profile,
                orientation: o,
                calibration: None,
            };
            for head in 0..=profile.head_count() {
                let _ = decode_head(&conv, head, frame);
            }
        }
    }
});
