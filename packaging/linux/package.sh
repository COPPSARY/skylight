#!/bin/sh
# Builds the programs and packs them for others, as
# dist/skylight-linux-x86_64.tar.gz. They need a system at least as new as this one.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
# Without this the programs would contain the folders of whoever built them.
sep=$(printf '\037')
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home${sep}--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo${sep}--remap-path-prefix=$root=src"
export CARGO_ENCODED_RUSTFLAGS
cargo build --release --workspace
name=skylight-linux-$(uname -m)
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$work/$name" dist
for f in skylight skylight-hook sky; do
    built=${CARGO_TARGET_DIR:-target}/release/$f
    ! grep -qF "$HOME/" "$built" || { echo "$f still contains $HOME" >&2; exit 1; }
    cp "$built" "$work/$name/"
done
cp packaging/linux/install.sh packaging/linux/uninstall.sh crates/skylight/assets/logo.svg \
    README.md LICENSE crates/skylight/assets/ui-font-license.txt crates/skylight/assets/khmer-font-license.txt "$work/$name/"
cp -r packaging/linux/extension "$work/$name/"
tar -czf "dist/$name.tar.gz" --owner=0 --group=0 -C "$work" "$name"
echo "Packed $root/dist/$name.tar.gz"
