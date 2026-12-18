FROM debian:13-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
RUN apt-get update && apt-get install -y --no-install-recommends \
    nasm gcc g++ gcc-mingw-w64-x86-64-posix g++-mingw-w64-x86-64-posix binutils-mingw-w64-x86-64 \
    xvfb xauth libgl1-mesa-dri libglx-mesa0 curl ca-certificates \
    && base=https://dl.winehq.org/wine-builds/debian/pool/main/w/wine \
    && curl -fsSL "$base/wine-stable-amd64_10.0.0.0~bookworm-1_amd64.deb" -o /tmp/wine-amd64.deb \
    && curl -fsSL "$base/wine-stable_10.0.0.0~bookworm-1_amd64.deb" -o /tmp/wine-common.deb \
    && echo "57ea31156f508dfba175eb2db3467346aaa9b0ca948785959ac67778cfdac42b  /tmp/wine-amd64.deb" | sha256sum -c - \
    && echo "69ca6a124fa8dfaf9cc2467d2fbcaf4e2edf7b5f641d66765fd3b22a120210e4  /tmp/wine-common.deb" | sha256sum -c - \
    && apt-get install -y --no-install-recommends /tmp/wine-amd64.deb \
    && dpkg-deb -x /tmp/wine-common.deb / \
    && mkdir -p /usr/lib/wine \
    && ln -s /opt/wine-stable/bin/wine64 /usr/lib/wine/wine64 \
    && ln -s /opt/wine-stable/bin/wineserver /usr/lib/wine/wineserver64 \
    && rm -rf /var/lib/apt/lists/* /tmp/wine-*.deb
LABEL org.maiko.wine-version="10.0"
WORKDIR /work
