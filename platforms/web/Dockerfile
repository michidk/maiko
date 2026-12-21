# LLVM for the browser build (tools/web_build.mjs): optimizes the translated game and compiles it and
# SR's instruction helpers to 32-bit WebAssembly. wasi-libc supplies the C headers the helpers use.
FROM debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang-19 llvm-19 lld-19 wasi-libc patch \
    && rm -rf /var/lib/apt/lists/*
ENV PATH=/usr/lib/llvm-19/bin:$PATH
