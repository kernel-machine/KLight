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
mod issue_url;
mod progress;
mod show_file;
mod startup_log;
mod web_process;
mod webkit_env;
use engine_args::{engine_args, supervisor_args};
use startup_log::StartupLog;

/// The window of the monitor (the main one is "main").
const MONITOR: &str = "monitor";
/// The same address as `loader/index.html` and the `--bind` below.
const MONITOR_URL: &str = "http://127.0.0.1:9400/monitor";

struct Supervisor(Mutex<Option<Child>>);

/// The show a launch asked for (a `.klight` file opened with the app) that the
/// page has not taken yet.
#[derive(Default)]
struct PendingShow(Mutex<Option<String>>);

impl PendingShow {
    fn set(&self, path: &std::path::Path) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(path.to_string_lossy().into_owned());
        }
    }
}

/// The page takes the show it was asked to open (once).
#[tauri::command]
fn take_pending_show(pending: tauri::State<PendingShow>) -> Option<String> {
    pending.0.lock().ok().and_then(|mut slot| slot.take())
}

/// A show file was opened while the app runs: remembers it, brings the window
/// forward and tells the page, which asks for it with `take_pending_show`
/// (the page may not be loaded yet, then it asks when it is).
fn show_requested(app: &tauri::AppHandle, path: &std::path::Path) {
    if let Some(pending) = app.try_state::<PendingShow>() {
        pending.set(path);
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = w.eval("window.__klightShowRequested && window.__klightShowRequested()");
    }
}

/// The page says how far its start has got (`logs/klight-desktop.log`): a
/// slow start then shows which step took the time.
#[tauri::command]
fn startup_mark(window: tauri::WebviewWindow, log: tauri::State<StartupLog>, stage: String) {
    log.line(&format!(
        "{}: {}",
        window.label(),
        startup_log::clean_stage(&stage)
    ));
}

/// The lines of a child's output until it closes. A line that is not UTF-8
/// (a message from a C library in the system's code page) is read with
/// replacement characters instead of ending the reading: a reader that stops
/// closes the pipe, and the supervisor and the engine then cannot write.
fn lines_lossy(from: impl std::io::Read) -> impl Iterator<Item = String> {
    use std::io::BufRead;
    std::io::BufReader::new(from)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|l| {
            String::from_utf8_lossy(&l)
                .trim_end_matches('\r')
                .to_owned()
        })
}

/// Copies the supervisor's messages (an engine killed, restarted) and any
/// panic into the startup log, for as long as it runs. Reads everything, so
/// the pipe never fills up and blocks the supervisor or the engine.
fn supervisor_messages(app: tauri::AppHandle, child: &mut Child) {
    let Some(stderr) = child.stderr.take() else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("klight-supervisor-log".into())
        .spawn(move || {
            for line in lines_lossy(stderr) {
                if startup_log::keep_supervisor_line(&line) {
                    if let Some(log) = app.try_state::<StartupLog>() {
                        log.line(&line);
                    }
                }
            }
        });
    if let Err(e) = spawned {
        eprintln!("cannot read the supervisor's messages: {e}");
    }
}

/// Shows the engine's startup progress (the fixture library being read) on
/// the loading screen. Reads everything the supervisor prints, so the pipe
/// never fills up and blocks it.
fn engine_progress(app: tauri::AppHandle, child: &mut Child) {
    let Some(stdout) = child.stdout.take() else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("klight-engine-progress".into())
        .spawn(move || {
            let mut logged_start = false;
            for line in lines_lossy(stdout) {
                let Some(p) = progress::parse(&line) else {
                    continue;
                };
                if let Some(log) = app.try_state::<StartupLog>() {
                    if !logged_start {
                        logged_start = true;
                        log.line(&format!("engine: reading {} fixture files", p.total));
                    }
                    if p.done == p.total {
                        log.line("engine: fixture library read");
                    }
                }
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.eval(progress::script(p));
                }
            }
        });
    if let Err(e) = spawned {
        eprintln!("cannot read the engine's progress: {e}");
    }
}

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
    let show = show_file::default_show(&data);
    let mut command = Command::new(sidecar("klight-supervisor"));
    command
        .arg("--engine")
        .arg(sidecar("klight-engine"))
        .args(supervisor_args(&data))
        .args(engine_args(&resources, &data, &show, &logs))
        .stdin(Stdio::null())
        // The engine's startup progress, for the loading screen (`engine_progress`).
        .stdout(Stdio::piped())
        // Read into the startup log (`supervisor_messages`): the app has no
        // console where they would show.
        .stderr(Stdio::piped());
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

/// Opens the pre-filled GitHub issue of a crash report in the system browser.
/// Refuses any address but the project's new-issue page, so the page cannot use
/// this to open anything else.
#[tauri::command]
fn open_issue_url(url: String) -> Result<(), String> {
    if !issue_url::allowed(&url) {
        return Err("only the KLight issue page can be opened".into());
    }
    tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| e.to_string())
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
        // Small enough for a preview corner: a small window shows the view alone.
        .min_inner_size(200.0, 120.0)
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
        .add_filter("KLight show", &[show_file::SHOW_EXTENSION, "json"]);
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

