<p align="center">
  <img src="assets/logo-banner.png" alt="Fluxst" width="520">
</p>

<p align="center"><b>A lightweight, native desktop client for Fluxer, written in Rust.</b></p>


The official desktop app is React running inside Electron, which means it ships a whole
Chromium browser and uses browser-level amounts of RAM. Fluxst talks to the same Fluxer
API and gateway directly, and draws its UI with [egui](https://github.com/emilk/egui) on
OpenGL - no browser engine, no JavaScript.

The status bar shows Fluxst's live RAM use, so you can compare it with the official app
yourself.

## Features

- Sign in with email/username + password, including two-factor (authenticator app or
  backup code) and Fluxer's "approve this new location" email step
- Fluxer's login anti-bot check (ALTCHA proof-of-work) is solved automatically - nothing to click
- Or sign in by pasting a session token
- Works with fluxer.app or any self-hosted instance (uses `/.well-known/fluxer` discovery)
- Servers, categories, text channels, DMs and group DMs
- Live messages over the gateway, with auto-reconnect and session resume
- Send, reply, edit, delete and copy messages (right-click a message)
- Profile pictures and server icons (small, cached, can be turned off)
- @mentions: type `@` to pick someone; mentions of you are highlighted
- Typing indicators, unread markers, code blocks, clickable links, attachments as links,
  embed summaries
- 11 themes (Dark, Coal, Light, Midnight, Ocean, Forest, Rose, Grape, Sunset, AMOLED,
  Paper) plus your own accent colour, and account and app settings
- Colour emojis everywhere, including the message box, in your choice of style:
  Twemoji (default), FrankMoji, OpenMoji or Noto
- Hand-drawn vector icons and smooth hover/fade animations (can be turned off)
- Reactions: see them, click to add or remove yours, quick reactions on hover
- Markdown: **bold**, *italic*, __underline__, ~~strike~~, `code`, ||spoilers||,
  headings, quotes and lists
- Desktop notifications for DMs and mentions, red mention badges, unread count in the title
- Full server member list, grouped by role, with status dots, role colours and crowns
- Friends page: online, all, pending and blocked, add by tag, accept, remove and block
- Pinned messages, saved messages and an inbox for mentions, with jump-to-message
- Unread and read state shared with your other devices; mark any message unread
- Mute servers, channels and DMs for a while or for good; per-server and per-channel
  notification settings
- Type `#` to link a channel; fold categories you don't need
- Depth setting: flat like the official app, layered, or deep
- Ctrl+K quick switcher, Ctrl+F channel search, Alt+Up/Down to change channel,
  Up to edit your last message
- Date dividers, coloured names and a hover toolbar on every message
- Click an image to view it full-size inside the app
- Voice messages: record with the mic button, play them back with a waveform player
- Paste pictures (Ctrl+V) and copied files or videos straight into the message box
- Voice and video calls: join server voice channels, call DMs and groups (with ringing),
  camera, mute/deafen, speaking indicators and a video tile grid (powered by LiveKit, like Fluxer)

### Why the RAM stays low

- Native UI, only redrawn when something changes
- One background network thread (single-threaded async runtime)
- Message history is capped (300 per channel, 12 channels cached); older history is
  re-fetched on demand instead of piling up
- Profile pictures are downloaded small (64px), cached, and capped in number

### Not supported (yet)

Voice/video, reactions, notifications, server settings and moderation tools. Use the official app or web client for those.

## Download

Grab the latest version from the [Releases page](https://github.com/Scouted444/fluxst/releases/latest):

| System | File |
| --- | --- |
| Windows | `Fluxst-Setup-<version>-x64.exe` installer (Start menu + optional desktop shortcut, uninstaller), or the portable `.zip` |
| Linux | `fluxst_<version>_amd64.deb` (`sudo apt install ./fluxst_*.deb`), or the `.tar.gz` |
| macOS (Apple Silicon) | `Fluxst-<version>-macos-arm64.dmg`, drag Fluxst into Applications (first launch: right-click > Open) |

Every push to `main` builds all three in GitHub Actions and publishes them as the latest release.

## Building it yourself

```sh
cargo build --release
```

Linux needs: `libxkbcommon-dev libgl1-mesa-dev libwayland-dev libx11-dev` (and the xcb dev packages).

## Signing in with a token

If password login doesn't work for your account (for example passkey-only accounts), sign
in to the Fluxer web app, open your browser's developer tools, and copy the `Authorization`
header from any request to the API (it starts with `flx_`). Paste it into
"Sign in with a token instead". Treat this token like a password.

## Where your data goes

Fluxst only talks to the Fluxer instance you sign in to. If "Remember me" is ticked, your
session token is saved in plain text in your config folder (`fluxst/config.json` under
`%APPDATA%`, `~/.config` or `~/Library/Application Support`). Logging out deletes it.

## Disclaimer

Fluxst is an unofficial third-party client and isn't affiliated with Fluxer Platform AB.
Using third-party clients is at your own risk - check Fluxer's terms of service.

## License

MIT

## Emoji artwork credits

Emoji images are downloaded while the app runs and are not included in this repository.

- Twemoji: Twitter, Inc. and contributors, CC BY 4.0
- FrankMoji (beta): Frank Rausch, CC BY-NC-ND 4.0, shown unmodified (images via Emojipedia)
- OpenMoji: HfG Schwäbisch Gmünd and contributors, CC BY-SA 4.0
- Noto Emoji: Google, Apache License 2.0
