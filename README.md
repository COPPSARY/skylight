<div align="center">

<img src="crates/skylight/assets/logo.svg" alt="" width="96">

# Skylight

**A lightweight, native island for the top of your Windows 11, macOS or Linux desktop.**

[![Discord](https://img.shields.io/badge/Discord-Join%20our%20community-5865F2?logo=discord&logoColor=white)](https://discord.gg/DPw3gTY59w)
[![Latest release](https://img.shields.io/github/v/release/COPPSARY/skylight?label=release)](https://github.com/COPPSARY/skylight/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![Systems](https://img.shields.io/badge/runs%20on-Windows%20%7C%20macOS%20%7C%20Linux-informational)

[Download](#download) · [Install](#install) · [Documentation](#documentation) · [Privacy](#privacy) · [Build](#build) · [Contributing](#contributing) · [Sponsor](https://github.com/sponsors/COPPSARY)

<a href="https://www.producthunt.com/products/skylight-5?embed=true&utm_source=badge-top-post-badge&utm_medium=badge&utm_campaign=badge-skylight-5"><img src="https://api.producthunt.com/widgets/embed-image/v1/top-post-badge.svg?post_id=1379889&theme=neutral&period=daily" alt="Skylight, #3 Product of the Day on Product Hunt" width="250" height="54"></a>

<img src="docs/images/desktop.jpg" alt="A desktop with the open island at the top, showing a song, its controls and the volume" width="820">

</div>

One bar shows your music with a live waveform, and your AI usage limits. It opens for the rest
when you point at it, and gets out of the way of your windows.

## Features

- **Music:** controls, synced lyrics, every player in one place, and a volume for each app.
- **AI tools:** usage limits, sessions, replies and what they are doing. Answer questions and permission requests from the island.
- **Builds and tests:** put `sky` in front of a command to see when it passes or fails.
- **Calls:** time, volume and mute while your microphone is in use, and who is talking.
- **Alerts:** battery, low memory, Caps Lock, a muted microphone, volume and brightness, the keyboard language, Bluetooth devices that move as they connect, with the battery of each earbud and the case, and notifications from the apps you pick.
- **Pull requests:** checks that pass or fail, reviews and merges of your pull requests on GitHub. Off until you [turn it on](docs/guide.md#pull-requests).
- **Focus timer:** work and break rounds, which can pause your music.
- **To-do:** a short list for today, with tasks that come back every day, and reminders at a time you choose.
- **Calendar:** the month at a glance, one click from the date on the bar. With the to-do on, the list is beside it (or on its own card, if you prefer): click a day to see and add its tasks.
- **Clipboard:** the last texts, links and pictures you copied, to copy again, pin, search or drag into another app.
- **Shelf:** drag files or links anywhere and the island opens. Drop them on it, and drag them out where you need them.
- **App launcher:** press Ctrl+Alt+K (Control+Option+K on a Mac), type a few letters and press Enter.
- **Plugins:** browse cards that others made, or [make your own](docs/plugins.md) in any language. On Windows there is also [a dock](docs/plugins.md#the-dock) in the place of the taskbar,
  and [a card for the fans, lights and battery](docs/plugins.md#skylight-control) of a laptop.
- **Your bar:** add the time, date, battery, tasks left and your own emoji or picture.
- **Your look:** sixteen themes, among them Ribbon, Angel, Christmas, a snow globe with a tree and lights, and Edgerunners, Spider-Man and
  Hunter x Hunter, each with a picture of its own. Choose a floating island or a notch, round or cut corners,
  the colour and width of the outline, and your own picture, zoomed and placed as you like.
- **A pet:** choose one of eleven pixel animals, among them a capybara, a fox and a red panda, to live on the bar. It
  dances to your music, cheers or sulks after a build, naps when nothing happens, and now and then plays a game
  that only it knows: the capybara takes a bath, the otter juggles. Off until you choose one.
- **Out of the way:** it can hide while an app window is where it sits, and comes back when that is gone.

| Shelf | Clipboard |
|:---:|:---:|
| <img src="docs/images/shelf.jpg" alt="The open island with the shelf, which holds two pictures and three files" width="400"> | <img src="docs/images/clipboard.jpg" alt="The open island with the last things that were copied: a picture, two texts and a link" width="400"> |
| **Calendar and to-do** | **A pet** |
| <img src="docs/images/calendar.jpg" alt="The open island with the month on the left and the tasks of today on the right" width="400"> | <img src="docs/images/pet.gif" alt="A fox with a flower says hello in the open island, then sits on the bar" width="400"> |

It is written in Rust and small: about 5 MB of memory at rest on Windows, and 10 to 20 MB while you use it.
macOS and Linux need [a little](docs/macos.md#what-is-different) [more](docs/linux.md#what-is-different).

## Download

| | Windows | macOS | Linux |
|---|---|---|---|
| **File** | [SkylightSetup.exe][exe] | [skylight-macos.dmg][dmg] | [skylight-linux-x86_64.tar.gz][tar] |
| **Other** | [skylight.zip][zip], with scripts | | |
| **Needs** | Windows 11 | macOS 13 or later | Ubuntu 22.04 or newer, or as new a system |
| **Processor** | Intel or AMD, 64-bit | Apple silicon or Intel | Intel or AMD, 64-bit |
| **Guide** | [Windows guide](docs/windows.md) | [macOS guide](docs/macos.md) | [Linux guide](docs/linux.md) |

[All releases](https://github.com/COPPSARY/skylight/releases) · [Checksums][sums]

## Install

### Windows

Open [SkylightSetup.exe][exe]. No administrator rights needed. Windows may warn you, because the
programs are not signed.

Not published yet: `winget install COPPSARY.Skylight`.

[Full Windows guide](docs/windows.md): scripts, updating, removing, problems

### macOS

```sh
brew install --cask coppsary/tap/skylight
```

Or open [skylight-macos.dmg][dmg], drag Skylight onto Applications and open it there. macOS stops it the
first time: allow it in System Settings, under Privacy & Security, with **Open Anyway**.

[Full macOS guide](docs/macos.md): permissions, the notch, what is different, removing, problems

### Linux

Download [skylight-linux-x86_64.tar.gz][tar], then run this where you saved it. No root needed:

```sh
tar -xzf skylight-linux-x86_64.tar.gz
./skylight-linux-x86_64/install.sh
```

On GNOME 45 or newer it also adds [a small extension](docs/linux.md#the-gnome-extension), so the island can hide
over any window, blur what is behind its glass, and bring your player to the front. Sign out and in once to load it.

On Hyprland, Sway and [other layer-shell desktops](docs/linux.md#hyprland-sway-and-other-layer-shell-desktops) it stays on top of every workspace without an extension.

Not published yet: the `skylight-bin` package for Arch Linux, on the AUR.

[Full Linux guide](docs/linux.md): what it needs, what is different, updating, removing, problems

> [!NOTE]
> Skylight asks before connecting to an AI tool for the first time. If you choose **Connect**,
> it saves a copy of the tool's settings, then adds a few entries, or a plugin of its own.
> [What it adds, and how to turn it off](docs/ai-tools.md#connecting).

## First steps

| Do this | To |
|---|---|
| Hover | Open it. Move away to close |
| Scroll sideways, or drag it, while it is open | Switch activity |
| Click the gear beside the open island | All settings |
| Right-click | Quick settings, and quit |
| Rest the pointer on the middle of the top edge | Call it back while it is hidden |
| Ctrl+Alt+I (Control+Option+I on a Mac) | Open or close it from anywhere |

The [user guide](docs/guide.md) has the rest.

<div align="center">
<img src="docs/images/settings.png" alt="The settings window with its sixteen themes" width="640">
</div>

## Documentation

| Your system | |
|---|---|
| [Windows](docs/windows.md) | Install, update, remove, files, problems |
| [macOS](docs/macos.md) | The same, and permissions, notch and differences |
| [Linux](docs/linux.md) | The same, and what it needs, its GNOME extension and differences |

| Using it | |
|---|---|
| [User guide](docs/guide.md) | Gestures, look, music, lyrics, alerts, focus timer, shortcuts, `sky` |
| [AI tools](docs/ai-tools.md) | Usage, answering from the island, connecting |
| [Plugins](docs/plugins.md) | Adding cards, and making your own |
| [Calls](docs/calls.md) | Mute and volume, who is talking, setting up Discord |

| Working on it | |
|---|---|
| [Building](docs/building.md) | Tools for each system, folders, packing a release |
| [Contributing](CONTRIBUTING.md) | How to help, and what matters here |
| [Security](SECURITY.md) | Reporting a problem privately |

## Privacy

**AI tools.** Replies of finished sessions, questions, and commands waiting for your permission, go from the
tool to the island on this PC only. What you write back goes only to the tool you answer. All of it
is kept in memory, never saved. Prompts and account tokens are never passed on. Of what a tool is doing, only the kind of step and
the name of the file are passed on, never the command, the search or the whole path. Settings can turn that or reply text off, or hide
the island from screen sharing (not on Linux).

**Voice chat.** The voice chat app tells the island who is in your channel and who is talking. This is
never saved, and the island does not hear or record the call. Pictures come from the
chat service. The sign-in is kept encrypted for your Windows account, or in your keychain on a
Mac, until you turn this off or uninstall. On Linux it is a file only you can read, not
encrypted.

While the second step of its setup guide is open, coming back to the settings window looks at the
clipboard once for an app ID, which is a long number. Anything else is ignored and never kept.

**Special keys.** To show what Caps Lock, the volume keys and the like did, Skylight only asks the system how those things are
now: on or off, how loud, which language. It does not see what you type.

**Clipboard.** Off by default. While its card is on, Skylight keeps the last 50 texts, links and pictures you copied, up to
32 MB, in memory only. They are gone when it closes or you turn the card off. What a password manager marks as
secret is not read, but not every app marks its secrets. Files are left out. Only if you turn on **Save pinned ones** are
those you pinned saved, unencrypted, in the folder `clipboard` beside the settings. Turning that off deletes them, and **Clear
everything** deletes all there is. Nothing is sent anywhere.

**Shelf.** The island notices when a drag starts, and looks once at what kind of thing is dragged. It opens for files and links, and
keeps nothing that is not dropped on it. What is on the shelf is in memory only, until Skylight closes or you turn it off: of
files only where they are, and links and texts themselves. It never moves or deletes a file. On Windows, previews of files
come from the system. On Linux and macOS, pictures are read to show them small. The start of any other file is only read when you
click its eye. Something that only another app has, such as a picture from
a browser, is saved in the temporary folder of the system. So are links and texts that you drag out together with files. The
clipboard is only looked at if you turn on **Keep files that I copy too**.

For the icon of a link, its website is asked for its start page and its icon, which may be kept at another address that the page
names. The website sees your internet address, as with any visit, but not the link. Turn that off with **Show icons of websites**.

**Files from a phone.** Off by default. While the shelf shows a code or a phone is connected, devices on your own network can reach
Skylight. That ends when you click **Stop**, when no phone comes for five minutes, or ten minutes after the phone last sent something. One
phone gets in, with the code and after you click **Allow**. Its files go straight to the folder you chose, not over the internet, but
they are **not encrypted** on the way: whoever listens in on that Wi-Fi could read them. So only use it on a network you trust. The
browser of the phone remembers the name that you give the phone.

**Glass.** The island looks at the part of the screen behind it, and so does the settings window while
it is open. That picture is blurred, kept in memory only, and replaced many times a second. On Linux its GNOME extension hands it that
picture, and gives it to no other program. On macOS it does not look at the screen.

**Chat messages.** The text of a chat message is dropped as its notification is read, and is neither shown nor saved.
The photo of who wrote comes from a file of the chat app on this PC, which the list of
notifications that Windows keeps points to. Nothing is sent anywhere.

**To-do.** Tasks are saved in a plain file on this computer and never sent anywhere.

**Plugins.** These are programs made by others, which can read your files and use the internet. None runs
until you turn it on. [What to know before you do](docs/plugins.md#is-it-safe)

**Browsing plugins.** When you open "Browse plugins", Skylight gets the public list, the logos, and what you install
from GitHub. While something from the list is installed and on, it gets the list once a day to look for new versions. Turn that off
in the settings. As with any download, GitHub sees your internet address. Nothing else is sent.
On a Windows PC without Python, a plugin that needs it makes Skylight download the small one from python.org once.

**Lyrics.** Synced lyrics send the song title, artist and length to an online lyrics
service. Turn them off in the settings, or in the Windows setup. Titles from a web
browser are not sent unless you made the browser your favourite player.

**Updates.** The island asks GitHub after it opens, and then every 4 hours, which release is the newest. The request
says nothing about you or your version. A new version is only downloaded and installed when you click
**Update**. Turn the question off with **Check for updates**, under **General** in the settings.

**GitHub pull requests.** Off by default. When turned on under **Notifications** in the settings, Skylight checks your open and
recently merged pull requests through the [GitHub CLI](https://cli.github.com/) (`gh`). Install `gh`
and sign in once with `gh auth login`; Skylight reuses that existing session and never requests,
reads, prints or stores a GitHub token. Results stay in memory, and clicking an alert opens the pull
request, review, or check run in your browser.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org). This is for the Windows downloads, and still being set up: until it is
done, they are not signed.

- Committers and reviewers: [members of COPPSARY](https://github.com/orgs/COPPSARY/people)
- Approvers: [owners of COPPSARY](https://github.com/orgs/COPPSARY/people?query=role%3Aowner)
- Privacy policy: [what Skylight sends, and how to turn it off](#privacy)

[How the downloads are signed](docs/signing.md)

## Build

You need [Rust](https://rustup.rs), and:

| Windows | macOS | Linux |
|---|---|---|
| The MSVC toolchain and the Windows 11 SDK | The Xcode command line tools | A C compiler |

```sh
git clone https://github.com/COPPSARY/skylight.git
cd skylight
cargo build --release --workspace
```

The programs are then in `target/release`. [Building](docs/building.md) tells how to install your
build, where things are, and how a release is made.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) tells how.
[Report a bug or share an idea](https://github.com/COPPSARY/skylight/issues/new/choose), but report
security problems privately, as [SECURITY.md](SECURITY.md) describes.

## Support

If Skylight is useful to you, you can [sponsor COPPSARY on GitHub](https://github.com/sponsors/COPPSARY),
which helps us keep working on it. It is optional, and a star or a good bug report helps too.

## Contributors

Thank you to everyone who has given their time to Skylight. Every fix, theme, idea and translation makes it better.

<a href="https://github.com/COPPSARY/skylight/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=COPPSARY/skylight" alt="Pictures of everyone who has contributed to Skylight">
</a>

## Star History

<a href="https://www.star-history.com/?repos=coppsary%2Fskylight&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=coppsary/skylight&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=coppsary/skylight&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=coppsary/skylight&type=date&legend=top-left" />
 </picture>
</a>

## License

[MIT](LICENSE). The fonts, Inter and Noto Sans Khmer, are under the SIL Open Font License, whose text is
beside them in `crates/skylight/assets`.

The pictures of the Edgerunners, Spider-Man and Hunter x Hunter themes, in `crates/skylight/assets/themes` and
shown in `docs/images`, are not under the MIT License. They belong to their owners.

Names and marks of other products belong to their owners. Skylight is not made or endorsed by them.

[exe]: https://github.com/COPPSARY/skylight/releases/latest/download/SkylightSetup.exe
[zip]: https://github.com/COPPSARY/skylight/releases/latest/download/skylight.zip
[dmg]: https://github.com/COPPSARY/skylight/releases/latest/download/skylight-macos.dmg
[tar]: https://github.com/COPPSARY/skylight/releases/latest/download/skylight-linux-x86_64.tar.gz
[sums]: https://github.com/COPPSARY/skylight/releases/latest/download/SHA256SUMS.txt
