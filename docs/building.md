# Source checks

For a runnable package from your own installation, use the [client-side browser builder or Rust CLI](client-builder.md). You need to own Redguard; game files and generated packages do not belong in this repository.

## Requirements

- Rust through [rustup](https://rustup.rs/). `rust-toolchain.toml` pins the compiler.
- ALSA (`libasound2-dev`) and udev (`libudev-dev`) development libraries for the runtime tests on Linux.
- Python 3.11 and a C/C++ compiler for the existing independent interface tests.
- Bun for the static website.

## Checks without game files

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo clippy -p maiko-host --features llasm --target wasm32-unknown-unknown --locked -- -D warnings
cargo test --workspace --locked
sh tests/check_portable.sh
python3 tests/check_patch_tables.py
python3 -m tools.audit_runtime --check
bun install --frozen-lockfile
bun test web
```

Cargo uses its configured shared target directory; do not override it.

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

## Local development containers

`platforms/windows/Dockerfile` defines the optional compiler, assembler and Wine environment used by the local build and test tools. `platforms/linux/Dockerfile` extends it with ALSA and udev development libraries, Mesa's Vulkan and EGL drivers and debugging tools. These images are development dependencies; the browser builder, release pipeline and generated game packages run without Docker.

The tools build these images automatically when needed, using only the corresponding `platforms/<os>/` directory as the build context. Game files, caches and the rest of the checkout are excluded from that context without a `.dockerignore` file.
