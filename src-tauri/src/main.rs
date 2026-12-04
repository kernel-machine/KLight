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

mod engine_args;
use engine_args::engine_args;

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
    let mut command = Command::new(sidecar("klight-supervisor"));
    command
        .arg("--engine")
        .arg(sidecar("klight-engine"))
        .args(engine_args(&resources, &data, &show, &logs))
        .stdin(Stdio::null());
    // The sidecars are console programs; started from this windowless app they
    // would each open a console window. Hidden, and the engine inherits it.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.spawn()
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
        .disable_drag_drop_handler()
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

/// Shows the operating system's "save as" dialog and returns the chosen path,
/// or `None` if the user cancelled. The dialog itself asks before replacing
/// an existing file. `default_path` (a file path) pre-selects folder and name.
#[tauri::command]
async fn pick_save_path(
    app: tauri::AppHandle,
    default_path: Option<String>,
    title: Option<String>,
) -> Result<Option<String>, String> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title.as_deref().unwrap_or("Save show as"))
        .add_filter("KLight show", &["json"]);
    if let Some(main) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&main);
    }
    if let Some(default) = default_path.filter(|p| !p.trim().is_empty()) {
        let default = PathBuf::from(default);
        if let Some(dir) = default.parent().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        if let Some(name) = default.file_name().and_then(|n| n.to_str()) {
            dialog = dialog.set_file_name(name);
        }
    }
    Ok(dialog
        .save_file()
        .await
        .map(|f| f.path().to_string_lossy().into_owned()))
}

fn main() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            open_monitor_window,
            set_monitor_always_on_top,
            pick_save_path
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
