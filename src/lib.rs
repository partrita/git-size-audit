//! git-size-audit — audit the full git history for bloated blobs, deleted large files,
//! duplicates and per-extension size, and draft (never run) git filter-repo cleanup commands.
//!
//! Pure Rust (v0.2.0): zero dependencies, single static binary.

pub mod cli;
pub mod gitio;
pub mod helptext;
pub mod json;
pub mod render;
pub mod scanner;
pub mod sizes;
pub mod suggest;

/// Crate version (kept in sync with `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// CLI tool name used in help, reports and error messages.
pub const TOOL_NAME: &str = "git-size-audit";
