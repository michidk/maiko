# Redguard in a browser (preview)

The web build runs the translated game as WebAssembly in a browser tab, with the same Rust runtime as the native builds: rustyglide draws through WebGPU, cpal plays through Web Audio and winit reads the page's keyboard and mouse. The player chooses their own game folder on the page; nothing is uploaded and nothing from the game is hosted.

This is a preview. The game module is built locally with `tools/web_build.mjs`; the browser builder on the website does not offer it yet (see [Not yet done](#not-yet-done)).

## Requirements

- Chrome or Edge 137 or newer: the page needs WebGPU and WebAssembly JavaScript Promise Integration (JSPI). Firefox and Safari do not run it yet; the page says which feature is missing.
- An HTTPS origin or `localhost` (WebGPU and the private file storage are only available there).
- Your GOG copy of Redguard: the page reads the folder you choose, `RGFX.EXE`, the game data and, for music and movies, `game.gog` with `game.ins` beside the Redguard folder.

## Building

From the repository root, with Rust (and the `wasm32-unknown-unknown` target), Bun, Docker, `wasm-bindgen` 0.2.129 and the published Mac kit (`kits/macos.zip` from the website):

```sh
rustup target add wasm32-unknown-unknown
bun tools/web_build.mjs /path/to/Redguard/RGFX.EXE macos.zip web-build
```

The output folder holds the page (`index.html`, `play.js`, `host.js`) and the game module (`game/maiko_bg.wasm` and its bindings). Serve it from `localhost`, for example with `bunx serve web-build`, open it in Chrome and choose the GOG installation folder (the one with `Redguard` and `game.gog`) or the Redguard folder. The module contains code translated from your executable; do not publish it.

The build takes a few minutes and the Docker image `maiko-web-tools:13` (`platforms/web/Dockerfile`) is built on first use.

## How it works

**Translation.** SR's LLasm backend translates `RGFX.EXE` as for the Mac build, but in LLasm's 32-bit mode (`web_adapter` in `crates/patcher/src/llasm.rs`): a game address is a host address, which in 32-bit WebAssembly is an address in the module's memory, so no base is added. LLVM compiles the result to `wasm32` with tail calls. The module's memory is capped at 2 GiB, the game's address window.

**Waiting.** The game owns its main loop, but a page must give the browser its thread back to draw, play sound and deliver input. The page runs the game as a JSPI export; when the game swaps buffers, waits for the GPU or needs data from disk, the runtime calls an import that suspends the game until the browser has done its work (`crates/runtime/rust/os/web/mod.rs`, `web/play/host.js`). Swaps wait for the display refresh and are paced to 60 Hz as on the desktop. Host services also let the browser run when the game has not waited for 50 ms, as during loading and movies.

**Clock.** There is no clock thread. The web translation calls `rg_bios_refresh` before each of the game's 27 reads of the BIOS tick count (`finish_web`), so the count is current when the game polls it, and every host service refreshes it too.

**Files.** The chosen folder is mounted read-only at `/install` and read on demand in 1 MiB blocks. The files the game writes in its own folder (INI files, saves, the logbook, map states; `storage.rs` decides which) are kept in memory and in the browser's private storage (OPFS), seeded from the installation's copies the first time. Saves therefore stay in that browser profile.

**Instruction helpers.** SR's x87 helpers take single-precision operands as a by-value union, which the WebAssembly C ABI passes through a pointer; the build compiles those nine as `<name>_indirect` and the runtime provides the original names (`crates/runtime/rust/llasm.rs`). The runtime also supplies `remquo` and `frexp`, which Rust's WebAssembly target lacks.

## What has been verified

With the GOG `RGFX.EXE` (build 1.0 reference image), in headless Chromium 156 on Linux with WebGPU on SwiftShader (a software GPU): the game reaches the main menu, starts a new game, loads the opening ship scene and responds to the keyboard; the GOG disc image is mounted for music and movies and Web Audio opens. In that environment the browser presents about five frames per second; the game itself used about 9 ms per frame in the menu. Hardware-GPU frame rates, audio playback by ear, saving and loading, the build 5.0 executable, gamepads and other browsers have not been checked.

## Not yet done

- **Building in the browser.** The website's builder would need two more kit tools: LLVM's `llc` with the WebAssembly backend (the kit's LLVM is built for x86 and ARM only) and `wasm-bindgen` compiled for WASI. With those, the page could build the module from the player's `RGFX.EXE` and keep it in browser storage.
- **Pointer lock.** The game's hidden-cursor mode uses positions inside the canvas; locking the pointer on a click would allow unlimited mouse look.
- **Exporting saves**, a launcher with the game options, and fullscreen from the page.
