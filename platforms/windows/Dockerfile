FROM debian:13-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update && apt-get install -y --no-install-recommends \
    nasm gcc g++ gcc-mingw-w64-x86-64-posix g++-mingw-w64-x86-64-posix binutils-mingw-w64-x86-64 \
    xvfb xauth libgl1-mesa-dri libglx-mesa0 curl ca-certificates \
    && base=https://dl.winehq.org/wine-builds/debian/pool/main/w/wine \
    && curl -fsSL "$base/wine-stable-amd64_10.0.0.0~trixie-1_amd64.deb" -o /tmp/wine-amd64.deb \
    && curl -fsSL "$base/wine-stable_10.0.0.0~trixie-1_amd64.deb" -o /tmp/wine-common.deb \
    && echo "efa44e3f504219c8807fce052645c6a2fe2138b525c8cb8c6c0f5068af05e368  /tmp/wine-amd64.deb" | sha256sum -c - \
    && echo "0b3d9379b93c65185d0463f3fe204309db5b3e4babea4fbae9773d3b9b054d6d  /tmp/wine-common.deb" | sha256sum -c - \
    && apt-get install -y --no-install-recommends /tmp/wine-amd64.deb \
    && dpkg-deb -x /tmp/wine-common.deb / \
    && mkdir -p /usr/lib/wine \
    && ln -s /opt/wine-stable/bin/wine64 /usr/lib/wine/wine64 \
    && ln -s /opt/wine-stable/bin/wineserver /usr/lib/wine/wineserver64 \
    && rm -rf /var/lib/apt/lists/* /tmp/wine-*.deb
LABEL org.maiko.wine-version="10.0"
WORKDIR /work
