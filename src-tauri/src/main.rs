// Keep the console window hidden on Windows release builds. Harmless on Linux, and
// cheaper to leave in place than to explain its absence if the app is ever ported.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        println!("AppsManager {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Fix WebKitGTK DMA-BUF Wayland driver stalls on NVIDIA/hybrid GPUs.
    // Without this, WebKitGTK windows on Linux Wayland open completely blank
    // and only become visible after resizing or toggling fullscreen.
    if std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_err() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none()
    {
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    }
    appsmanager_lib::run()
}
