# Source checks

For a runnable package from your own installation, use the [client-side browser builder or Rust CLI](client-builder.md). You need to own Redguard; game files and generated packages do not belong in this repository.

## Requirements

- Rust through [rustup](https://rustup.rs/). `rust-toolchain.toml` pins the compiler.
- ALSA (`libasound2-dev`) and udev (`libudev-dev`) development libraries for the runtime tests on Linux.
- A C/C++ compiler for the existing independent interface tests.
- Bun for the static website.

## Checks without game files

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo clippy -p maiko-host --features llasm --target wasm32-unknown-unknown --locked -- -D warnings
cargo test --workspace --locked
sh tests/check_portable.sh
cargo xtask check-patch-tables
cargo xtask audit-runtime --check
bun install --frozen-lockfile
bun test web
```

Cargo uses its configured shared target directory; do not override it.

The release builds the shared WebAssembly compilers once, then builds runtime
kits in parallel Linux, Windows and macOS groups. The macOS
group also exports the browser kit from its newly built macOS kit. To build one
group locally, run `cargo xtask kits --target linux --output kits` (or use
`windows` or `macos`). Omit `--target` to build all four kits. Each invocation
writes checksums for its own outputs; the release workflow collects all four
archives and generates the combined `SHA256SUMS` before building the site.

The website build (`bun run build`) optionally inserts `MAIKO_HEAD_INJECT` as
HTML at the end of the page's `<head>`. The deployment workflow reads it from
the repository Actions variable of the same name. Leave it unset for a build
without extra headers. Treat its value as trusted deployment code: HTTPS
script origins are also added to the page's `script-src` and `connect-src`
content security policy. The injected HTML is public in the built site;
never put secrets in this variable. Changing the variable requires a new
Pages deployment.

The runtime and package builders have command-line help for their supported options. Downloaded dependencies and generated output stay in ignored `.cache/` and `artifacts/` directories. Original installations and media are read-only inputs. Generated packages are for the owner's local use and must not be uploaded as release assets.

A Linux or Wine check does not establish real-Windows acceptance. Dummy audio and software rendering checks do not establish hardware playback or rendering.

## Development commands

Run `cargo xtask --help` from the repository root. Add the WebAssembly target with `rustup target add wasm32-unknown-unknown` before the source checks. The patch-table and runtime checks can also be run together with `cargo xtask verify`.

For an owned installation, inspect the executable or generate native assembly locally. The first translation needs Git, tar, timeout and a C/C++ toolchain. Use `--sr PATH` to reuse an already patched SR binary.

```sh
cargo xtask inspect --install /path/to/Redguard
cargo xtask translate --install /path/to/Redguard
cargo xtask translate-llasm --install /path/to/Redguard
```

Use the native translation directory printed by the command for desktop builds. Omit `--link-only` and supply `--menu-autosave PATH` to exercise a disposable menu scenario. See `cargo xtask build-linux --help` for gameplay, movie and save checks. The Windows development command runs under Wine.

```sh
cargo xtask build-linux artifacts/native-ID --install /path/to/Redguard --link-only
cargo xtask build-windows artifacts/native-ID --install /path/to/Redguard --link-only
```

## Local development containers

`platforms/windows/Dockerfile` defines the optional compiler, assembler and Wine environment used by the local build and test tools. `platforms/linux/Dockerfile` defines an independent Debian 12 environment with ALSA and udev development libraries, Mesa's Vulkan and EGL drivers and debugging tools. Linux stays on glibc 2.36 to preserve the generated packages' compatibility baseline while the Windows and macOS tools use Debian 13. These images are development dependencies; the browser builder, release pipeline and generated game packages run without Docker.

The tools build these images automatically when needed, using only the corresponding `platforms/<os>/` directory as the build context. Game files, caches and the rest of the checkout are excluded from that context without a `.dockerignore` file.
