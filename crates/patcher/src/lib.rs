//! Client-side build preparation shared by the native CLI and WebAssembly.
pub mod build;
pub mod finish;
pub mod image;
pub mod kit;
pub mod link;
pub mod llasm;
pub mod macho;
pub mod macos;
#[cfg(not(target_arch = "wasm32"))]
pub mod native;
pub mod prepare;
#[cfg(target_arch = "wasm32")]
mod wasm;
pub mod web;

#[cfg(not(target_arch = "wasm32"))]
pub mod macos_package;

/// Upstream revision shared by developer translations and release toolchains.
pub const SR_COMMIT: &str = "ac690ddf3010bc3d2c875cb1b5e8da4f53a8d5b3";
