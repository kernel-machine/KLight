use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]
    #[test]
    fn midi_and_osc_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = klight_input::midi::parse(&bytes);
        let _ = klight_input::osc::decode(&bytes);
    }

    /// Braces, quotes and escapes at random, in pieces of any size.
    #[test]
    fn os2l_never_panics(
        stream in prop::collection::vec(
            prop_oneof![
                prop::sample::select(vec![&b"{"[..], b"}", b"\"", b"\\", b"\"evt\":\"btn\",", b"\"name\":", b":", b","]).prop_map(<[u8]>::to_vec),
                prop::collection::vec(any::<u8>(), 0..8),
            ],
            0..200,
        ),
        size in 1usize..64,
    ) {
        let bytes = stream.concat();
        let mut decoder = klight_input::os2l::Decoder::default();
        for piece in bytes.chunks(size) {
            let _ = decoder.push(piece);
        }
        let _ = klight_input::os2l::parse(&bytes);
    }
}
