# Link against glibc 2.36 so generated packages keep supporting Debian 12.
# This image is independent of the newer Windows/Wine development environment.
FROM debian:12-slim@sha256:8fc23199a66929a35c183c2592c022cd5a99f07fd512fc0e1b9cee4b7329fe2c
RUN apt-get update && apt-get install -y --no-install-recommends \
    nasm gcc g++ xvfb xauth libgl1-mesa-dri libglx-mesa0 curl ca-certificates \
    libasound2-dev libudev-dev libxkbcommon-x11-0 mesa-vulkan-drivers libvulkan1 libegl1 libssl-dev pkg-config gdb xdotool ffmpeg \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /work
