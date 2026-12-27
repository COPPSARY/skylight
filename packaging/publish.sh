#!/bin/sh
# Writes what Homebrew, the AUR and winget need for one release, from the
# templates beside their packaging.
#
#   packaging/publish.sh 1.2.3 SHA256SUMS.txt out
set -eu
[ $# = 3 ] || { echo "Usage: publish.sh <version> <SHA256SUMS.txt> <folder>" >&2; exit 2; }
version=$1 sums=$2 out=$3
here=$(cd "$(dirname "$0")" && pwd)
# The version goes into a script and into file names.
echo "$version" | grep -qxE '[0-9]+\.[0-9]+\.[0-9]+' || { echo "Not a version: $version" >&2; exit 1; }

sum() {
    found=$(awk -v name="$1" '$2 == name || $2 == "*" name { print tolower($1) }' "$sums")
    echo "$found" | grep -qxE '[0-9a-f]{64}' || { echo "$sums has no checksum for $1" >&2; exit 1; }
    echo "$found"
}
windows=$(sum SkylightSetup.exe)
linux=$(sum skylight-linux-x86_64.tar.gz)
macos=$(sum skylight-macos.dmg)

fill() {
    sed -e "s/@VERSION@/$version/g" \
        -e "s/@SHA256_WINDOWS@/$(echo "$windows" | tr a-f A-F)/g" \
        -e "s/@SHA256_LINUX@/$linux/g" \
        -e "s/@SHA256_MACOS@/$macos/g" "$1" > "$2"
}
mkdir -p "$out/homebrew/Casks" "$out/aur" "$out/winget"
fill "$here/macos/skylight.rb" "$out/homebrew/Casks/skylight.rb"
for f in PKGBUILD skylight-bin.install; do fill "$here/linux/aur/$f" "$out/aur/$f"; done
for f in "$here"/windows/winget/*.yaml; do fill "$f" "$out/winget/$(basename "$f")"; done
echo "Written to $out"
