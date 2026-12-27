#!/bin/sh
# Installs for the current user on Linux. No root needed.
# Uses the programs beside this script, or else the ones just built.
# The island asks before connecting to a new AI tool. If you agree, it saves
# a copy of the tool's settings file before adding entries to it.
# Opens at sign-in, unless that was turned off in the island or with --no-startup.
# On GNOME it also adds a small extension, which tells the island where windows
# are and what is behind it. --no-extension leaves that out.
set -eu
startup=yes launch=yes extension=yes
for a in "$@"; do
    case $a in
        --no-startup) startup=no ;;
        --no-launch) launch=no ;;
        --no-extension) extension=no ;;
        *) echo "Usage: install.sh [--no-startup] [--no-launch] [--no-extension]" >&2; exit 2 ;;
    esac
done
here=$(cd "$(dirname "$0")" && pwd)
from=$here
[ -x "$from/skylight" ] || from=$here/../../target/release
for f in skylight skylight-hook sky; do
    [ -x "$from/$f" ] || { echo "$f is missing. Run: cargo build --release --workspace" >&2; exit 1; }
done
# Plasma needs no gsettings, and no extension: the island does it all itself.
case ":${XDG_CURRENT_DESKTOP:-}:" in
    *:KDE:*) tools="pw-dump pw-record wpctl" ;;
    *) tools="pw-dump pw-record wpctl gsettings" ;;
esac
for tool in $tools; do
    command -v "$tool" >/dev/null || echo "Note: $tool is not installed, so what needs it will not work."
done
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
to=$data/Skylight
autostart=$config/autostart/skylight.desktop
mkdir -p "$to" "$data/applications" "$HOME/.local/bin"
# What went wrong before the end leaves an island that was open closed.
quit=no
ended() {
    for f in skylight skylight-hook sky; do rm -f "$to/$f.new"; done
    if [ $quit = yes ] && [ $launch = yes ] && [ -x "$to/skylight" ]; then
        open
    fi
}
open() {
    # On its own, so closing this terminal does not close the island.
    systemd-run --user --quiet --collect --slice=app.slice -p KillMode=process "$to/skylight" 2>/dev/null ||
        nohup "$to/skylight" >/dev/null 2>&1 &
}
trap ended EXIT
# All of it is there before anything is replaced.
for f in skylight skylight-hook sky; do cp "$from/$f" "$to/$f.new"; done
# Ask a running island to leave, so it starts again as the new one.
"$from/skylight" --quit || true
quit=yes
sleep 1
# Replaced, not written over: an old copy may still be running.
for f in skylight skylight-hook sky; do mv -f "$to/$f.new" "$to/$f"; done
# The drawing, as many desktops cannot read the Windows icon.
icon=$here/logo.svg
[ -f "$icon" ] || icon=$here/../../crates/skylight/assets/logo.svg
cp "$icon" "$to/logo.svg"
ln -sf "$to/sky" "$HOME/.local/bin/sky"
entry() {
    printf '[Desktop Entry]\nType=Application\nName=Skylight\nComment=An island for the top of the desktop\nExec="%s"\nIcon=%s\nStartupWMClass=Skylight\nCategories=Utility;\n' "$to/skylight" "$to/logo.svg"
}
entry > "$data/applications/skylight.desktop"
settings=$config/Skylight/settings.txt
[ -f "$settings" ] || settings="$config/Dynamic Islet/settings.txt"
if [ -f "$settings" ] && grep -Eq '^[[:space:]]*start_with_windows[[:space:]]*=[[:space:]]*no' "$settings"; then
    startup=no
fi
if [ $startup = yes ]; then
    mkdir -p "$config/autostart"
    { entry; echo "X-GNOME-Autostart-enabled=true"; } > "$autostart"
else
    rm -f "$autostart"
fi
# The desktop reads new extensions when the user signs in.
id=skylight@coppsary.github.io
source=$here/extension
release=$(gnome-shell --version 2>/dev/null | sed -n 's/^GNOME Shell \([0-9]*\).*/\1/p')
again=no
if [ $extension = yes ] && [ "${release:-0}" -ge 45 ] && [ -d "$source" ] && command -v gsettings >/dev/null; then
    place=$data/gnome-shell/extensions/$id
    diff -rq "$source" "$place" >/dev/null 2>&1 || again=yes
    mkdir -p "$place"
    cp "$source/metadata.json" "$source/extension.js" "$place/"
    list=$(gsettings get org.gnome.shell enabled-extensions)
    case $list in
        *"'$id'"*) ;;
        *"'"*) gsettings set org.gnome.shell enabled-extensions "${list%]}, '$id']"; again=yes ;;
        *) gsettings set org.gnome.shell enabled-extensions "['$id']"; again=yes ;;
    esac
fi
quit=no
[ $launch = no ] || open
echo "Skylight asks before connecting to new AI tools. You can change your choice under AI tools."
echo "Installed to $to. The sky command is in ~/.local/bin."
[ $startup = no ] || echo "It opens when you sign in. Turn that off in its settings, under General."
[ $again = no ] || echo "Sign out and in once. Until then it cannot see all windows, and glass is not blurred."
