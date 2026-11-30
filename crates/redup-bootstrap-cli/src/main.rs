//! Утилита bt: диагностика и управление службами.

mod app;
mod commands;
mod common;

#[tokio::main]
async fn main() {
    let code = app::run().await;
    std::process::exit(code.code());
}
