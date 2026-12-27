#!/bin/sh
# Removes the app for the current user. Settings are kept unless --settings.
set -eu
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
to=$data/Skylight
if [ -x "$to/skylight" ]; then
    "$to/skylight" --quit || true
    sleep 1
    # Takes our entries out of the AI tools' settings, removes the keyboard
    # shortcuts, and ends the voice chat sign-in.
    "$to/skylight" --disconnect || true
fi
rm -f "$config/autostart/skylight.desktop" "$data/applications/skylight.desktop"
[ "$(readlink "$HOME/.local/bin/sky" || true)" != "$to/sky" ] || rm -f "$HOME/.local/bin/sky"
id=skylight@coppsary.github.io
place=$data/gnome-shell/extensions/$id
if [ -d "$place" ]; then
    rm -f "$place/metadata.json" "$place/extension.js"
    rmdir "$place" 2>/dev/null || true
    list=$(gsettings get org.gnome.shell enabled-extensions 2>/dev/null || true)
    case $list in
        *"'$id'"*) gsettings set org.gnome.shell enabled-extensions "$(echo "$list" | sed "s/, '$id'//; s/'$id', //; s/'$id'//")" ;;
    esac
fi
for f in skylight skylight-hook sky logo.svg; do rm -f "$to/$f"; done
rmdir "$to" 2>/dev/null || true
# What an update downloaded.
rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/Skylight/update"
rmdir "${XDG_CACHE_HOME:-$HOME/.cache}/Skylight" 2>/dev/null || true
if [ "${1:-}" = "--settings" ]; then
    for f in settings.txt usage.json update.txt; do rm -f "$config/Skylight/$f"; done
fi
echo Removed.
