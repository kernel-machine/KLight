// WebKitGTK workaround for Linux with the NVIDIA proprietary driver.
//
// A web process that has replaced or lost a WebGL context (the 3D view, opened
// and closed) segfaults inside libnvidia-eglcore while it tears down, as soon
// as its window closes. Nothing is lost, but Ubuntu shows a crash report a few
// seconds later. Seen with WebKitGTK 2.52.6 and driver 580.196.07, with and
// without WEBKIT_DISABLE_DMABUF_RENDERER. Killing the web process before the
// window closes skips that teardown: the page has no unload work to do (the
// engine sees its connection drop, as with any client that goes away).

/// Kills the web process of `window`'s webview. Call it before the window is
/// destroyed: the request is queued on the event loop ahead of the destroy.
#[cfg(target_os = "linux")]
pub fn terminate<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>) {
    let label = window.label().to_owned();
    if let Err(e) = window.with_webview(|webview| {
        use webkit2gtk::WebViewExt;
        webview.inner().terminate_web_process();
    }) {
        eprintln!("cannot stop the web process of {label}: {e}");
    }
}

/// Nothing to do outside Linux: WebKitGTK is not used there.
#[cfg(not(target_os = "linux"))]
pub fn terminate<R: tauri::Runtime>(_window: &tauri::WebviewWindow<R>) {}
