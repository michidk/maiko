set -e
cd /work
mkdir -p /out/link /out/runtime
cp libmaiko_host.a /out/link/
gcc=$(dirname "$(x86_64-w64-mingw32-gcc -print-libgcc-file-name)"); mingw=/usr/x86_64-w64-mingw32/lib
cp $mingw/crt2.o $gcc/crtbegin.o $gcc/crtend.o /out/link/
resolve() {
  for directory in /work $gcc $mingw; do
    # Static archives first so winpthread links in and the game needs no MinGW DLL.
    for file in lib$1.a $1.lib lib$1.dll.a $1.dll.a; do
      if [ -f $directory/$file ]; then cp -L $directory/$file /out/link/; return; fi
    done
  done
  echo "No library for -l$1" >&2; exit 1
}
for library in opengl32 ws2_32 userenv ntdll advapi32 dbghelp gcc_eh winpthread user32 shell32 ole32 mingw32 gcc moldname mingwex msvcrt kernel32 pthread "$@"; do resolve "$library"; done
imports=""
for library in "$@"; do imports="$imports -l$library"; done
echo '1 ICON "maiko.ico"' > maiko.rc
x86_64-w64-mingw32-windres maiko.rc -O coff -o maiko-icon.o
x86_64-w64-mingw32-gcc -O2 -s -mwindows -o /out/runtime/launcher.exe launcher_main.c maiko-icon.o libmaiko_launcher.a -L/work \
  -lshell32 -lole32 -luser32 -lgdi32 -ladvapi32 -lopengl32 $imports \
  -lkernel32 -lntdll -luserenv -lws2_32 -ldbghelp
