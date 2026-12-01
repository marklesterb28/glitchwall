# 1. One exe in a zip; Python and PyPI retire

Date: 2026-11-30. Status: accepted (Lester). Hard to reverse: users, the README and PyPI all change.

## Decision

- glitchwall ships as **one `glitchwall.exe`** (renamed from `glitchwall-render.exe`) in a **zip on GitHub releases**,
  with `WebView2Loader.dll` and the `wallpaper\` folder (page, fonts, looks) beside it. No installer, no admin rights.
  The release notes carry the zip's SHA-256. Everything in the zip is plain files, not baked into the exe.
- **PyPI stays frozen at 0.5.1.** No further PyPI releases; the README no longer mentions `uv` or `uvx`. The no-install
  demo is the website and `glitchwall.exe demo`.
- **The Python runtime code is removed** (feed, tray, corner, settings window, WebView2 wallpaper host, CLI, install).
  A git tag marks the last Python version; history is never rewritten. Parity tests become saved expected outputs.
  Dev tools in `tools/` (docs recording, site build) may stay Python.
- **Updates are manual**: download the new zip, run `glitchwall.exe install` again. glitchwall makes no network call on
  its own (no update check). `uninstall` removes everything `install` added, including its own copy.
- `.NET Framework` and pywebview leave the requirements; WebView2 stays (the settings window needs it).

## Why

One program with nothing else to install is the goal of the Rust port. A zip needs no tooling on our side beyond a
build script, and an update check would be glitchwall's first self-started network call, against its local-only promise.
Keeping the Python as a second copy would double upkeep for every change.

## Consequences

- People on `uv tool install glitchwall` must move to the zip by hand; `install` tells them how to remove the old one.
- The `renderer = web` option and the Python fallbacks go; the page stays for OBS, Wallpaper Engine and the demo.
- Releases still need Lester's explicit yes.
