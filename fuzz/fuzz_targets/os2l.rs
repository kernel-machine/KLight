#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    // The stream arrives in pieces of any size: split it where the first
    // byte says.
    let mut decoder = klight_input::os2l::Decoder::default();
    let size = data.first().map_or(1, |b| usize::from(*b) + 1);
    for piece in data.chunks(size) {
        let _ = decoder.push(piece);
    }
    let _ = klight_input::os2l::parse(data);
});
