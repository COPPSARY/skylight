# Plugins

[← Back to the README](../README.md) · [User guide](guide.md) · [Windows](windows.md) · [macOS](macos.md) · [Linux](linux.md)

A plugin adds a card of its own to the island. It is a folder with a small program in any language.
Skylight runs the program now and then, reads the card it prints, and draws it in your theme.

- [Use one](#use-one)
- [The dock](#the-dock)
- [Skylight Control](#skylight-control)
- [Is it safe?](#is-it-safe)
- [Make one](#make-one)
- [plugin.json](#pluginjson)
- [Its logo](#its-logo)
- [The card](#the-card)
- [Controls](#controls)
- [Buttons](#buttons)
- [An app as its own plugin](#an-app-as-its-own-plugin)
- [Share yours](#share-yours)
- [Limits](#limits)
- [Problems](#problems)

## Use one

1. In the settings, under **Plugins**, click **Browse plugins**.
2. Click **Install** beside one. That turns it on as well. The line below its name says what it runs and what it needs,
   such as [Python](https://www.python.org), which Skylight gets by itself on Windows if it is missing. **Get it** opens the website of an app that adds itself.
3. The island opens on its card.

All plugins share one page. Swipe sideways on the open island to find it, click **Plugins** in the quick settings, or press
Ctrl+Alt+U. A click on a logo at the top shows that plugin, and so does scrolling over the logos. The page opens on the one
you used last.

- A blue dot on a logo says that something is going on there, and an orange one that there is trouble. The card then says
  what it is, with **Try again**. What it knew before stays, dimmed.
- The pin puts the logo and a short value, such as `62°`, beside the time on the closed island. Up to 3 fit, and the first one
  gives way to a fourth. It needs **Wide bar**, under **Island** in the settings.
- The gear opens the settings of the plugin.

The list has a new version when an **Update** button shows. Once you installed something from it, Skylight looks for new
versions once a day. Both this and installing them by themselves are switches below your plugins. **Remove** is in the
list, and leaves the files that the plugin wrote itself.

### By hand

Click **Open the plugins folder**, put the folder of the plugin in it, then come back to that page and turn it on.

| System | Plugins folder |
|---|---|
| Windows | `%APPDATA%\Skylight\plugins` |
| macOS | `~/Library/Application Support/Skylight/plugins` |
| Linux | `~/.config/Skylight/plugins` |

Two to start from are in [examples/plugins](../examples/plugins). Both need Python.

## The dock

**Skylight Dock** is a glass dock in the place of the taskbar, for Windows. Click **Install** beside it under **Browse
plugins**. Skylight downloads it then, and not before. The gear beside it has its settings. Turn it off or quit
Skylight, and the taskbar is back. **Remove** deletes it.

What it remembers is in `%APPDATA%\Skylight\dock`, and stays there if you remove it.
Unlike the other plugins it runs all the time. Skylight tells it the theme, the focus timer, how many tasks are left,
whether you are in a call, which AI tools are at work, and what the cards of your plugins show. What you copied and
what AI tools write is never passed on, and nobody else can listen.

## Skylight Control

[Skylight Control](https://github.com/COPPSARY/skylight-control) looks after the fans, graphics, screen, battery and
lights of a laptop, on Windows. Get it the same way, with **Install** under **Browse plugins**. It is a program of its
own, with its own license.

- Click **Open panel** on its card or press M4 or Ctrl+Shift+F12.
- Its card has the modes, the temperatures, the fans and the battery, the keyboard light and the charge limit. What your laptop
  does not have is left out.
- Skylight starts, ends and updates it. It has no icon next to the clock.
- If you have the app too, the plugin closes it and takes over its settings, as only one of them can set the fans. If
  Skylight opens when you sign in, the app does not do that any more.
- The laptop keeps the fan mode and curve you chose, also when Skylight quits or crashes.
- Without Skylight, or on its own, use the app as before.

These two are the only programs in the list. Skylight takes them from the releases on our own GitHub pages, and only if
they are exactly the files that the list names.

## Is it safe?

A plugin is a program made by someone else, and **can do all that you can**: read your files, and use the
internet. Skylight does not limit it. Read it, or trust who made it, before you turn it on.

**The ✓** means that someone from Skylight looked at this version before it came into the list. It does not mean that it
is safe, as people miss things.

- A plugin from the list has it while its files are exactly the ones that were looked at.
- An app that adds itself, such as Skylight Control, has it while its command is the one in the list. Only that was
  looked at, not the app.
- **Not checked** stands beside one that calls itself Skylight's and is not known to be.

What else to know:

- Every plugin is off until you turn it on, or click **Install**. You see the command it runs before.
- If that command changes, the plugin is off again until you agree to the new one. For a plugin you added by hand,
  Skylight does **not** notice when its files change.
- If a plugin turns out to be harmful, it is taken out of the list. Skylight then turns it off and says why, the next
  time it reads the list.
- Its card always says "Plugin" and the plugin's name at the top. One that asks for a password or for
  permission does not speak for Skylight.

## Make one

Make a folder `my-plugin` in the plugins folder, with two files. `plugin.json`:

```json
{ "name": "My plugin", "command": ["python", "main.py"], "interval": 30 }
```

And `main.py`:

```python
import json
print(json.dumps({"title": "It works", "text": "My first card"}))
```

Turn it on in the settings, and swipe to it on the open island.

## plugin.json

| Name | What | |
|---|---|---|
| `command` | The program and its arguments, as a list. It is not run through a shell | Needed |
| `name` | What it is called on its card and in the settings | The name of the folder |
| `interval` | Seconds from one run to the next, from 5 to 86400 | 60 |
| `description` | What it does, in one short line | |
| `author` | Who made it | |
| `version` | Such as `1.0` | |
| `website` | An address that starts with `https://`. The arrow in the settings opens it | |
| `settings` | What the user can set. See below | |
| `start` | An action, as of a [button](#buttons), that is done once when the plugin is turned on and each time Skylight starts | |

`description`, `author`, `version` and `website` are only shown in the settings. Unless there is a ✓, nobody checked that they are true.

The program starts in the folder of the plugin. If it has a `/` in it, such as `./run.sh`, it is looked for
there, and otherwise where your system looks for programs. On macOS that includes the folders of Homebrew.

Python is often `python` on Windows and `python3` elsewhere, so `command` can also be one list for each system:

```json
"command": {
  "windows": ["python", "main.py"],
  "macos": ["python3", "main.py"],
  "linux": ["python3", "main.py"]
}
```

On a system that is left out, the plugin cannot be turned on. The command has to fit on its line in the
settings, about 60 characters. Put more than that in a script.

## Its settings

A plugin needs no window for its settings. It lists them in `plugin.json`, and a click on the plugin in the settings
of Skylight shows them:

```json
"settings": [
  { "id": "city", "type": "text", "label": "City", "hint": "Phnom Penh" },
  { "id": "unit", "type": "choice", "label": "Unit", "options": [{ "id": "c", "label": "Celsius" }, { "id": "f", "label": "Fahrenheit" }] },
  { "id": "days", "type": "number", "label": "Days", "min": 1, "max": 7, "unit": " d", "default": 3 },
  { "id": "rain", "type": "switch", "label": "Warn of rain", "note": "An hour before", "default": true },
  { "id": "key", "type": "secret", "label": "Key" },
  { "id": "test", "type": "button", "label": "Try it" }
]
```

| `type` | What the user sees | What the program gets |
|---|---|---|
| `switch` | A switch | `true` or `false` |
| `choice` | Up to three short `options` side by side, or a list with up to 15, each a word or an `id` with a `label` | The `id` |
| `number` | A slider from `min` to `max`, with `unit` behind the number | A whole number |
| `text` | A field to type in, with `hint` in it while it is empty | The text |
| `secret` | The same for a key or a token. It is not shown again, and can be removed | The text |
| `button` | A row to click | A run with `SKYLIGHT_ACTION` set to its `id`, while the plugin is on |

Each needs an `id`, a `type` and a `label`, and no two can have the same `id` or `label`. `default` is what it begins
with, but not for a secret. There can be up to 24. All of them can also have:

| Name | What |
|---|---|
| `note` | A few words below the label |
| `group` | Starts a new group with this title, which goes on until the next one |
| `when` | Shows it only while another setting has a value: `{ "id": "unit", "is": "c" }`, or a list of values |

Older versions of Skylight leave out `group`, `when`, and the `note` of a `choice` or `number`.

Each run gets all of them as JSON in `SKYLIGHT_SETTINGS`, and a change runs the program at once:

```python
import json, os
settings = json.loads(os.environ.get("SKYLIGHT_SETTINGS", "{}"))
```

Programs that yours starts get them too, so take `SKYLIGHT_SETTINGS` out first if there is a secret in it.

If only the program knows some options, such as the microphones that are connected, its card can add them by the `id`
of the setting: `"options": { "mic": ["Headset", "Webcam"] }`. A button on the card with the `id` `settings` opens the
settings. A [control](#controls) on the card with the `id` of a setting is that setting: what is chosen there is kept too.

Skylight keeps them in `plugin-settings`, beside the plugins folder. Secrets are encrypted on Windows, and on macOS and
Linux in a file that only the user can read. Removing an installed plugin in the settings removes them too.

## Its logo

Put a `logo.png` in the folder of the plugin. It is shown in the settings and on the card. Make it square, such
as 256 by 256 pixels. Up to 1024 pixels on a side and 1 MB are read. Where it is see-through, a dark tile shows.

If the card has an `icon` as well, that sits on the corner of the logo, to tell how things are.

## The card

The program prints one JSON object and ends. All of these can be left out:

| Name | What |
|---|---|
| `title` | The large line |
| `text` | A line in colour below it |
| `lines` | Up to 2 smaller lines |
| `long` | A text of up to 4000 letters that is shown whole. A very long one scrolls |
| `icon` | `alert`, `bell`, `bolt`, `check`, `cross`, `drop`, `gauge`, `leaf`, `mic`, `note`, `pause`, `phone`, `photo`, `repeat`, `star` or `timer` |
| `color` | Such as `"#30d158"`. Dark ones are made lighter |
| `controls` | Up to 6 [controls](#controls) |
| `actions` | Up to 3 [buttons](#buttons) |
| `url` | An address of the web, opened by a click on the card |
| `badge` | A short value on the right, such as `"42%"`. It is on the closed island too, and beside the logo of a pinned one |
| `progress` | From `0` to `1`, as a bar with the percentage |
| `live` | `true` puts it on the closed island too. Use it only while something is going on |
| `bar` | What the closed island says in its small form, in place of the title |
| `hidden` | `true` when there is nothing to show now |

## Controls

What the user can set and read on the card itself. They use the same words as the [settings](#its-settings):

```json
"controls": [
  { "id": "mode", "type": "choice", "label": "Mode", "options": ["Quiet", { "id": "fast", "label": "Fast" }], "value": "fast" },
  { "id": "light", "type": "number", "label": "Light", "min": 0, "max": 100, "unit": "%", "value": 40 },
  { "id": "night", "type": "switch", "label": "At night", "value": true },
  { "type": "values", "values": [{ "label": "CPU", "value": "62°", "progress": 0.6 }, { "label": "Fan", "value": "2400" }] },
  { "type": "list", "rows": [{ "id": "7", "icon": "check", "text": "Fix the menu", "note": "2 h" }] }
]
```

| `type` | What the user sees |
|---|---|
| `choice` | A switcher with 2 to 4 `options`. Without a `label` it takes the whole width |
| `number` | A slider from `min` to `max`, with `unit` behind the number |
| `switch` | A switch. It needs a `label` |
| `values` | Up to 4 small values side by side, each with a `label`, and a bar if it has `progress` from `0` to `1` |
| `list` | Up to 20 rows with an `icon`, a `text` and a `note`. One with an `id` or a `url` can be clicked |

`value` is how it is now. When one is used, it moves at once and the program runs with `SKYLIGHT_ACTION` set to its `id`, and
`SKYLIGHT_VALUE` to what was chosen: the `id` of an option, a whole number, or `true` or `false`. A slider is told when it is
let go. If the new card has another `value`, or the program fails, the control goes back.

What is wrong or too much is left out, and the rest is shown. Older versions of Skylight leave out all of them, so keep what
matters in `title` and `text`.

## Buttons

```json
"actions": [{ "id": "open", "label": "Open" }]
```

When one is clicked, the program runs at once, with the button's `id` in the environment variable
`SKYLIGHT_ACTION`. It can print a new card. If it prints nothing, it is run again without the button, to
see what changed. A ring turns on the button until then. A button with a `url` opens that address of the web instead, and the program is not run.

These are always set as well: `SKYLIGHT_PLUGIN_ID`, the name of the folder, and `SKYLIGHT_PLUGIN_DIR`, where it is.

The same is on the standard input as JSON, for programs that would rather read that: `id`, `name`, `dir`, `action`,
which is empty when nothing was clicked, and `value`.

## A plugin that runs Claude Code

Skylight shows by itself what Claude Code answers. If your plugin runs it and shows the answer, set `SKYLIGHT_ANSWERS` to
`no` for it, so that the island does not show it twice. What it asks the user still comes up there.

## An app as its own plugin

An app that is installed anyway can print its card itself. Its plugin is then a `plugin.json` and a logo, and
needs no Python:

```json
{ "name": "Skylight Control", "command": ["../../../../Local/SkylightControl/skylight-control.exe", "card"], "interval": 10 }
```

[Skylight Control](https://github.com/COPPSARY/skylight-control), a control panel for ASUS laptops, does this:

- `skylight-control card` asks the Skylight Control that runs, prints the card and ends.
- With `SKYLIGHT_ACTION` set to `set mode silent`, the same command does that and prints nothing, so Skylight asks for a new card.
- When it is not running, it prints `{"hidden": true}`, and there is no card.
- A switch in its own settings writes the `plugin.json`. The user still has to turn the plugin on in Skylight.

The card then changes along with the app, and updates come the way the app gets them. As long as the command
stays the same, the plugin stays on.

### Alerts

A card is only asked for now and then. An app that runs can also tell something at once, as a short alert on the
island. It writes one line of JSON to the pipe `\\.\pipe\skylight`, or on macOS and Linux to the socket that
`skylight-hook` uses:

```json
{ "kind": "alert", "from": "skylight-control", "about": "mode", "title": "Silent", "text": "Mode", "icon": "moon" }
```

| Name | What | |
|---|---|---|
| `from` | The folder of its plugin, which has to be turned on | Needed |
| `title` | What happened, in a word or two | Needed |
| `text` | A few more words | |
| `long` | As on a card. The alert is as high as it needs, and stays long enough to read it | |
| `about` | What it is about. The next one about the same takes its place | |
| `icon`, `color` | As on a card. Also `balance`, `battery`, `download`, `keyboard`, `mic`, `mic-off`, `moon`, `plug`, `screen` and `sun` | |
| `level` | 0 to 100, as a bar | |
| `action` | What a click does, as the `id` of a button | |

Skylight answers `shown`. With no answer the plugin is off, or Skylight is not there or too old, so the app shows it
by itself. With `power` as `about`, its `text` joins the alert of the charger. With `mode`, Skylight does not tell of the
power mode as well.

## Share yours

The list is the public repo [skylight-plugins](https://github.com/COPPSARY/skylight-plugins). To add your plugin, copy
its template, run its check and open a pull request.
[All about it](https://github.com/COPPSARY/skylight-plugins/blob/main/CONTRIBUTING.md)

There you also choose who updates it: Skylight, with an **Update** button for each version you send, or you yourself.

## Limits

- A run is stopped after 10 seconds, or 64 KB of output.
- What a run starts ends with it. Only what a button opened, such as a browser, stays.
- If it fails, it is tried again later and later, up to 10 minutes. Its card says why, and has
  **Try again**.
- Long text is cut, and characters that hide or reorder text show as □.

## Problems

The settings say below its name why a plugin failed. To see more, run its command yourself in its folder.

| It says | What to do |
|---|---|
| Could not start | The program is not installed, or not found. Restart Skylight after installing it |
| Getting Python, which it needs | Windows comes without Python. Skylight gets the small one from [python.org](https://www.python.org) once, for plugins only, and keeps it in its own folder |
| Failed with code … | The program ended with an error |
| What it printed is not a card | It has to print one JSON object and nothing else |
| Its command is too long to show here | Put the command in a script, and run that |
