#!/bin/sh
set -eu
cd /work
cc='gcc -Wall -Wextra -Werror -O2 -I/work -I/linux'
native_libs='-lasound -ludev'
objects='service.o entry.o rgfx.o /work/libmaiko_host.a'
for name in clip numeric heap directory input rob_vertex file_read animation_flags attribute animation_advance critical movie_clock audio close; do
    $cc /tests/original_$name.c $objects -Wl,--gc-sections -no-pie $native_libs -ldl -pthread -lm -o original-$name
    if [ "$name" = file_read ] && [ -n "${MAIKO_LINK_ONLY:-}" ]; then
        : # reads SYSTEM.INI from a real game folder; release kit builds only have RGFX.EXE
    elif [ "$name" = input ]; then
        xvfb-run -a ./original-$name
    elif [ "$name" = close ]; then
        xvfb-run -a xtask check-original-shutdown
    else
        ./original-$name
    fi
done
$cc /tests/native_timing.c /work/libmaiko_runtime.a -Wl,--gc-sections $native_libs -ldl -pthread -lm -o linux-timing
./linux-timing
$cc /tests/linux_fault.c $objects -Wl,--gc-sections -no-pie $native_libs -ldl -pthread -lm -o linux-fault
xtask check-linux-fault
