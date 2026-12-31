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
# Version resources: unsigned binaries without one are more likely to be flagged by heuristic
# scanners (issue #60). The launcher's carries the icon too; the game's is a kit link input
# (support/link/maiko-version.o) that LLD links into maiko.exe.
version=${MAIKO_VERSION:?}
numeric=$(echo "$version" | tr . ,),0
resource() { # OUTPUT DESCRIPTION INTERNAL-NAME FILE-NAME [EXTRA-LINE]
  cat > resource.rc <<EOF
$5
1 VERSIONINFO
FILEVERSION $numeric
PRODUCTVERSION $numeric
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Maiko contributors"
      VALUE "FileDescription", "$2"
      VALUE "FileVersion", "$version"
      VALUE "InternalName", "$3"
      VALUE "LegalCopyright", "Copyright (c) 2026 Maiko contributors. MIT License."
      VALUE "OriginalFilename", "$4"
      VALUE "ProductName", "Maiko"
      VALUE "ProductVersion", "$version"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
EOF
  x86_64-w64-mingw32-windres resource.rc -O coff -o "$1"
}
resource maiko-icon.o "Maiko Launcher" maiko-launcher maiko-launcher.exe '1 ICON "maiko.ico"'
resource /out/link/maiko-version.o "TESA: Redguard (Maiko)" maiko maiko.exe
x86_64-w64-mingw32-gcc -O2 -s -mwindows -o /out/runtime/maiko-launcher.exe launcher_main.c maiko-icon.o libmaiko_launcher.a -L/work \
  -lshell32 -lole32 -luser32 -lgdi32 -ladvapi32 -lopengl32 $imports \
  -lkernel32 -lntdll -luserenv -lws2_32 -ldbghelp
