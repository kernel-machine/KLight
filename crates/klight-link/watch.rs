// Paths of the Ableton Link build, shared by build.rs and its test.

pub const SOURCE: &str = "vendor/link/extensions/abl_link/src/abl_link.cpp";

/// Where Asio's headers may be: the current layout of the submodule, then the
/// old one, which had no second `asio` directory.
pub const ASIO_DIRS: [&str; 2] = [
    "vendor/link/modules/asio-standalone/asio/include",
    "vendor/link/modules/asio-standalone/include",
];

/// What a change to rebuilds the C++, with Asio's headers found in `asio`.
/// Cargo looks at every file of a watched directory. Only existing paths may
/// be listed: a missing one rebuilds every time.
pub fn watched(asio: &str) -> [&str; 5] {
    [
        "build.rs",
        "watch.rs",
        // abl_link: SOURCE and its header.
        "vendor/link/extensions/abl_link",
        "vendor/link/include",
        asio,
    ]
}
