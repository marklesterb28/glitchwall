# Contributing

Bug reports, theme ideas and pull requests are welcome. Security problems: please use the private route in
[SECURITY.md](SECURITY.md), not a public issue.

## Build and test

Needs Rust with the GNU toolchain (`windows` crate 0.58) and, for the tests and tools, Python with
[uv](https://docs.astral.sh/uv/). glitchwall itself is one Rust program, `glitchwall.exe`; Python is only for the
tests (which run the built exe) and the tools in `tools/`.

```
cd renderer && cargo test --release                # Rust tests
cd renderer && cargo build --release               # the program: renderer/target/release/glitchwall.exe
uv venv; uv pip install pytest                     # once
$env:GW_FEED_EXE = (Resolve-Path renderer\target\release\glitchwall.exe).Path; .venv\Scripts\python.exe -m pytest -q   # Python tests of the exe
python tools/build_release.py                      # the release zip (glitchwall.exe, WebView2Loader.dll, wallpaper\) in dist/, with its SHA-256
```

The Python program glitchwall used to have (feed, tray, settings window, CLI) was removed in piece 6c of
[docs/native-plan.md](docs/native-plan.md); git tag `python-last` is its last version. What it printed and served
is saved in `tests/fixtures/*.json`, which the tests check the exe against.

## How it fits together

One program, `glitchwall.exe`: a **feed** that follows the logs, masks them and serves them on `127.0.0.1`, and
a **renderer** that draws every screen behind the desktop icons with Direct2D. The same looks also run as a web page
([`index.html`](wallpaper/index.html)) for OBS, Wallpaper Engine and the demo.

| Path | Role |
| --- | --- |
| `renderer/src/logs.rs`, `gemini.rs`, `codex.rs` | follow each agent's logs, pair each call with its output |
| `renderer/src/redact.rs` | all masking |
| `renderer/src/server.rs`, `settings.rs` | the local feed, its access checks, the settings and their limits |
| `renderer/src/desk.rs`, `main.rs` | the windows behind the desktop icons, one per screen |
| `renderer/src/settingswin.rs`, `corner.rs`, `tray.rs` | the settings window (WebView2), the hot corner, the notification-area icon |
| `renderer/src/cli.rs`, `install.rs`, `doctor.rs`, `supervise.rs` | the commands: config, install, doctor, start and stop |
| `wallpaper/looks.js` | every theme, background, font and transition, read by the page and the renderer |
| `wallpaper/index.html` | the page (`?still` renders without animation) |
| `wallpaper/settings.html` | the settings window's page |
| `renderer/src/bg.rs`, `scene.rs` | the backgrounds and the cards; the port's plan is [docs/native-plan.md](docs/native-plan.md) |

## Rules the looks follow

Read [docs/THEMES.md](docs/THEMES.md) first: every theme is a whole look, borrowed from real things and copied
from none, quieter than the cards, safe to stream, with fonts bundled and exactly four options per background.
A new background is written twice, as a canvas scene in the page and in `bg.rs`, and checked side by side.

## Recording the docs

The tools in `tools/` record the web page with made-up data (`--with pillow --with websockets`):
`record_demo.py` (docs/demo.gif), `theme_gallery.py` (docs/themes.png), `screenshots.py` (docs/shots/),
`make_icon.py` (the app icon). They run the built exe's `demo`. (`showcase.py`, which recorded docs/gifs/, drove the Python feed and lives on at tag `python-last`.)
