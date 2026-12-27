# Calls

[← Back to the README](../README.md) · [User guide](guide.md) · [AI tools](ai-tools.md)

- [Mute, time and volume](#mute-time-and-volume)
- [Who is talking](#who-is-talking)
- [Setting up Discord](#setting-up-discord)

## Mute, time and volume

While an app uses your microphone, a small microphone sits beside the bar. Open it
for the time, the app's volume, and a mute button. Mute turns off the microphone
itself, so the calling app may still show you as unmuted. It is turned on again when
the call ends. Settings can turn this off.

## Who is talking

If your voice chat app supports it, the island can show the server's picture instead of
the microphone, and the face of whoever talks, for as long as they do. A red mark shows
that you are muted or deafened. Open it for everyone in the call, with mute and deafen.

Your first call shows a Connect button; click it, then click Authorize in the chat app. It is also
under "Calls" in settings, which says whether it is connected. It needs the chat app's desktop
version, not the one in a browser. Without it, calls look as described above.

## Setting up Discord

Discord gives apps it has not approved to their testers only. If it does not let you in, the island
shows **Set up**. That opens a guide with moving drawings of where to click, which takes a few
minutes, once, and is free. It is also under "Calls" in settings, below Discord:

1. **Make a Discord app** on the [developer site](https://discord.com/developers/applications).
2. **Copy its ID.** Come back to the settings, and it is filled in by itself.
3. **Change two settings** on the app's **OAuth2** page: turn on **Public Client** and add the
   redirect `http://127.0.0.1`, then save.
4. **Connect**, and click Authorize in Discord.

The app belongs to your account, so you should be let in as it is. If you are not, add yourself
under **App Testers** on the developer site.

On a Mac, mute turns off the microphone for every app. What the chat app tells the island is never
saved. See [Privacy](../README.md#privacy).