/// Shows the operating system's "open" dialog for a show file and returns the
/// chosen path, or `None` if the user cancelled. `default_path` (a file path)
/// pre-selects the folder it is in.
#[tauri::command]
async fn pick_open_path(
    app: tauri::AppHandle,
    default_path: Option<String>,
    title: Option<String>,
) -> Result<Option<String>, String> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title(title.as_deref().unwrap_or("Open show"))
        .add_filter("KLight show", &[show_file::SHOW_EXTENSION, "json"]);
    if let Some(main) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&main);
    }
    if let Some(default) = default_path.filter(|p| !p.trim().is_empty()) {
        if let Some(dir) = PathBuf::from(default).parent().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
    }
    Ok(dialog
        .pick_file()
        .await
        .map(|f| f.path().to_string_lossy().into_owned()))
}

/// Shows the operating system's "choose a folder" dialog and returns the
/// chosen folder, or `None` if the user cancelled. `default_path` (a folder)
/// is where the dialog starts.
#[tauri::command]
async fn pick_folder_path(
    app: tauri::AppHandle,
    default_path: Option<String>,
    title: Option<String>,
) -> Result<Option<String>, String> {
    let mut dialog =
        rfd::AsyncFileDialog::new().set_title(title.as_deref().unwrap_or("Choose a folder"));
    if let Some(main) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&main);
    }
    if let Some(dir) = default_path.map(PathBuf::from).filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    Ok(dialog
        .pick_folder()
        .await
        .map(|f| f.path().to_string_lossy().into_owned()))
}

fn main() {
    // Before anything else, while the process has one thread: without it the
    // window aborts on Linux with the NVIDIA driver.
    webkit_env::apply();
    // Created first: every line of the startup log counts from here.
    let startup = StartupLog::new();
    let app = tauri::Builder::default()
        // Opening a second `.klight` file must not start a second app (they
        // would fight over the engine's port): the running one gets the file.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let asked = show_file::show_in_args(args.into_iter().skip(1).map(Into::into));
            // A relative path is relative to the second launch's directory,
            // not to the running app's.
            if let Some(path) = asked.map(|p| show_file::absolute(p, std::path::Path::new(&cwd))) {
                show_requested(app, &path);
            } else if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .invoke_handler(tauri::generate_handler![
            open_monitor_window,
            set_monitor_always_on_top,
            pick_save_path,
            pick_open_path,
            pick_folder_path,
            take_pending_show,
            startup_mark,
            open_issue_url
        ])
        // Managed before anything can ask for a show (macOS may deliver
        // `RunEvent::Opened` early): a request is never lost for lack of a slot.
        .manage(PendingShow::default())
        .manage(startup)
        .on_page_load(|webview, payload| {
            if let Some(log) = webview.try_state::<StartupLog>() {
                let what = match payload.event() {
                    tauri::webview::PageLoadEvent::Started => "page load started",
                    tauri::webview::PageLoadEvent::Finished => "page load finished",
                };
                log.line(&format!("{}: {what} {}", webview.label(), payload.url()));
            }
        })
        .on_window_event(|window, event| {
            // Each closing window's web process is killed first (see
            // `web_process`); closing the main window ends the app, so every
            // window's is. The close then goes on as a destroy.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let app = window.app_handle();
                let closing: Vec<_> = if window.label() == "main" {
                    app.webview_windows().into_values().collect()
                } else {
                    app.get_webview_window(window.label()).into_iter().collect()
                };
                for w in &closing {
                    web_process::terminate(w);
                }
                if let Err(e) = window.destroy() {
                    eprintln!("cannot close {}: {e}", window.label());
                }
            }
            // The monitor window must not keep the app (and the engine) alive.
            if window.label() == "main" {
                if let tauri::WindowEvent::Destroyed = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .setup(|app| {
            if let Some(log) = app.try_state::<StartupLog>() {
                let logs = app
                    .path()
                    .app_data_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join("logs");
                if let Err(e) = std::fs::create_dir_all(&logs) {
                    eprintln!("cannot create {}: {e}", logs.display());
                }
                log.open(&logs.join("klight-desktop.log"));
                log.line(&format!(
                    "--- KLight desktop {} starting (pid {})",
                    app.package_info().version,
                    std::process::id()
                ));
            }
            let mut child = start_supervisor(app.handle())?;
            supervisor_messages(app.handle().clone(), &mut child);
            engine_progress(app.handle().clone(), &mut child);
            if let Some(log) = app.try_state::<StartupLog>() {
                log.line(&format!("supervisor started (pid {})", child.id()));
            }
            app.manage(Supervisor(Mutex::new(Some(child))));
            if let Some(path) = show_file::show_in_args(std::env::args_os().skip(1)) {
                let path = match std::env::current_dir() {
                    Ok(cwd) => show_file::absolute(path, &cwd),
                    Err(_) => path,
                };
                if let Some(pending) = app.try_state::<PendingShow>() {
                    pending.set(&path);
                }
            }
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
        // macOS hands a file opened with the app over as an event, not an argument.
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = &event {
            let shows = urls.iter().filter_map(|u| u.to_file_path().ok());
            if let Some(path) = show_file::show_in_args(shows.map(Into::into)) {
                show_requested(handle, &path);
            }
        }
        if let tauri::RunEvent::Ready = event {
            if let Some(log) = handle.try_state::<StartupLog>() {
                log.line("event loop ready");
            }
        }
        if let tauri::RunEvent::Exit = event {
            if let Some(log) = handle.try_state::<StartupLog>() {
                log.line("exit");
            }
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
