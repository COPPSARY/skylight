# Building

[← Back to the README](../README.md) · [Contributing](../CONTRIBUTING.md)

- [What you need](#what-you-need)
- [Build and test](#build-and-test)
- [Install your build](#install-your-build)
- [Where things are](#where-things-are)
- [Packing a release](#packing-a-release)

## What you need

| System | Tools |
|---|---|
| Windows | [Rust](https://rustup.rs) with the MSVC toolchain, and the Windows 11 SDK |
| macOS | Rust and the Xcode command line tools (`xcode-select --install`) |
| Linux | A recent Rust and a C compiler |

## Build and test

```sh
cargo build --release --workspace
cargo test --workspace --locked
```

The programs are then in `target/release`: `skylight`, `skylight-hook` and `sky`, and on
Windows also `skylight-dock`. Quit an installed island before you start your own, as only one
runs at a time.

## Install your build

| System | Run |
|---|---|
| Windows | `packaging\windows\install.ps1` |
| macOS | `packaging/macos/package.sh`, then move `dist/Skylight.app` to Applications |
| Linux | `./packaging/linux/install.sh` |

## Where things are

What differs between the systems has its own folder, with the same file names in each. All else is shared:

| Folder | For |
|---|---|
| `crates/skylight/src/windows`, `src/linux`, `src/mac` | Windows, drawing, sound, keys and start-up of the island |
| `crates/skylight-hook/src/windows`, `src/linux`, `src/mac` | How the helper programs reach the island |
| `packaging/windows`, `packaging/linux`, `packaging/macos` | Installing, removing and packing |
| `crates/skylight-dock` | Windows only: the dock, a plugin that people install from the list |
| `crates/skylight-compose` | Linux only: does the part of the Windows compositor that the island uses |
| `crates/skylight-mac` | macOS only: offers the Windows calls that the island uses, on Core Animation and AppKit |

[CONTRIBUTING.md](../CONTRIBUTING.md) says more about the crates, and what matters in a change.

## Packing a release

Each system packs its own files:

| System | Script | Makes |
|---|---|---|
| Windows | `packaging\windows\package.ps1`, with Inno Setup installed | `target\SkylightSetup.exe`, `target\skylight.zip`, and `target\skylight-dock.exe` for the list of plugins |
| macOS | `packaging/macos/package.sh universal` | `dist/skylight-macos.dmg` |
| Linux | `packaging/linux/package.sh` | `dist/skylight-linux-x86_64.tar.gz`, for systems at least as new as the one it was built on |

For a release, GitHub does all three:

1. Set the new `version` in `Cargo.toml`, and merge that.
2. Push a tag with the same number, such as `v1.2.3`. The [Downloads](../.github/workflows/downloads.yml)
   workflow builds the files and puts them in a draft release, with their checksums. Once
   [signing](signing.md) is set up, someone has to approve the Windows files twice.
3. Write what is new, try the files, and publish the draft.
4. If the dock changed, offer the new one: in [skylight-plugins](https://github.com/COPPSARY/skylight-plugins), run
   `python release.py skylight-dock v<version>` and open a pull request.

Publishing is what tells the islands. Within a day they offer the release that GitHub calls the latest, so a
pre-release reaches nobody. They need `SkylightSetup.exe`, `skylight-linux-x86_64.tar.gz`, `skylight-macos.dmg`
and `SHA256SUMS.txt` in it, under those names, and a tag such as `v1.2.3`.

Publishing also updates the [website](https://coppsary.github.io/skylight.website/) a few minutes later. Its home page shows
the first sentence of up to four points under **New**, so put what matters most first.

Publishing also starts the [Packages](../.github/workflows/packages.yml) workflow, which sends the
release to the stores. `packaging/publish.sh` fills in the version and checksums. A store is left out
until its secret is set in the repository:

| Store | Secret | Before the first time |
|---|---|---|
| Homebrew | `HOMEBREW_TAP_TOKEN`, which may write to the tap | Make the public repository `COPPSARY/homebrew-tap` |
| AUR | `AUR_SSH_KEY` | Make an AUR account and add the public half of the key |
| winget | `WINGET_TOKEN`, a classic token with `public_repo` | Its first pull request is checked by hand at `microsoft/winget-pkgs` |

To send out a release that was published before, run the workflow by hand with its tag.
