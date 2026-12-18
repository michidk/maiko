FROM debian:13-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang lld llvm gdc gcc g++ xz-utils p7zip-full \
    ca-certificates patch qemu-user gcc-aarch64-linux-gnu g++-aarch64-linux-gnu \
    && llvm_bin=$(dirname "$(readlink -f "$(command -v clang)")") \
    && test -x "$llvm_bin/ld64.lld" && test -x "$llvm_bin/llvm-lipo" \
    && ln -s "$llvm_bin/ld64.lld" /usr/bin/ld64.lld \
    && ln -s "$llvm_bin/llvm-lipo" /usr/bin/llvm-lipo \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /work
