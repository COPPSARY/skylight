# Skylight on macOS

[← Back to the README](../README.md) · [Windows](windows.md) · [Linux](linux.md) · [User guide](guide.md)

- [What it needs](#what-it-needs)
- [Install](#install)
- [Permissions](#permissions)
- [Update](#update)
- [Open at login](#open-at-login)
- [Remove](#remove)
- [What is different](#what-is-different)
- [On a Mac with a notch](#on-a-mac-with-a-notch)
- [Where things are](#where-things-are)
- [Problems](#problems)
- [Build it yourself](#build-it-yourself)

## What it needs

macOS 13 or later, on Apple silicon or Intel.

## Install

### With Homebrew

```sh
brew install --cask coppsary/tap/skylight
```

This also adds the `sky` command. Apple has not checked the app, so macOS still stops it the first
time: allow it as in step 3 below. If you already have Skylight in Applications, delete it first.

### With the disk image

1. Download [skylight-macos.dmg](https://github.com/COPPSARY/skylight/releases/latest/download/skylight-macos.dmg) and open it.
2. Drag Skylight onto Applications, and open it there.
3. Apple has not checked the app, so macOS stops it the first time. Open **System Settings**, then
   **Privacy & Security**, and click **Open Anyway**. The button is there for
   [about an hour](https://support.apple.com/guide/mac-help/mh40616/mac) after you tried to open the app.

To check the download, compare what `shasum -a 256 skylight-macos.dmg` prints with
[SHA256SUMS.txt](https://github.com/COPPSARY/skylight/releases/latest/download/SHA256SUMS.txt).

To use `sky` in a terminal, add `/Applications/Skylight.app/Contents/MacOS` to your `PATH`.

## Permissions

macOS asks before the app may see Bluetooth devices. Saying no only turns that part off.

## Update

The island tells you when there is a newer version. Click **Update**: it downloads the disk image, checks it
against the checksum of the release, puts the new app where the old one is and opens it. Your settings stay.
**Later** puts it off until the next day. Nothing is installed without your click.

You can also start it yourself, or turn the automatic check off, under **General** in the settings.

Versions up to 0.8.7 cannot do this. Quit Skylight, then install the newer version once the same way as the
first time and let it replace the old one.

An app in **Applications** is replaced where it is. One that runs from elsewhere, such as from the disk image or
your downloads, is left there, and the new version goes into **Applications**. The button opens the download page
for an app in **Applications** that you may not change, and for a program that is not in an app, such as one you
run with `cargo`. macOS may ask again for the permissions below, as Apple has not checked the app.

## Open at login

It does not at first. Turn on **Start at login** in the settings, under **General**.

## Remove

Installed with Homebrew: run this. It also takes its entries out of the AI tools' settings. Add `--zap`
to remove your settings too.

```sh
brew uninstall --cask skylight
```

Installed with the disk image:

1. Run this, which takes its entries out of the AI tools' settings and turns off starting at login:

   ```sh
   /Applications/Skylight.app/Contents/MacOS/skylight --disconnect
   ```

2. Quit it with a right-click on the island.
3. Delete the app, `~/Library/Application Support/Skylight` and, if it was updated from the island,
   `~/Library/Caches/Skylight`.

## What is different

It is built from the same code, and looks and works the same as on Windows, apart from this:

| | On macOS |
|---|---|
| Where it sits | On a Mac with a notch: below the menu bar in Island style, hanging from the camera in Notch style. At the top edge otherwise |
| Auto hide | Off at first, as app windows are nearly always under it |
| Shortcuts | Control+Option+I, M, P and H |
| Clipboard | macOS does not say when something was copied, so while the card is on, Skylight checks twice a second whether there is something new. macOS may ask whether Skylight may read what you copied from other apps |
| Shelf | It opens for a drag from another app, for which macOS asks no permission. If you turn on **Keep files that I copy too**, it checks twice a second whether there is something new, as for the clipboard |
| Settings | Click the gear, or open the app again from Finder or Spotlight |
| Notifications from other apps | Not available. macOS does not let an app read them |
| Volume for each app | Not available. The main volume and the output can be changed |
| Level bars | They move while something plays, but do not follow the sound. Listening to it would show a purple dot in the menu bar |
| Players | The one macOS names as "now playing", not a list of all of them |
| Mute in a call | Mutes the microphone for every app |
| Glass | On macOS 26 and later it is Apple's Liquid Glass, in the settings window too, where it is dark and frosted like Control Center. It has two kinds, so Blur only chooses between them (clear below 16 px, else regular), and colour strength does nothing. Outline and shine are drawn lighter, so that Apple's lit rim shows. Cut corners have no lit edge. Older macOS blurs the island as much as the sliders say, with no bent edge, and keeps the system's material behind the settings |
| Hide from screenshots | Newer screen recorders may show the island anyway |
| Memory | A click opens Activity Monitor |
| Voice chat sign-in | Kept in your keychain |
| Its own memory use | About 10 to 20 MB, and 4 MB more while there is a song to show |

Apple offers no public way to read what another app is playing. Skylight reads it through a
private system interface, with a small library run by `/usr/bin/perl`. A future macOS may
close this, and the music card would then stay empty.

To save memory, that reader runs only while something is playing sound or there is a song to
show.

## On a Mac with a notch

Choose **Settings → Island → Style → Notch** and Skylight hangs from the camera housing, with the
same cards as on Windows. At rest only the camera shows. **Notch layout** says where the closed
bar goes:

- **Below** (the default): the same bar as on Windows, moved down to sit under the camera.
- **Split:** music on the left of the camera and AI usage on the right, in the menu bar row,
  both sides the same length. It opens into one card with the player on the left and the AI
  tools on the right, and never gets narrower than the bar. A question from a tool, or news
  from one, takes the whole card. **Split bar** says how long the closed bar is:
  - **Short** (the default): the small pill spread round the camera, with the artwork and level
    bars on one side and the mark of one AI tool, with how much it has used, on the other.
  - **Long:** the song's name, and each AI tool by name.

So that it reads as one with the camera, the island is black there whatever theme is chosen:
all over while closed, and at the top while open, fading into the theme below.

The black body reaches the top of the screen, so where a bar or card is wider than the camera
it covers that part of the menu bar while it shows. Split covers more of that row, and Long
more than Short, so it can hide the ends of long menus and some status icons.

With the **Island** style, or on a screen without a notch, none of this applies.

## Where things are

| What | Where |
|---|---|
| The app, with `sky` inside | `/Applications/Skylight.app` |
| Settings | `~/Library/Application Support/Skylight/settings.txt` |

## Problems

| What you see | What to do |
|---|---|
| macOS will not open it | Use **Open Anyway**, as under [Install](#install). A Mac managed by a company or school may not offer it |
| **Open Anyway** is gone | Try to open the app again, then look once more |
| The music card stays empty | See [What is different](#what-is-different): it relies on a private interface of macOS |
| It covers menus or status icons | Choose **Below** for **Notch layout**, or **Short** for **Split bar** |
| Nothing moves | **Reduce motion** is on in macOS. Set **Animations** to **On**, under **Island** |

Something else? [Open an issue](https://github.com/COPPSARY/skylight/issues/new/choose).

## Build it yourself

You need Rust and the Xcode command line tools (`xcode-select --install`). Build the app, then move
`dist/Skylight.app` to Applications and open it:

```sh
packaging/macos/package.sh
```

`package.sh universal` builds for both Apple silicon and Intel, after
`rustup target add x86_64-apple-darwin aarch64-apple-darwin`. The app is signed for the Mac that
built it. To give it to others, set `SIGN` to a Developer ID identity and have Apple notarize the
result. More in [Building](building.md).
