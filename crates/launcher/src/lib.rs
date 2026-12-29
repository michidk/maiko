//! Maiko's launcher: finds the game folder, shows the original Redguard launcher with artwork read
//! from the player's own `REDGUARD.EXE`, and starts the native game with the chosen options.
//!
//! The library half (finding the game, the launcher settings and the artwork reader) is shared with
//! the game runtime and has no UI; the window is the `maiko` binary (feature `app`).
#[cfg(feature = "app")]
pub mod app;
pub mod artwork;
pub mod font;
pub mod locate;
pub mod package;
#[cfg(feature = "app")]
pub mod picker;
#[cfg(feature = "app")]
pub mod report;
pub mod settings;

/// cpal 0.18 links CoreAudio's process taps (macOS 14.2) for loopback recording, which the
/// macOS 11.3 SDK the kits link against lacks. Maiko only plays audio, so loopback never runs;
/// these report it unsupported. Defined here because both the launcher and the game link this crate.
/// shortcut: shadows the system functions; remove when the kits link against a 14.2 or newer SDK.
#[cfg(target_os = "macos")]
mod process_tap {
    use std::ffi::c_void;
    /// kAudioHardwareUnsupportedOperationError ('unop').
    const UNSUPPORTED: i32 = 0x756e_6f70;
    #[unsafe(no_mangle)]
    extern "C" fn AudioHardwareCreateProcessTap(_: *const c_void, _: *mut u32) -> i32 {
        UNSUPPORTED
    }
    #[unsafe(no_mangle)]
    extern "C" fn AudioHardwareDestroyProcessTap(_: u32) -> i32 {
        UNSUPPORTED
    }
}
