# Redguard in a browser (preview)

The web build runs the translated game as WebAssembly in a browser tab, with the same Rust runtime as the native builds: rustyglide draws through WebGPU, cpal plays through Web Audio and winit reads the page's keyboard and mouse. The player chooses their own game folder on the page; nothing is uploaded and nothing from the game is hosted.

This is a preview. Choose **Browser** in the website's platform selector, choose your Redguard installation folder, then click **Build browser game**. Once the build finishes, click **Play Redguard**. Translation, compilation and linking run on your device; the server supplies only game-free tools and runtime inputs. The first build can take a few minutes. Keep the tab open until Play becomes available.

The generated game is cached in this browser's private storage. Choosing the folder again reuses a build only when the executable, runtime kit, builder version and version 5 option match. Clearing site data removes the cached build and browser saves. The original installation is read-only.

## Requirements

- Chrome or Edge 137 or newer: the page needs WebGPU and WebAssembly JavaScript Promise Integration (JSPI). Firefox and Safari do not run it yet; the page says which feature is missing.
- An HTTPS origin or `localhost` (WebGPU and the private file storage are only available there).
- Your GOG copy of Redguard: the page reads the folder you choose, `RGFX.EXE`, the game data and, for music and movies, `game.gog` with `game.ins` beside the Redguard folder.

## Building

For development, the command-line build below uses the same translation and runtime. It is not needed to play through the website.

From the repository root, with Rust (and the `wasm32-unknown-unknown` target), Bun, Docker, `wasm-bindgen` 0.2.129 and the published Mac kit (`kits/macos.zip` from the website):

```sh
rustup target add wasm32-unknown-unknown
bun tools/web_build.mjs /path/to/Redguard/RGFX.EXE macos.zip web-build
```

The output folder holds the page (`index.html`, `play.js`, `host.js`) and the game module (`game/maiko_bg.wasm` and its bindings). Serve it from `localhost`, for example with `bunx serve web-build`, open it in Chrome and choose the GOG installation folder (the one with `Redguard` and `game.gog`) or the Redguard folder. The module contains code translated from your executable; do not publish it.

The build takes a few minutes and the Docker image `maiko-web-tools:13` (`platforms/web/Dockerfile`) is built on first use.

## How it works

**Translation.** SR's LLasm backend translates `RGFX.EXE` as for the Mac build, but in LLasm's 32-bit mode (`web_adapter` in `crates/patcher/src/llasm.rs`): a game address is a host address, which in 32-bit WebAssembly is an address in the module's memory, so no base is added. LLVM compiles the result to `wasm32` with tail calls. The browser compiler uses `-O0` for the translated engine because LLVM optimization of its roughly 60,000 block functions makes the first build impractical. The Rust runtime and instruction helpers are compiled separately with optimization. The module's memory is capped at 2 GiB, the game's address window.

**Waiting.** The game owns its main loop, but a page must give the browser its thread back to draw, play sound and deliver input. The page runs the game as a JSPI export; when the game swaps buffers, waits for the GPU or needs data from disk, the runtime calls an import that suspends the game until the browser has done its work (`crates/runtime/rust/os/web/mod.rs`, `web/play/host.js`). Swaps wait for the display refresh and are paced to 60 Hz as on the desktop. Host services also let the browser run when the game has not waited for 50 ms, as during loading and movies.

**Clock.** There is no clock thread. The web translation calls `rg_bios_refresh` before each of the game's 27 reads of the BIOS tick count (`finish_web`), so the count is current when the game polls it, and every host service refreshes it too.

**Files.** The chosen folder is mounted read-only at `/install` and read on demand in 1 MiB blocks. The files the game writes in its own folder (INI files, saves, the logbook, map states; `storage.rs` decides which) are kept in memory and in the browser's private storage (OPFS), seeded from the installation's copies the first time. Saves therefore stay in that browser profile.

**Instruction helpers.** SR's x87 helpers take single-precision operands as a by-value union, which the WebAssembly C ABI passes through a pointer; the build compiles those nine as `<name>_indirect` and the runtime provides the original names (`crates/runtime/rust/llasm.rs`). The runtime also supplies `remquo` and `frexp`, which Rust's WebAssembly target lacks.

**Website builder.** The web runtime kit contains the Rust host archive, instruction-helper objects and WASI builds of SR, LLVM and LLD. The worker links those fixed inputs with the translated game, then the Rust patcher runs `wasm-bindgen-cli-support` in memory to generate the final module and JavaScript bindings. A Blob loads the generated JavaScript on the page and imports the website's static file host. Neither the game files nor the generated module are sent to the server.

`maiko-kit export-web MACOS_KIT REVISION OUTPUT.zip` builds the game-free kit. The Mac kit supplies the pinned translator and its notices. The web kit adds the checksum-pinned LLVM-box 19.1.0-build1 WASI compiler and linker, the Rust runtime archive and instruction helpers. Its export list retains the binding descriptors without exposing Rust's compile-time descriptor implementations. The release pipeline exports all four kits and the website verifies their release checksums.

## What has been verified

With the GOG `RGFX.EXE` reference build, in headless Chrome 159 on Linux with WebGPU on SwiftShader, the website builds the game from a selected installation folder, enables Play, reaches the original menus, loads an installation save and responds to arrow-key movement. The console displays typed text before Enter is pressed. Selecting the folder again reuses the cached browser build.

The browser compiler's object output was also compared against the same compiler running under Wasmtime with real filesystem access. The two outputs were byte-identical. This checks the buffered WASI filesystem used during compilation.

These checks use a software GPU. Hardware graphics performance, audio playback by ear, writing and reloading new saves, the alternate executable builds, gamepads and other browsers have not been checked.

## Not yet done

- **Pointer lock.** The game's hidden-cursor mode uses positions inside the canvas; locking the pointer on a click would allow unlimited mouse look.
- **Exporting saves**, a launcher with the game options, and fullscreen from the page.
