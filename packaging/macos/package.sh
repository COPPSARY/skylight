#!/bin/sh
# Builds Skylight.app into dist/, and packs it for others as
# dist/skylight-macos.dmg. Needs Rust and the Xcode command line tools.
#
#   packaging/macos/package.sh             for this Mac
#   packaging/macos/package.sh universal   for Apple silicon and Intel
#
# The app is signed for this Mac only. To hand it to others, sign it with a
# Developer ID and have Apple notarize it: set SIGN to the identity's name.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"

export MACOSX_DEPLOYMENT_TARGET=13.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app="$root/dist/Skylight.app"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT

if [ "${1:-}" = universal ]; then
    targets="aarch64-apple-darwin x86_64-apple-darwin"
else
    targets=$(rustc -vV | sed -n 's/^host: //p')
fi
# Without this the programs would contain the folders of whoever built them.
sep=$(printf '\037')
CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home${sep}--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo${sep}--remap-path-prefix=$root=src"
export CARGO_ENCODED_RUSTFLAGS
for target in $targets; do
    cargo build --release --workspace --target "$target"
done

rm -rf "${app:?}"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# The hook program and `sky` sit beside the app, which looks for them there.
for name in skylight skylight-hook sky; do
    built=""
    for target in $targets; do
        built="$built $target/release/$name"
    done
    # Cargo can be told to build somewhere else.
    # shellcheck disable=SC2086
    (cd "${CARGO_TARGET_DIR:-target}" && lipo -create $built -output "$app/Contents/MacOS/$name")
done

# The icon, from the one the Windows build carries.
mkdir "$work/icon.iconset"
sips -s format png crates/skylight/assets/app.ico --out "$work/icon.png" >/dev/null
for size in 16 32 128 256 512; do
    sips -z $size $size "$work/icon.png" --out "$work/icon.iconset/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) "$work/icon.png" --out "$work/icon.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$app/Contents/Resources/Skylight.icns"
cp crates/skylight/assets/ui-font-license.txt crates/skylight/assets/khmer-font-license.txt "$app/Contents/Resources/"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key><string>com.coppsary.skylight</string>
    <key>CFBundleName</key><string>Skylight</string>
    <key>CFBundleExecutable</key><string>skylight</string>
    <key>CFBundleIconFile</key><string>Skylight</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSBluetoothAlwaysUsageDescription</key>
    <string>Skylight tells you when a Bluetooth device connects or leaves.</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" >/dev/null

sign=${SIGN:--}
# Notarizing needs the hardened runtime.
if [ "$sign" != - ]; then
    set -- --options runtime --timestamp
else
    set --
fi
for name in skylight-hook sky; do
    codesign --force --sign "$sign" "$@" "$app/Contents/MacOS/$name"
done
codesign --force --sign "$sign" "$@" "$app"
codesign --verify --strict "$app"

# A disk image that shows the app beside the folder to drag it to.
image="$root/dist/skylight-macos.dmg"
mkdir "$work/image"
ditto "$app" "$work/image/Skylight.app"
ln -s /Applications "$work/image/Applications"
# Something in the system may still be reading the files, so it gets more tries.
tries=1
until hdiutil create -volname Skylight -srcfolder "$work/image" -format UDZO -ov "$image" >/dev/null; do
    [ $tries -lt 5 ] || { echo "The disk image was not made." >&2; exit 1; }
    tries=$((tries + 1))
    sleep 5
done
hdiutil verify -quiet "$image"
if [ "$sign" != - ]; then codesign --sign "$sign" --timestamp "$image"; fi
echo "Built $app and $image ($version)"
