// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // The Linux video decoder probe runs in a child process of the app; it exits from here.
    if ps4upload_desktop_lib::gst_probe_child() {
        return;
    }
    ps4upload_desktop_lib::run();
}
