# 2. The settings window is drawn natively; WebView2 leaves

Date: 2026-12-01. Status: accepted (Lester), amends 0001. Hard to reverse: the settings page and the WebView2
requirement are removed.

## Decision

- The settings window is drawn with Direct2D/DirectWrite in `glitchwall.exe`, in the design of today's page. It reads and
  changes settings only through the feed's own `/settings` API, and only on a feed that `feed_is_ours`.
- WebView2 is no longer used by anything. `WebView2Loader.dll`, the WebView2 requirement, doctor's WebView2 check and
  the `webview2-com` crates leave (this replaces 0001's "WebView2 stays").
- `wallpaper\settings.html` is removed once the native window matches it. The page `index.html` stays (OBS, Wallpaper
  Engine, the demo).
- Accepted losses: no screen-reader support, no input-method (IME) composition in the LABEL box, the BACKDROP knob shows a
  bundled screenshot instead of a live still, and the page's arrival animation and 3-D drum tilt are not carried over.

## Why

Measured 2026-12-01: the WebView2 window takes 432 MB working set / 236 MB private across 7 processes; a blank WebView2
page alone is 333 / 137 MB, so no tuning gets it near 100 MB. A native window should need 30-50 MB, and drops a DLL, a
Microsoft runtime requirement and four crates.

## Consequences

- The design is written once more (Rust, beside the page that was the reference); changes to the window are now Rust
  changes. The settings API is the one contract between window and feed.
- Memory target: peak under 100 MB. If a Direct3D device alone breaks it, the window draws in software.
