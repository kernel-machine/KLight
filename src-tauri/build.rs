fn main() {
    // The UI is a web page served by the local engine. Naming the commands
    // here makes them reachable only from the origins a capability lists
    // (`capabilities/default.json`); everything else stays closed to it.
    let app = tauri_build::AppManifest::new().commands(&[
        "open_monitor_window",
        "set_monitor_always_on_top",
        "pick_save_path",
        "pick_open_path",
        "pick_folder_path",
        "take_pending_show",
        "startup_mark",
        "open_issue_url",
    ]);
    if let Err(e) = tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app)) {
        eprintln!("tauri build failed: {e:#}");
        std::process::exit(1);
    }
}
