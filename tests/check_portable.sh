#!/bin/sh
# Source checks that need no original game files, Docker or downloaded SDK.
# The storage and import-interruption checks are Rust integration tests: cargo test --workspace.
set -eu
cd "$(dirname "$0")/.."
cargo test -p xtask --locked
build=$(mktemp -d)
trap 'rm -rf "$build"' EXIT HUP INT TERM
cc=${CC:-cc}
rust_runtime=$(cargo xtask runtime --target x86_64-unknown-linux-gnu)
"$cc" -Wall -Wextra -Werror -O2 -no-pie -Icrates/runtime tests/cd_image.c "$rust_runtime" -Wl,--gc-sections -lasound -ludev -ldl -lpthread -lm -o "$build/cd-image"
cargo xtask check-cd-image "$build/cd-image"

"$cc" -Wall -Wextra -Werror -O2 -no-pie -Icrates/runtime -Iplatforms/linux tests/installed_movies.c "$rust_runtime" -Wl,--gc-sections -lasound -ludev -ldl -lpthread -lm -o "$build/installed-movies"
mkdir "$build/movies"
(cd "$build/movies" && ../installed-movies)

"$cc" -Wall -Wextra -Werror -O2 -Icrates/runtime tests/native_timing.c "$rust_runtime" -Wl,--gc-sections -lasound -ludev -ldl -lpthread -lm -o "$build/timing"
"$build/timing"
