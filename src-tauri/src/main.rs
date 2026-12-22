#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if frostgauge_lib::run_statusline_capture_if_requested() {
        return;
    }
    frostgauge_lib::run()
}
