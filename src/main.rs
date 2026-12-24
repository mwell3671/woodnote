#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Native GUI code passes many paint tokens explicitly and deliberately casts WNDPROC addresses.
#![allow(
    unused_unsafe,
    clippy::too_many_arguments,
    clippy::needless_range_loop,
    clippy::unnecessary_cast,
    clippy::manual_clamp,
    clippy::unnecessary_unwrap,
    clippy::unnecessary_min_or_max
)]
mod gdi;
mod winapp;

fn main() {
    if let Some(code) = woodnote::update::run_helper_if_requested() {
        std::process::exit(code);
    }
    let dir = winapp::resolve_data_dir();
    if let Err(e) = winapp::run(dir) {
        eprintln!("木笺启动失败：{e}");
    }
}
