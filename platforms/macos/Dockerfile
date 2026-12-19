FROM debian:13-slim@sha256:353279db7fe205451ab3aaf24621c31ce51c344b72fc8a1e9e8003dc03833747
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang lld llvm gdc gcc g++ xz-utils p7zip-full \
    ca-certificates patch qemu-user gcc-aarch64-linux-gnu g++-aarch64-linux-gnu \
    && llvm_bin=$(dirname "$(readlink -f "$(command -v clang)")") \
    && test -x "$llvm_bin/ld64.lld" && test -x "$llvm_bin/llvm-lipo" \
    && ln -s "$llvm_bin/ld64.lld" /usr/bin/ld64.lld \
    && ln -s "$llvm_bin/llvm-lipo" /usr/bin/llvm-lipo \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /work
