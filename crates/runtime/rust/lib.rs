//! Host services shared by the statically translated Redguard executable.
pub mod audio;
pub mod crash;
pub mod dialog;
pub mod files;
pub mod guest;
pub mod host;
pub mod input;
pub mod install;
pub mod installed_media;
pub mod llasm;
pub mod mixer;
pub use maiko_launcher::locate;
pub mod logging;
pub mod media;
pub mod memory;
pub mod movies;
mod os;
/// Files: `std::fs` on desktop systems, the page's file system in a browser.
#[cfg(target_arch = "wasm32")]
pub(crate) use os::fs;
#[cfg(target_arch = "wasm32")]
pub use os::{arguments, breathe, run_game, wait};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::fs;
/// Clocks: the browser has no `std::time::Instant`.
pub mod time {
    #[cfg(not(target_arch = "wasm32"))]
    pub use std::time::*;
    #[cfg(target_arch = "wasm32")]
    pub use web_time::*;
}

/// Whether `path` names a regular file (following links).
pub(crate) fn is_file(path: impl AsRef<std::path::Path>) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file())
}

/// The process's working directory; the page has none, so the runtime keeps its own.
#[cfg(target_arch = "wasm32")]
static CURRENT_DIR: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);
pub(crate) fn current_dir() -> std::io::Result<std::path::PathBuf> {
    #[cfg(target_arch = "wasm32")]
    return CURRENT_DIR
        .locked()
        .clone()
        .ok_or_else(|| std::io::ErrorKind::NotFound.into());
    #[cfg(not(target_arch = "wasm32"))]
    std::env::current_dir()
}
pub(crate) fn set_current_dir(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let path = fs::canonicalize(path)?;
        if !fs::metadata(&path)?.is_dir() {
            return Err(std::io::ErrorKind::NotADirectory.into());
        }
        *CURRENT_DIR.locked() = Some(path);
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    std::env::set_current_dir(path)
}
pub mod platform;
pub mod redbook;
pub mod storage;
pub mod stream;
pub mod timing;

/// Lock a mutex, recovering the data if a panicking thread poisoned it: the runtime's state
/// stays usable for shutdown and error reporting after a failed service.
pub(crate) trait Locked<T> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T>;
}
impl<T> Locked<T> for std::sync::Mutex<T> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}
