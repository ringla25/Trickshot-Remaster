#!/bin/sh
# Builds both installers into dist/: tools/release.sh
# Needs Docker, the image from tools/Dockerfile, Rust with the target x86_64-pc-windows-gnu, and `cargo fetch` done once.
# Nothing of the original game is needed or packed.
set -eu
cd "$(dirname "$0")/.."
v=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
mkdir -p dist target/release-build
docker run --rm -i --network none -u "$(id -u):$(id -g)" \
    -v "$PWD:/w:ro" -v "$PWD/target/release-build:/t" -v "$(rustc --print sysroot):/rust:ro" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/cargo/registry:ro" \
    -e CARGO_HOME=/cargo -e PATH=/rust/bin:/usr/bin:/bin -w /w "${IMAGE:-trickshot-build}" sh -euc '
    keep="--remap-path-prefix=/w=. --remap-path-prefix=/cargo/registry/src=crates --remap-path-prefix=/rust=rust -C strip=symbols"
    x86_64-w64-mingw32-windres -I tools/windows tools/windows/trickshot.rc /t/icon.o
    RUSTFLAGS="$keep" cargo build --release --offline --target x86_64-unknown-linux-gnu --target-dir /t --bins
    RUSTFLAGS="$keep -C link-arg=/t/icon.o" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
        cargo build --release --offline --target x86_64-pc-windows-gnu --target-dir /t --bins'
l=target/release-build/x86_64-unknown-linux-gnu/release
w=target/release-build/x86_64-pc-windows-gnu/release
$l/setup --pack "dist/Trickshot-$v-Linux.run" $l/setup $l/trickshot trickshot
$l/setup --pack "dist/Trickshot-$v-Windows.exe" $w/setup.exe $w/trickshot.exe trickshot.exe
chmod 755 "dist/Trickshot-$v-Linux.run"
(cd dist && sha256sum "Trickshot-$v-Linux.run" "Trickshot-$v-Windows.exe" > SHA256.txt && ls -l "Trickshot-$v"-* && cat SHA256.txt)
