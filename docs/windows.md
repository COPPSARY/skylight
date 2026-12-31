# Skylight on Windows

[← Back to the README](../README.md) · [macOS](macos.md) · [Linux](linux.md) · [User guide](guide.md)

- [What it needs](#what-it-needs)
- [Install](#install)
- [Update](#update)
- [Open at sign-in](#open-at-sign-in)
- [Remove](#remove)
- [Where things are](#where-things-are)
- [Problems](#problems)
- [Build it yourself](#build-it-yourself)

## What it needs

Windows 11 on a 64-bit Intel or AMD computer. No administrator rights.

## Install

### With winget (not published yet)

Skylight is not in winget yet. Once it is:

```sh
winget install COPPSARY.Skylight
```

It adds the `sky` command and opens at sign-in. Open it from the Start menu the first time.
Update it with `winget upgrade COPPSARY.Skylight`, or from the island.

### With the setup

1. Download [SkylightSetup.exe](https://github.com/COPPSARY/skylight/releases/latest/download/SkylightSetup.exe) and open it.
2. Windows may warn you, because the programs are not signed. Choose **More info**, then **Run anyway**.
   Signing them [is being set up](../README.md#code-signing-policy).
3. Read what it sends over the internet.
4. Choose whether it opens when you sign in, whether to add the `sky` command to terminals, and whether to look up
   synced lyrics online. A silent install leaves lyrics on, unless you run it with `/LYRICS=no`.

### With scripts

1. Download [skylight.zip](https://github.com/COPPSARY/skylight/releases/latest/download/skylight.zip) and unpack all of it.
2. Double-click `Install`.
3. Keep the folder: `uninstall.ps1` in it removes the island again.

To check a download, compare what `Get-FileHash SkylightSetup.exe` prints with
[SHA256SUMS.txt](https://github.com/COPPSARY/skylight/releases/latest/download/SHA256SUMS.txt).

## Update

The island tells you when there is a newer version. Click **Update**: it downloads
the setup, checks it against the checksum of the release, installs it and opens again. Your settings
stay. **Later** puts it off until the next day. Nothing is installed without your click.
A copy you run without installing it is installed by this, and the installed one opens.

You can also start it yourself, or turn the automatic check off, under **General** in the settings.

Versions up to 0.8.7 cannot do this. Install the newer version once the same way as the first time,
which also works for any later version. Your settings stay.

Skylight was called Dynamic Islet before. Installing it replaces that version and keeps your
settings. The command for builds and tests is now `sky`.

## Open at sign-in

It does, unless you turn off **Start with Windows** in the settings, under **General**. With the scripts,
`install.ps1 -NoStartup` does the same.

## Remove

- Installed with winget: run `winget uninstall COPPSARY.Skylight`, or use **Installed apps**.
- Installed with the setup: use **Installed apps** in the Windows settings.
- Installed with the scripts: run `uninstall.ps1`. Add `-Settings` to remove your settings too.

Either way, what it added to other tools' settings goes too.

## Where things are

| What | Where |
|---|---|
| Programs | `%LOCALAPPDATA%\Skylight` |
| Settings | `%APPDATA%\Skylight\settings.txt` |

## Problems

| What you see | What to do |
|---|---|
| The setup says Skylight is still open | Right-click the island, choose **Quit**, and try again |
| Windows Defender quarantines the program | The downloads are unsigned. A matching checksum does not clear the alert. Check the file, then send it to [Microsoft Security Intelligence](https://www.microsoft.com/wdsi/filesubmission) as a false positive, and [tell us](https://github.com/COPPSARY/skylight/issues) the name of the alert |
| The island is gone | It hides over app windows. Rest the pointer on the middle of the top edge, or press Ctrl+Alt+I. **Auto hide** is under **Island** in the settings |
| An update was not installed | The version you had is kept. Click **Open page**, download the setup and open it |
| `sky` is not found | Open a new terminal. In the setup, its box has to be ticked |
| Nothing moves | Animations are switched off in Windows. Set **Animations** to **On**, under **Island** |
| It is missing from screenshots | Turn off **Hide from screenshots and sharing**, under **General** |
| A shortcut does nothing | Another app may use it. **Shortcuts** in the settings says so, and changes it |
| Messages of a chat app do not show | See [Messages from a chat app](guide.md#messages-from-a-chat-app) |

Something else? [Open an issue](https://github.com/COPPSARY/skylight/issues/new/choose).

## Build it yourself

You need Rust with the MSVC toolchain, and the Windows 11 SDK. Then, in PowerShell:

```powershell
cargo build --release --workspace
packaging\windows\install.ps1
```

More in [Building](building.md).
