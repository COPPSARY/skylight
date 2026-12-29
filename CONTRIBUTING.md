# Contributing

Bug reports, ideas and pull requests are welcome. For anything large, please open an issue
first, so nobody works on something that does not fit.

## Build and test

The README lists what you need under "Build". Then:

    cargo test --workspace --locked
    cargo build --release --workspace --locked

Both run on Windows, macOS and Linux for every pull request. If you can only try one system, say which.

Quit an installed island before you start your own build, as only one runs at a time. Like the
installed one, your build asks before connecting to new AI tools and updates entries in the
settings files of tools already connected.

## Where things are

| Folder | For |
|---|---|
| `crates/skylight` | The island |
| `crates/skylight-hook` | `skylight-hook`, which AI tools call, and the `sky` command |
| `crates/skylight-dock` | Windows only: the dock, a program of its own that the island starts and ends |
| `crates/skylight-compose` | Linux only: stands in for the part of the Windows compositor the views use |
| `crates/skylight-mac` | macOS only: the same part, and the other Windows calls the island makes, on Core Animation and AppKit |
| `crates/skylight/lang` | Embedded language files (see [docs/languages.md](docs/languages.md)) |
| `packaging` | Installing, removing, and packing a release |
| `scripts/measure.ps1` | Memory and processor use of the release build on Windows, by scene and thread |
| `scripts/measure.sh` | The same on macOS and Linux |

Shared code sits directly in `src`. What differs between the systems is in `src/windows`,
`src/linux` and `src/mac`, with the same file names in each. If you change what one of them offers
to the shared code, change the others too.

A Mac has no `windows` crate, so `crates/skylight-mac` offers the calls the island makes. That lets
the Mac build use some Windows files as they are: the window, timer and input handling, the icons
and `Canvas`. A change to those has to work on both.

## What matters here

- **Small and quiet.** It is always open, so it should use almost nothing at rest. Measure changes
  that add a timer, a thread or a dependency.
- **Private.** Never save, log or pass on prompts, replies or account tokens. Anything new that goes
  over the network needs a setting to turn it off, and a line under "Privacy" in the README.
- **Never allow for the user.** The island only approves something after a click.
- **Plain words** in the interface, the comments and the README.

The code is not formatted with `cargo fmt`. Please follow the style around your change, and do not
reformat other lines.

## Voice chat

The voice chat connection uses an app id registered for Skylight (`APP` in
`crates/skylight/src/sources/voice.rs`). It is not a secret. If you publish your own version under
another name, register your own.

## Licence

Skylight is under the [MIT License](LICENSE). By contributing you agree that your work is too.
