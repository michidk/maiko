# LLVM for the browser build (tools/web_build.mjs): optimizes the translated game and compiles it and
# SR's instruction helpers to 32-bit WebAssembly. wasi-libc supplies the C headers the helpers use.
FROM debian:13-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang-19 llvm-19 lld-19 wasi-libc patch \
    && rm -rf /var/lib/apt/lists/*
ENV PATH=/usr/lib/llvm-19/bin:$PATH
