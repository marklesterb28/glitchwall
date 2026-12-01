<div align="center">

# ![glitchwall](https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/banner.gif)

**Your coding agent, live on your desktop.**<br>
Every command it runs types itself out on your wallpaper, then leaves the way your theme likes.

![Windows 10 / 11](https://img.shields.io/badge/Windows%2010%20%2F%2011-1a7f37?style=flat-square)
![localhost only](https://img.shields.io/badge/localhost%20only-1a7f37?style=flat-square)
![no telemetry](https://img.shields.io/badge/no%20telemetry-1a7f37?style=flat-square)
![MIT](https://img.shields.io/badge/MIT-1a7f37?style=flat-square)

![glitchwall: tool calls glitch in, type out with their output, then collapse](https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/demo.gif)

<sub>A made-up session. The Stripe key and the bearer token were masked before they ever reached the screen.</sub>

**[▶ See it running in your browser](https://marklesterb28.github.io/glitchwall/)**: the real wallpaper page, every theme, nothing to install.

**[Install](#install) · [Themes](#themes) · [Settings](#settings) · [Privacy](#privacy) · [Commands](#commands) · [FAQ](#faq)**

</div>

---

| 🔒 Private | 🪶 Light | 🎥 Stream-safe |
| --- | --- | --- |
| Secrets are masked before anything is stored. It reads your agent's logs read-only and talks to `127.0.0.1` only. [What it reads, and never does →](https://github.com/marklesterb28/glitchwall/blob/main/docs/PRIVACY.md) | About 6% of one CPU core and 117 MB, drawn by a small Rust renderer with no browser. Covered screens sleep. [The numbers →](https://github.com/marklesterb28/glitchwall/blob/main/docs/PERFORMANCE.md) | Press **P** and every card is gone at once, enforced by the feed itself. Nothing from a pause is ever replayed. |

## What you see

Your agent does a hundred things a minute in a terminal you're not watching. glitchwall puts them on your desktop,
behind your icons: every shell command, file read and edit, search, web fetch and sub-agent gets a card the moment
it runs, types itself out with its result, lingers, and leaves. A failing command's output shows in the theme's
error color.

It reads your coding agent's own session logs, so there's nothing to set up in the agent: Claude Code, and
Gemini CLI and Codex CLI once you turn them on (new on `main`, not in a release yet).

> **Live mode needs a coding agent that runs on your PC.** Claude Code comes with a paid Claude plan (Pro or
> Max) or an Anthropic API account; Gemini CLI runs on a Gemini API key from Google AI Studio (Google no longer
> lets individuals use it with just a Google account); Codex CLI comes with a ChatGPT plan or an OpenAI API key.
> Chatting on claude.ai, gemini.google.com or chatgpt.com writes no logs for glitchwall to read. glitchwall itself
> is free, and the two modes below work with no agent at all.

No agent, or not working right now? Two other modes keep it a wallpaper:

| Mode | What you see | What it reads |
| --- | --- | --- |
| `live` (default) | your agent's tool calls as they happen | your Claude Code logs, read-only; Gemini CLI's and Codex CLI's only if you turn them on |
| `ambient` | endless made-up coding sessions: a bug found and fixed, tests failing then passing, a release | nothing |
| `art` | just the background | nothing |

The corner label always says which mode is on, so a made-up session is never mistaken for a real one.

## Themes

Nineteen complete looks. Each one is colors, two fonts, a background, a texture, and its own way of bringing
cards in and taking them away. Use one as it is, or take any part from another: the colors of one, the
background of a second, the font of a third.

<table>
<tr>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/phosphor.jpg" alt="phosphor"><br><sub><b>phosphor</b> · green terminal, glyph rain</sub></td>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/drafting.jpg" alt="drafting"><br><sub><b>drafting</b> · a blueprint drawing itself</sub></td>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/neon.jpg" alt="neon"><br><sub><b>neon</b> · a rainy street at night</sub></td>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/orb.jpg" alt="orb"><br><sub><b>orb</b> · the machine in its hall</sub></td>
</tr>
<tr>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/notebook.jpg" alt="notebook"><br><sub><b>notebook</b> · ballpoint and doodles</sub></td>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/sleeve.jpg" alt="sleeve"><br><sub><b>sleeve</b> · a record turning</sub></td>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/scope.jpg" alt="scope"><br><sub><b>scope</b> · an oscilloscope beam</sub></td>
<td><img src="https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/shots/chalkboard.jpg" alt="chalkboard"><br><sub><b>chalkboard</b> · written, then wiped</sub></td>
</tr>
</table>

<sub>…and eleven more: newsprint, nightprint, fieldops, duplicator, bsod, cyanotype, oracle, matrix, amber,
synthwave and msdos. 27 backgrounds in all, each with four options of its own.
**[Every theme, background, font and transition →](https://github.com/marklesterb28/glitchwall/blob/main/docs/THEMES.md)**</sub>

**No videos, no GIFs.** Every background is a small program drawing each frame live: the rain picks where its
next glyph falls, the record works out how far it has turned. That's why no two minutes look the same, and why
any background can be recolored or slowed to a stop.

## Install

1. Download `glitchwall-<version>-windows-x64.zip` from the [latest GitHub release](https://github.com/marklesterb28/glitchwall/releases)
   and unzip it anywhere. The release notes carry the zip's SHA-256, if you'd like to check it first.
2. In that folder, run `glitchwall.exe install` (PowerShell: `.\glitchwall.exe install`).

There is no installer, no admin prompt, and nothing else to install: the zip holds `glitchwall.exe`,
`WebView2Loader.dll` and the `wallpaper` folder (the page, fonts and looks).

**A blue "Windows protected your PC" warning?** glitchwall.exe isn't code-signed (a certificate costs money every
year), and SmartScreen warns about any new, unsigned program that few people have run yet. It isn't a verdict
that something is wrong. To be sure you have the genuine file, compare the zip's SHA-256 with the one in the release
notes: in PowerShell, `Get-FileHash .\glitchwall-<version>-windows-x64.zip` prints it. If they match, choose
"More info" then "Run anyway". The code is all here to read, and it never sends anything off your PC.

| Needs | Download | Installed |
| --- | --- | --- |
| Windows 10 1803 or newer and the WebView2 runtime (Windows 11 has it). For `live` mode, a coding agent: Claude Code, Gemini CLI or Codex CLI | 3.0 MB | 7 MB, in `%USERPROFILE%\.glitchwall\bin` |

`install` checks those first. If one is missing it stops, says which, and offers to open Microsoft's download
page; glitchwall itself never downloads or installs anything. Then it copies itself into
`%USERPROFILE%\.glitchwall\bin`, so you can delete the download, starts the feed, adds a start-at-logon entry, and puts
the wallpaper behind your icons on every screen. Your own wallpaper is never changed: `glitchwall stop` or
`glitchwall uninstall` uncovers it again.

**Updating** is manual: download the new zip and run `glitchwall.exe install` from it again. glitchwall never
checks for updates and makes no network call of its own.

**Coming from the `uv` / PyPI version (0.5.x)?** Run `glitchwall.exe install` from the zip: it replaces the old
setup and tells you that the old program is still there. To remove it: `uv tool uninstall glitchwall`.
PyPI stays at 0.5.1 and gets no further releases.

**Just want to look first?** The [website](https://marklesterb28.github.io/glitchwall/) runs the real page in your
browser, or `glitchwall.exe demo --open` plays made-up calls from the unzipped folder, with nothing installed and
no logs read.

## Settings

![switching themes, then pausing: the settings window and the wallpaper change together](https://raw.githubusercontent.com/marklesterb28/glitchwall/main/docs/gifs/settings.gif)

Open **glitchwall settings** from the tray icon, the Start menu, the desktop's right-click menu, a hot corner,
or `glitchwall settings`. Everything applies to the wallpaper within a second; nothing restarts.

- **A theme drum** that previews every theme in its own colors and fonts.
- **Knobs that show what they pick:** COLORS as a swatch, FONT in its own face (with a sample line in the
  info bar), BACKDROP as a still of the background, ARRIVAL by playing its animation.
- **Four options** for whichever background is on, and six sliders: typing speed, linger, cards on screen,
  motion, glass and grain.
- **Hold** any control and the window fades almost away, so the wallpaper itself is the preview.
- **Dock it** to a screen edge and it tucks into a thin strip while idle.
- **PAUSE** sounds like a radio going off air and back. The window's clicks and squelch can be muted with
  **M**; the wallpaper itself is always silent.
- Keyboard all the way: arrows turn and slide, Backspace puts a control back to default.

The window wears the theme you picked and never scrolls. It costs about 440 MB of memory while open (the Python window it replaced took about 530) (WebView2, a copy of Edge, draws it) and nothing
once closed.

## Privacy

glitchwall shows your agent's activity on your screen, so it's built to be easy to trust and easy to check:

- **It reads one thing:** in `live` mode, your coding agents' session logs, read-only, only what's new: Claude
  Code's, and Gemini CLI's or Codex CLI's only once you turn them on. In `ambient` and `art` mode, no logs at all.
- **It masks before it stores.** 50+ key formats, anything with a secret-sounding name, passwords in URLs and
  command lines, long random-looking tokens, and your home folder, user name and email. The page never even
  receives the real text.
- **It stays on your PC.** The feed listens on `127.0.0.1` only, needs a per-install random key, and refuses
  other websites and other local servers. No telemetry, no update checks, nothing remote loaded.
- **It doesn't watch you.** Not your terminal, not your typing, not what's in other windows. It only notes where
  windows are, to stop drawing when one covers the screen, and where the mouse is, for the hot corner. A feature
  that showed your own terminal commands was built and then removed on purpose, because a wallpaper shouldn't
  look like spyware.

Redaction is a safety net, not a guarantee: when you stream or share your screen, press **P**.
**[Everything it reads, writes and refuses, and why →](https://github.com/marklesterb28/glitchwall/blob/main/docs/PRIVACY.md)**

## Commands

In this table `glitchwall` is `glitchwall.exe`: run it from the unzipped folder, or from `%USERPROFILE%\.glitchwall\bin` (add that folder to your PATH to type just `glitchwall`).

| Command | What it does |
| --- | --- |
| `glitchwall install` / `uninstall` | set everything up / remove all of it (`--mode ambient`, `--commands-only`, `--no-autostart`, `--screens primary`) |
| `glitchwall settings` | open the settings window |
| `glitchwall pause` / `resume` | stream-safe: serve nothing / back to live |
| `glitchwall start` / `stop` / `status` | the background feed |
| `glitchwall config --theme X --palette Y --rain Z --font F --transition T` | change the look, live |
| `glitchwall config --mode live\|ambient\|art` | real calls, made-up sessions, or background only |
| `glitchwall config --type-speed 1-20 --linger 2-30 --cards 1-6 --intensity 0-10 --glass 20-95 --grain 0-10` | the sliders |
| `glitchwall config --commands-only on` | show calls, never their output |
| `glitchwall themes` | list themes, backgrounds, fonts and transitions |
| `glitchwall doctor` | check everything glitchwall needs |
| `glitchwall reset` | every setting back to the default |
| `glitchwall demo --open` | made-up calls in your browser, no logs read |
| `glitchwall export DIR` | the page and its `config.js`, for OBS or Wallpaper Engine |

## FAQ

**Will it slow my PC down?** About 6% of one core (0.4% of a 16-core CPU) and 117 MB: about the CPU of a
simple web wallpaper, with less memory. Screens covered by a window, a fullscreen game or a locked PC draw nothing
(under 1% of one core in all). `--intensity 0` stills
the background entirely. [Compared with other live wallpapers →](https://github.com/marklesterb28/glitchwall/blob/main/docs/PERFORMANCE.md)

**Does it work with the free Claude plan?** Not in `live` mode. glitchwall draws the tool calls a coding agent
runs on your PC (commands, file edits, searches), and it finds them in Claude Code's local logs. The free plan
doesn't include Claude Code, and regular chat on claude.ai or in the Claude app runs nothing on your PC and keeps
the conversation on Anthropic's servers, so there's nothing to show. `ambient` and `art` modes need no Claude at
all, and `glitchwall demo --open` shows what live mode looks like.

**Does it work with other agents?** Claude Code, Gemini CLI and Codex CLI (the last two are new on `main`, not
in a release yet, and off until you turn them on: settings window → AGENTS, or `glitchwall config --gemini on` /
`--codex on`). Agents that run local models, such as OpenCode, are next. Each log reader is one small file
([`logs.rs`](https://github.com/marklesterb28/glitchwall/blob/main/renderer/src/logs.rs),
[`gemini.rs`](https://github.com/marklesterb28/glitchwall/blob/main/renderer/src/gemini.rs),
[`codex.rs`](https://github.com/marklesterb28/glitchwall/blob/main/renderer/src/codex.rs)); pull requests for other agents are welcome.

**macOS or Linux?** Not today. The renderer draws with Direct2D and sits behind the icons through the Windows
desktop, and there are no Macs or Linux PCs here to test on.

**Can I put it on stream?** Yes: `glitchwall export DIR` writes the page for an OBS browser source or
Wallpaper Engine, and `glitchwall pause` still clears it at once.

**Can I make a theme?** Themes live in [`looks.js`](https://github.com/marklesterb28/glitchwall/blob/main/wallpaper/looks.js). A new background is a
canvas scene in the page plus a Rust port; see [CONTRIBUTING.md](https://github.com/marklesterb28/glitchwall/blob/main/CONTRIBUTING.md).

## Support

glitchwall is free and always will be: no paid tier, no locked extras, no nagging. If it brightens your desk, a
[Ko-fi coffee](https://ko-fi.com/marklesterb28) is warmly appreciated and never required. A star, a bug report or
showing it to a friend helps just as much.

## Credits & license

**MIT**, see [LICENSE](https://github.com/marklesterb28/glitchwall/blob/main/LICENSE) and [SECURITY.md](https://github.com/marklesterb28/glitchwall/blob/main/SECURITY.md). Not affiliated with Anthropic, Google or OpenAI:
"Claude" and "Claude Code" are Anthropic's trademarks, "Gemini" Google's, "Codex" OpenAI's, named only to say
which logs glitchwall reads.

Every font is bundled under the SIL Open Font License 1.1: Departure Mono © Helena Zhang
([OFL.txt](https://github.com/marklesterb28/glitchwall/blob/main/wallpaper/OFL.txt)), and VT323, IBM Plex Mono, Chakra Petch, Doto, Saira Stencil One,
Instrument Serif, Courier Prime, DM Mono, Fira Code, Overpass Mono, Gelasio, Caveat, Cascadia Mono, Inconsolata
and DotGothic16 from [Google Fonts](https://github.com/google/fonts)
([licenses](https://github.com/marklesterb28/glitchwall/tree/main/wallpaper/fonts/licenses)). The first eight themes' palettes and the grain, scanline
and halftone textures are adapted from [SUB/WAVE](https://github.com/perminder-klair/subwave) by Parminder Klair
(MIT), a lovely self-hosted radio station; see [THIRD_PARTY_NOTICES.md](https://github.com/marklesterb28/glitchwall/blob/main/THIRD_PARTY_NOTICES.md). The settings
window uses Microsoft's WebView2 (through the [webview2-com](https://github.com/wravery/webview2-rs) crate, MIT).

How it was made, from the first idea to the Rust renderer: [docs/HISTORY.md](https://github.com/marklesterb28/glitchwall/blob/main/docs/HISTORY.md).

<div align="center"><sub>made for people who like watching the machine think</sub></div>
