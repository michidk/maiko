FROM debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang lld llvm gdc gcc g++ xz-utils p7zip-full \
    ca-certificates patch qemu-user gcc-aarch64-linux-gnu g++-aarch64-linux-gnu \
    && llvm_bin=$(dirname "$(readlink -f "$(command -v clang)")") \
    && test -x "$llvm_bin/ld64.lld" && test -x "$llvm_bin/llvm-lipo" \
    && ln -s "$llvm_bin/ld64.lld" /usr/bin/ld64.lld \
    && ln -s "$llvm_bin/llvm-lipo" /usr/bin/llvm-lipo \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /work
