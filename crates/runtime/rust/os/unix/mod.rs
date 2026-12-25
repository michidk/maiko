//! Unix host implementation.
mod crash;
#[cfg(not(target_os = "macos"))]
mod dialog;
mod filesystem;
mod host;
mod memory;

pub(crate) use crash::*;
#[cfg(not(target_os = "macos"))]
pub(crate) use dialog::*;
pub(crate) use filesystem::*;
pub(crate) use host::*;
pub(crate) use memory::*;

mod logging;
pub(crate) use logging::{capture_output, logging_thread, write_console};
