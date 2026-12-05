// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if let Err(err) = app_lib::run() {
        eprintln!("falha ao iniciar a aplicação: {err}");
        std::process::exit(1);
    }
}
