#!/bin/sh
# Builds Trickshot and installs it for this user, without questions:
#   ./install.sh ORIGINAL [remake]   ORIGINAL is the disc image, Trickshot.exe or the folder of the original game
#   ./install.sh --remove            saved progress stays
# For installers to carry to other computers: tools/release.sh
set -eu
if [ "${1:-}" = --remove ]; then
    exec "${XDG_DATA_HOME:-$HOME/.local/share}/trickshot/uninstall" --silent
fi
[ -n "${1:-}" ] || { sed -n '3,4s/^#  *//p' "$0"; exit 1; }
original=$(realpath "$1")
cd "$(dirname "$0")"
cargo build --release --bins
mkdir -p dist
target/release/setup --pack dist/this-computer.run target/release/setup target/release/trickshot trickshot
chmod 755 dist/this-computer.run
dist/this-computer.run --silent --no-desktop --original "$original" --edition "${2:-minimal}"
rm dist/this-computer.run
