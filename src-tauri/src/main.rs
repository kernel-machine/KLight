// KLight desktop shell.
//
// Starts `klight-supervisor`, which starts and watches `klight-engine`; the
// window then loads the UI served by the local engine, exactly like a
// remote client. Closing the window stops the supervisor; the engine sees
// its stdin close, saves and exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use tauri::Manager;

mod show_dialog;

/// The window of the monitor (the main one is "main").
const MONITOR: &str = "monitor";
/// The same address as `loader/index.html` and the `--bind` below.
const MONITOR_URL: &str = "http://127.0.0.1:9400/monitor";

struct Supervisor(Mutex<Option<Child>>);

fn sidecar(name: &str) -> PathBuf {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(&exe)))
        .unwrap_or_else(|| PathBuf::from(exe))
}

fn start_supervisor(app: &tauri::AppHandle) -> std::io::Result<Child> {
    let data = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    let resources = app
        .path()
        .resource_dir()
        .unwrap_or_else(|_| PathBuf::from("."));
    std::fs::create_dir_all(&data)?;
    let logs = data.join("logs");
    std::fs::create_dir_all(&logs)?;
    let show = data.join("show.klight.json");
    Command::new(sidecar("klight-supervisor"))
        .arg("--engine")
        .arg(sidecar("klight-engine"))
        .arg("--")
        .arg("--show")
        .arg(&show)
        .arg("--restore")
        .args(["--bind", "0.0.0.0:9400"])
        .arg("--ui")
        .arg(resources.join("ui"))
        .arg("--fixtures")
        .arg(resources.join("fixtures"))
        .arg("--profiles")
        .arg(resources.join("profiles"))
        .arg("--log-dir")
        .arg(&logs)
        .stdin(Stdio::null())
        .spawn()
}

/// Opens the monitor in a window of its own, or brings the open one forward.
/// `async` because creating a window from a synchronous command can deadlock on Windows.
#[tauri::command]
async fn open_monitor_window(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(MONITOR) {
        w.unminimize().map_err(|e| e.to_string())?;
        w.show().map_err(|e| e.to_string())?;
        return w.set_focus().map_err(|e| e.to_string());
    }
    let url = MONITOR_URL
        .parse::<tauri::Url>()
        .map_err(|e| e.to_string())?;
    tauri::WebviewWindowBuilder::new(&app, MONITOR, tauri::WebviewUrl::External(url))
        .title("KLight Monitor")
        .inner_size(900.0, 600.0)
        .min_inner_size(400.0, 240.0)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Keeps the monitor window above the others, or stops doing so.
#[tauri::command]
fn set_monitor_always_on_top(app: tauri::AppHandle, on: bool) -> Result<(), String> {
    let w = app
        .get_webview_window(MONITOR)
        .ok_or("the monitor window is not open")?;
    w.set_always_on_top(on).map_err(|e| e.to_string())
}

/// Asks, with the system's file dialog, which show file to open.
/// `directory` is where the dialog starts (the current show's folder).
#[tauri::command]
async fn pick_show_to_open(
    window: tauri::WebviewWindow,
    directory: Option<String>,
) -> Result<Option<String>, String> {
    show_dialog::pick_to_open(window, directory).await
}

/// Asks, with the system's file dialog, where to save a show file.
#[tauri::command]
async fn pick_show_to_save(
    window: tauri::WebviewWindow,
    title: String,
    directory: Option<String>,
    file_name: Option<String>,
) -> Result<Option<show_dialog::SaveTarget>, String> {
    show_dialog::pick_to_save(window, title, directory, file_name).await
}

fn main() {
    let app = tauri::Builder::default()
        // Only its Rust side is used, by the two commands above; none of the
        // plugin's own commands is granted to the page (`capabilities/`).
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            open_monitor_window,
            set_monitor_always_on_top,
            pick_show_to_open,
            pick_show_to_save
        ])
        .on_window_event(|window, event| {
            // The monitor window must not keep the app (and the engine) alive.
            if window.label() == "main" {
                if let tauri::WindowEvent::Destroyed = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .setup(|app| {
            let child = start_supervisor(app.handle())?;
            app.manage(Supervisor(Mutex::new(Some(child))));
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(a) => a,
        Err(e) => {
            eprintln!("KLight failed to start: {e}");
            std::process::exit(1);
        }
    };
    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<Supervisor>() {
                if let Ok(mut guard) = state.0.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            }
        }
    });
}
