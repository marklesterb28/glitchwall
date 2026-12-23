# Contributing

Bug reports, theme ideas and pull requests are welcome. Security problems: please use the private route in
[SECURITY.md](SECURITY.md), not a public issue.

## Build and test

Needs Rust with the GNU toolchain (`windows` crate 0.58), nothing else. glitchwall is one Rust program,
`glitchwall.exe`, and its tests and dev tools are Rust too.

```
cd renderer && cargo test                          # every test: the code's own, and tests/exe, which run the built exe
cd renderer && cargo build --release               # the program: renderer/target/release/glitchwall.exe
cargo xtask zip                                    # the release zip (glitchwall.exe, wallpaper\) in dist/, with its SHA-256
cargo xtask release X.Y.Z                          # bump, changelog, zip, notes, commit and tag (pushes nothing)
cargo xtask                                        # every dev tool, with what it does
```

The `cargo xtask` tools live in [`xtask/`](xtask/src/main.rs) and run from the repo root. `tests/exe` checks the exe
the way a person or the installer uses it (commands, the feed over HTTP, install, the settings window), each on a
throwaway state folder, port and registry key. What glitchwall printed and served before it was all Rust is saved in
`tests/fixtures/*.json`, which the tests check the exe against.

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
| `renderer/src/settingshost.rs`, `corner.rs`, `tray.rs` | the settings window's feed check and placement, the hot corner, the notification-area icon |
| `renderer/src/cli.rs`, `install.rs`, `doctor.rs`, `supervise.rs` | the commands: config, install, doctor, start and stop |
| `wallpaper/looks.js` | every theme, background, font and transition, read by the page and the renderer |
| `wallpaper/index.html` | the page (`?still` renders without animation) |
| `renderer/src/bg.rs`, `scene.rs` | the backgrounds and the cards; the port's plan is [docs/native-plan.md](docs/native-plan.md) |

## Rules the looks follow

Read [docs/THEMES.md](docs/THEMES.md) first: every theme is a whole look, borrowed from real things and copied
from none, quieter than the cards, safe to stream, with fonts bundled and exactly four options per background.
A new background is written twice, as a canvas scene in the page and in `bg.rs`, and checked side by side.

## Recording the docs

`cargo xtask demo-gif` (docs/demo.gif), `cargo xtask gallery` (docs/themes.png) and `cargo xtask shots`
(docs/shots/) record the web page with made-up data in headless Edge or Chrome; they run the built exe's `demo`, so
build it first. `cargo xtask icon` draws the app icon, and `cargo xtask site` builds the GitHub Pages site.
