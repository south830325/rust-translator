// 在 Windows release 版隱藏多餘的命令列視窗
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rust_translator_lib::run()
}
