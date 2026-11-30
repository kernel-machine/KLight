//! Compiles abl_link, the C interface of Ableton Link, from the submodule in
//! `vendor/link`. The settings mirror Link's own `cmake_include`.

use std::path::Path;
use std::process::ExitCode;

const SOURCE: &str = "vendor/link/extensions/abl_link/src/abl_link.cpp";
const ASIO: &str = "vendor/link/modules/asio-standalone/asio/include";

fn main() -> ExitCode {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-changed={ASIO}/asio/version.hpp");
    // The old layout of the asio submodule had no second `asio` directory.
    let asio = [ASIO, "vendor/link/modules/asio-standalone/include"]
        .into_iter()
        .find(|dir| Path::new(dir).join("asio/version.hpp").is_file());
    let (true, Some(asio)) = (Path::new(SOURCE).is_file(), asio) else {
        println!(
            "cargo:warning=Ableton Link sources are missing. Fetch them with \
             `git submodule update --init --recursive`, or build without Link: \
             `cargo build -p klight-engine --no-default-features`."
        );
        eprintln!("error: submodule crates/klight-link/vendor/link is not checked out");
        return ExitCode::FAILURE;
    };

    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .file(SOURCE)
        .include("vendor/link/extensions/abl_link/include")
        .include("vendor/link/include")
        .include(asio)
        .define("ASIO_STANDALONE", "1")
        .define("ASIO_NO_TYPEID", "1")
        // Warnings of third-party code are not ours to fix.
        .warnings(false);
    match os.as_str() {
        "linux" => {
            build.define("LINK_PLATFORM_UNIX", "1");
            build.define("LINK_PLATFORM_LINUX", "1");
        }
        "macos" => {
            build.define("LINK_PLATFORM_UNIX", "1");
            build.define("LINK_PLATFORM_MACOSX", "1");
        }
        "windows" => {
            build.define("LINK_PLATFORM_WINDOWS", "1");
            build.define("INCL_EXTRA_HTON_FUNCTIONS", "1");
            build.define("_WIN32_WINNT", "0x0601");
            build.define("_SCL_SECURE_NO_WARNINGS", None);
        }
        other => {
            eprintln!("error: Ableton Link does not support {other}");
            return ExitCode::FAILURE;
        }
    }
    if let Err(e) = build.try_compile("abl_link") {
        eprintln!("error: cannot compile Ableton Link: {e}");
        return ExitCode::FAILURE;
    }
    let libraries: &[&str] = match os.as_str() {
        "linux" => &["atomic", "pthread"],
        "windows" => &["iphlpapi", "ws2_32", "winmm"],
        _ => &[],
    };
    for library in libraries {
        println!("cargo:rustc-link-lib={library}");
    }
    ExitCode::SUCCESS
}
