#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        if let Ok((def, _)) = klight_fixtures::definition_from_json(s) {
            let _ = klight_fixtures::check_definition(&def);
        }
    }
});
