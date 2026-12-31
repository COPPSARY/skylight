# AI tools

[← Back to the README](../README.md) · [User guide](guide.md) · [Calls](calls.md)

- [Usage](#usage)
- [What a tool is doing](#what-a-tool-is-doing)
- [Answer from the island](#answer-from-the-island)
- [Connecting](#connecting)

## Usage

The bar shows how much of the 5-hour limit each tool has used, as a percentage, or as a
ring if you turn **Show usage as numbers** off. Open it for the
weekly limit and a list of sessions. When a session finishes, a preview of its
reply appears. Hover to read it all.

## What a tool is doing

Right after you send a prompt, the closed island says so for a few seconds, such as "Claude is working
on my-site". When the tool goes on to do something, it says that instead: "Claude updating Hero.tsx",
"running tests" or "searching the web". Then the bar is as it was, with the small sign that
something is working.

It does not come back for every step. In a long turn it says what the tool is at about every minute and a
half at most. With several sessions of one tool, the folder is behind it. Questions, permission requests
and other alerts go first.

It also shows while the tool's own window is in front, and over a window in the island's place. The second
follows **Alerts while hidden** in settings.

- **Show what they are doing**, under "AI tools", turns it off.
- **With the name of the file** leaves the name out: "Claude updating a file".

When it shows depends on the tool. The hooked tool, the third tool and Grok tell each step as it begins, with one more entry
in their settings, which is only there while this is on. Cursor tells each step after it runs, because
its earlier hook can only allow or deny the call. It starts a small program for each step.
The third tool waits for that program, which takes a moment; the hooked tool does not. The fourth tool
tells them through its plugin, and waits for nothing. The tool that keeps logs
needs no entry, but its log is only looked at every few seconds, so there the line can come up to eight seconds late.

## Answer from the island

- **Questions:** when a tool gives you choices, they appear as buttons. Click one, tick several
  where that is allowed, or write something else.
- **Permission:** allow or deny a command, or approve a plan. The whole text is shown, and the
  island never allows anything without your click. Each command begins at the left edge. An arrow in
  front of a line means that it goes on with the one above, and one behind it that a word was too long
  for the line. The arrows are not part of the command.
- **Replies:** open a finished session, click "Reply", write, and press Enter. Esc stops writing.
  The island then shows what you wrote, with "You:" in front, while the tool works and above its answer.

The hooked tool's terminal cannot show a message that came from outside. It says "Reply from Skylight"
instead, and the tool is asked to begin its answer by quoting what you wrote.

You can always answer in the tool itself instead. Some tools show their own prompt only after the
island lets go, which it does when you switch to that window, close the island, or wait a while.

What works depends on the tool:

| | Hooked tool | Tool that keeps logs | Third tool | Fourth tool | Cursor | Grok |
|---|---|---|---|---|---|---|
| Usage limits | Yes | Yes | No | No | No | No |
| Questions | Yes | Yes | Yes | Yes | Where it asks | Where it asks |
| Permission | Yes | Yes | Commands, if you turn it on | Where its own settings ask | Commands, if you turn it on | Commands, if you turn it on |
| Replies | For an hour | While it is open | For 20 seconds, longer once you open the reply | For an hour, while it is open | For an hour | Until the turn continues |

The third tool does not tell when it needs permission. "Approve commands here" under "AI tools" therefore
asks before every command, even those it would run by itself. It is off until you turn it on.
Cursor and Grok have the same switch, also off until you turn it on. For those two it asks before
each shell command.

The third tool counts as busy while the island waits for your reply, which is why that time is short.

The fourth tool asks only where its own permission settings say so. Without any, it runs commands and changes
files without asking, and asks mostly before it reaches outside the project. To answer for more on the island,
set those to `ask` in the tool. Its own prompt stays open too, so you can answer in either place.

Its second version can run several commands from one small program. When the island cannot tell for certain which
of them it asks about, it only says that the tool waits for you, and you answer there. A session there counts as
done once its helpers are done too.

Grok can keep a turn open for a reply from the island. After eight continuations in one turn it stops anyway.

## Connecting

When the island opens, it asks before connecting to any new tools it finds. **Connect** adds a few
entries to the settings of each tool on the card. First it saves a copy of each existing file beside
it, with `.before-skylight` at the end of its name. It keeps existing connections up to date.

For the fourth tool it changes no settings. It adds one plugin of its own, `plugins/skylight.js` in that
tool's folder under `.config`, and removes it when you turn the tool off. A file of that name which is
not Skylight's is left alone. The tool loads plugins as it starts, so restart it once after connecting.

For Cursor it adds entries to `hooks.json` in the `.cursor` folder of your home folder, and keeps any
hooks you already had. The first time, it saves a copy beside that file. Cursor reads the hooks for
your next message.

For Grok it writes one file of its own, `hooks/skylight.json` in Grok's folder. That folder is
`.grok` in your home folder, or the folder in `GROK_HOME` when that is set. The file is removed
when you turn Grok off. A file of that name which is not Skylight's is left alone. Other Grok
settings are not changed. Grok loads hooks when a session starts, so start a new session once after
connecting. Grok also reads the Claude and Cursor hook files. When Grok is connected, Skylight
leaves those borrowed calls to Grok's own file, so the same step is not shown twice. When Grok is
not connected, a borrowed Claude or Cursor hook still reports the Grok session, as Grok.

Choose **Not now** to leave those tools off. You can turn them on one at a time under **AI tools**
in settings. If you leave the card unanswered, swipe to it on the open island or wait for the
island to ask again the next time it starts. While it waits, it can still read local logs for usage
and replies without changing the tool's settings.

The tool that keeps logs runs nothing of others until you agree: type `/hooks` in it once and trust
Skylight. Its usage and replies work without that. The hooked tool's usage appears after your next
message in a terminal.

To disconnect a tool, right-click, then "AI tools", and turn it off. That removes the entries, and
it stays off. Turning it off in `settings.txt` does the same, but turning it on there does not
connect it: only the switch does, or **Connect** when the island asks at its next start.

"Show AI usage" on the same page takes usage out of the bar.

What passes between the tools and the island stays on your computer. See [Privacy](../README.md#privacy).
