# Skylight on Linux

[← Back to the README](../README.md) · [Windows](windows.md) · [macOS](macos.md) · [User guide](guide.md)

- [What it needs](#what-it-needs)
- [Install](#install)
- [Update](#update)
- [Open at sign-in](#open-at-sign-in)
- [Remove](#remove)
- [The GNOME extension](#the-gnome-extension)
- [KDE Plasma](#kde-plasma)
- [What is different](#what-is-different)
- [Where things are](#where-things-are)
- [Problems](#problems)
- [Build it yourself](#build-it-yourself)

## What it needs

- A 64-bit Intel or AMD computer. For others, [build it yourself](#build-it-yourself).
- Ubuntu 22.04 or newer, or another system with glibc 2.35 or newer (`ldd --version` tells).
- An X11 session, or Wayland with XWayland. It is made for GNOME and KDE Plasma on Wayland, on GNOME best with version 45 or newer.

It was tried on Ubuntu 22.04 and 24.04, and with the KWin of Plasma 5.27. Plasma 6 should work, but has not
been tried. Other systems and desktops may work, but are not tested.

These are optional. The installer names the missing ones, and the rest works without them:

| Program | For | Package on Ubuntu |
|---|---|---|
| `pw-dump`, `pw-record` | The waveform, calls, app volumes, and saying when the volume changes, through PipeWire | `pipewire-bin` |
| `wpctl` | Volume and mute | `wireplumber` |
| `gsettings` | Keyboard shortcuts | `libglib2.0-bin` |
| `zenity` or `kdialog` | Choosing a background picture | `zenity` or `kdialog` |

## Install

### Arch Linux (not published yet)

The `skylight-bin` package is not on the AUR yet. Once it is, install it with a helper such as `yay`,
then open Skylight from your apps:

```sh
yay -S skylight-bin
```

It does not open at sign-in until you turn on **Start when you sign in** in its settings. On GNOME,
sign out and in, then run `gnome-extensions enable skylight@coppsary.github.io`. Update it with your
other packages: the island's update button only opens the download page. If you used `install.sh`
before, run `uninstall.sh` first.

Removing it with `sudo pacman -R skylight-bin` also takes its entries out of each user's AI tools.
Your settings are kept in `~/.config/Skylight`.

### Other systems

Download [skylight-linux-x86_64.tar.gz](https://github.com/COPPSARY/skylight/releases/latest/download/skylight-linux-x86_64.tar.gz),
then run this where you saved it. It installs for your user only, so no root is needed:

```sh
tar -xzf skylight-linux-x86_64.tar.gz
./skylight-linux-x86_64/install.sh
```

| Option | Does |
|---|---|
| `--no-startup` | Does not open it when you sign in |
| `--no-launch` | Does not open it now |
| `--no-extension` | Leaves out the [GNOME extension](#the-gnome-extension) |

On GNOME 45 or newer, sign out and in once after installing, so GNOME loads the extension.

To check the download first:

```sh
curl -LO https://github.com/COPPSARY/skylight/releases/latest/download/SHA256SUMS.txt
sha256sum --check --ignore-missing SHA256SUMS.txt
```

## Update

The island tells you when there is a newer version. Click **Update**: it downloads
the package, checks it against the checksum of the release, installs it and opens again. Your settings
stay, and so do your choices about opening at sign-in and the GNOME extension. **Later** puts it off until
the next day. Nothing is installed without your click.

You can also start it yourself, or turn the automatic check off, under **General** in the settings.

Versions up to 0.8.7 cannot do this. Download the newer file once and install it the same way as the first
time, which also works for any later version.

A copy that runs from elsewhere, such as from the unpacked package, is installed by **Update**, and the
installed one opens. One from a package manager, or on another kind of processor, only opens the download page.

If the update came with a new GNOME extension, that starts working after you sign out and in.

## Open at sign-in

It does, unless you turn off **Start when you sign in** in the settings, under **General**, or
install with `--no-startup`.

## Remove

```sh
./skylight-linux-x86_64/uninstall.sh
```

This also removes its GNOME extension and keyboard shortcuts, and what it added to other tools' settings. Your own
settings are kept: add `--settings` to remove them too. If you no longer have the folder, download
and unpack the file again.

## The GNOME extension

Wayland lets no program see other windows, or the screen behind it. GNOME itself can, so the installer
adds a small extension that tells the island. With it, as on Windows:

- the island hides over any app window, and comes back when that is gone
- glass blurs what is behind the island
- clicking a song title or a finished session brings its window to the front

It answers over your own message bus, draws nothing, and keeps nothing. The picture is taken only while
a glass theme is on, a quarter of its size, and stays in memory. Only the program that owns the island's
window gets it, and only of what is behind that window. Other programs of yours can ask where windows
are, and bring one to the front. You find it as Skylight in the Extensions app. It was tried on GNOME 46 and 50.

## KDE Plasma

There is nothing extra to install. When it starts, the island loads a small script into KWin, which tells
it where windows are, and takes it out again when it quits. So the island hides over any app window, and a
click brings a window to the front. Shortcuts are set in KDE's own list of global shortcuts, under
**Skylight**, and work while the island runs. Change them in the settings of the island, not there.

Glass is clear rather than blurred. `gsettings` is not needed.

## Hyprland, Sway and other layer-shell desktops

Where the desktop has the layer-shell protocol, as Hyprland, Sway, niri, River and labwc do, the island is a surface of
its own on top of every workspace. KDE Plasma has it too, but keeps the window described above.

On Hyprland, shortcuts and bringing a window to the front work without setting anything up. A shortcut that your own
binds already use is left to them.

With the Caelestia shell, the island can follow its colours. Add this line to
`~/.config/Skylight/settings.txt` and start Skylight again. It replaces the theme you chose each time the colours change:

```
follow_caelestia = yes
```

## What is different

It looks and works the same as on Windows, but the desktop keeps some things from it:

| | On Linux |
|---|---|
| Auto hide | Outside KDE Plasma and Hyprland, without the [extension](#the-gnome-extension), so on other desktops and before GNOME 45, it only hides by itself over X apps. To keep it out of the way everywhere, choose **Always** for **Auto hide**, under **Island** |
| Glass | Clear instead of blurred on KDE Plasma, and elsewhere without the extension |
| Screenshots | It cannot be left out of screenshots and screen sharing |
| Shortcuts | Added to the custom shortcuts of GNOME, the global shortcuts of KDE Plasma, or the binds of a running Hyprland |
| Clipboard | It hears of copies through X11. On Wayland, the desktop passes on what other apps copy, and some may only do so while an X11 window is in use |
| Shelf | On Wayland, some desktops may only tell the island of a drag once it is above it. Then drag onto the closed island, and it opens. Sway 1.10 carries no drag from an app that runs through XWayland to a Wayland surface, the island included |
| Chat messages | No photo, and the desktop decides whether it shows a pop-up |
| Voice chat sign-in | Kept in a file only you can read, but not encrypted |
| Its own memory use | About 15 to 25 MB |

## Where things are

| What | Where |
|---|---|
| Programs | `~/.local/share/Skylight` |
| The `sky` command | `~/.local/bin/sky` |
| Entry in the app list | `~/.local/share/applications/skylight.desktop` |
| Opening at sign-in | `~/.config/autostart/skylight.desktop` |
| Settings | `~/.config/Skylight/settings.txt` |
| GNOME extension | `~/.local/share/gnome-shell/extensions/skylight@coppsary.github.io` |

`XDG_DATA_HOME` and `XDG_CONFIG_HOME` are followed if you set them.

## Problems

| What you see | What to do |
|---|---|
| `GLIBC_2.35 not found` | Your system is older than the download. [Build it yourself](#build-it-yourself) |
| The island is gone | Rest the pointer on the middle of the top edge, or press Ctrl+Alt+I. If that does not help, open Skylight from your apps |
| It covers a window, or glass is not blurred | Sign out and in, and check that Skylight is on in the Extensions app |
| An update was not installed | The version you had is kept. Click **Open page**, download the package and install it. The new version may need a newer system than yours |
| It covers the clock | Set **Auto hide** to **Always**, under **Island** |
| The waveform is flat, or volume and calls do not work | Install the programs [above](#what-it-needs). Your sound has to run through PipeWire |
| Shortcuts do nothing | They need KDE Plasma, Hyprland, or GNOME and `gsettings`. On another desktop, add a shortcut that runs `~/.local/share/Skylight/skylight --key 1`: 1 opens or closes, 2 is the next player, 3 plays or pauses, 4 opens the clipboard |
| `sky` is not found | Sign out and in again, or add `~/.local/bin` to your `PATH` |

Something else? [Open an issue](https://github.com/COPPSARY/skylight/issues/new/choose), and say which
desktop you use and whether it runs on Wayland or X11.

## Build it yourself

You need a recent [Rust](https://rustup.rs) and a C compiler (`sudo apt install build-essential` on
Ubuntu). The Rust that comes with your system may be too old.

```sh
git clone https://github.com/COPPSARY/skylight.git
cd skylight
cargo build --release --workspace
./packaging/linux/install.sh
```

`./packaging/linux/uninstall.sh` removes it again. More in [Building](building.md).
