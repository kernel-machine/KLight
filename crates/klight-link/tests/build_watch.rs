//! The C++ must be rebuilt when anything it includes changes: `ffi.rs` is
//! checked against the headers of the submodule, so the object must be too.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

#[path = "../watch.rs"]
mod watch;

use std::path::Path;

fn covered(watched: &[&str], file: &str) -> bool {
    watched.iter().any(|w| Path::new(file).starts_with(w))
}

#[test]
fn a_change_of_any_header_rebuilds() {
    for asio in watch::ASIO_DIRS {
        let watched = watch::watched(asio);
        for file in [
            watch::SOURCE,
            "vendor/link/extensions/abl_link/include/abl_link.h",
            "vendor/link/include/ableton/Link.hpp",
            &format!("{asio}/asio/version.hpp"),
            &format!("{asio}/asio/io_context.hpp"),
        ] {
            assert!(covered(&watched, file), "{file} is not watched");
        }
    }
}

/// Cargo reruns a build script every time when a path it watches is missing.
#[test]
fn only_the_asio_layout_found_is_watched() {
    let [new, old] = watch::ASIO_DIRS;
    assert!(!watch::watched(old).iter().any(|w| w.starts_with(new)));
}
