//! Typing Coach – a Rust + WebAssembly typing trainer.
//!
//! The UI is written with Leptos (client-side rendering) and bundled by Trunk.
//! All typing logic, analytics and prompt building live in the `typing-core` crate.
//! The `typing-server` crate serves this app, stores its data in SQLite and makes
//! the Claude and Gemini calls.

mod account;
mod api;
mod app;
mod charts;
mod endless_view;
mod insights;
mod library_view;
mod practice;
mod settings_view;
mod state;
mod storage;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
}
