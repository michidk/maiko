set -e
cd /work
mkdir -p /out/link /out/runtime
cp libmaiko_host.a /out/link/
for file in /usr/lib/x86_64-linux-gnu/crt1.o /usr/lib/x86_64-linux-gnu/crti.o /usr/lib/x86_64-linux-gnu/crtn.o \
    /usr/lib/gcc/x86_64-linux-gnu/12/crtbegin.o /usr/lib/gcc/x86_64-linux-gnu/12/crtend.o /usr/lib/gcc/x86_64-linux-gnu/12/libgcc.a \
    /lib/x86_64-linux-gnu/libgcc_s.so.1 /lib/x86_64-linux-gnu/libc.so.6 /usr/lib/x86_64-linux-gnu/libc_nonshared.a \
    /lib64/ld-linux-x86-64.so.2 /lib/x86_64-linux-gnu/libm.so.6 \
    /usr/lib/x86_64-linux-gnu/libasound.so.2 /usr/lib/x86_64-linux-gnu/libudev.so.1; do
  cp -L $file /out/link/
done
gcc -O2 -s -o /out/runtime/maiko launcher_main.c libmaiko_launcher.a \
  -Wl,--as-needed -lasound -lgcc_s -lutil -lrt -lpthread -lm -ldl
