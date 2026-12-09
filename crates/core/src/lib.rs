//! Typing Coach core.
//!
//! Everything in this crate is plain Rust with no browser dependencies, so it can be
//! unit-tested natively (`cargo test -p typing-core`) and compiled to WebAssembly for
//! the web app.
//!
//! * [`engine`]   – the keystroke-by-keystroke typing session state machine
//! * [`analysis`] – per-session statistics (WPM, accuracy, per-key and per-bigram data)
//! * [`endless`], [`endurance`] – endless practice text, and how your speed holds up
//!   over a long session
//! * [`profile`]  – long-term, recency-weighted skill profile and weakness ranking
//! * [`drills`]   – offline practice generators built from your weaknesses
//! * [`excel`], [`code`], [`numbers`], [`paragraphs`] – offline practice for Excel
//!   formulas, code snippets, numbers and multi-line text (typed with Enter). Their
//!   content (snippets, documents, formula and sentence templates, word lists) lives
//!   in JSON files under `crates/core/templates/`, read by [`template`]
//! * [`prompt`]   – the shared passage instructions, and the Claude request and response
//! * [`gemini`]   – the Gemini request (with a cacheable opening) and response
//! * [`pricing`]  – models, prices and token-cost accounting (incl. cache savings)
//! * [`api`]      – JSON shapes shared by the web app and the server

pub mod analysis;
pub mod api;
pub mod code;
pub mod drills;
pub mod endless;
pub mod endurance;
pub mod engine;
pub mod excel;
pub mod gemini;
pub mod keyboard;
pub mod library;
pub mod numbers;
pub mod paragraphs;
pub mod pricing;
pub mod profile;
pub mod prompt;
pub mod rng;
pub mod settings;
pub mod template;
pub mod text;
pub mod words;
