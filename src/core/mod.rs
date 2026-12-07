//! Pure logic: templates, rendering, lint rules, error explanations and target
//! resolution. No file, network, process or environment access; `tests/architecture.rs`
//! keeps it that way.

pub mod config;
pub mod explain;
pub mod lint;
pub mod render;
pub mod target;
pub mod template;
