//! Host OS mechanisms. Shared DOS policy stays in the runtime's domain modules.
//! CPU translation is selected independently by the `llasm` feature.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
pub(crate) use linux::*;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;
#[cfg(unix)]
pub(crate) use unix::*;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::*;
#[cfg(target_arch = "wasm32")]
pub use web::{arguments, breathe, run_game, wait};
#[cfg(windows)]
pub(crate) use windows::*;
