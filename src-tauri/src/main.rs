// A windowed app: no console window behind it (log lines still show in development builds).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    sonora_lib::run()
}
