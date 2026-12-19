# LLVM for the browser build (tools/web_build.mjs): optimizes the translated game and compiles it and
# SR's instruction helpers to 32-bit WebAssembly. wasi-libc supplies the C headers the helpers use.
FROM debian:13-slim@sha256:353279db7fe205451ab3aaf24621c31ce51c344b72fc8a1e9e8003dc03833747
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang-19 llvm-19 lld-19 wasi-libc patch \
    && rm -rf /var/lib/apt/lists/*
ENV PATH=/usr/lib/llvm-19/bin:$PATH
