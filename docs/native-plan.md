# Plan: a native renderer for glitchwall on Windows

Goal: glitchwall's own wallpaper windows on Windows draw with Direct2D from a small Rust program instead of WebView2.
The aim is about **5% CPU and 140 MB** in total (renderer plus the Python feed), down from about 20% and 400 MB, with the
same look.

## What a theme is today (wallpaper/index.html)

A theme is already mostly data. The `THEMES` table gives each theme:

- a palette: bg, surface, ink, muted, faint, acc, acc2, err, dim, hi, plus optional overrides;
- two fonts (from `FONTS`), grain, a texture, glow or misregistration, and card solidity;
- a transition (`THEME_ANIM`) and a background (`rain`).

Only three kinds of thing are code:

| Part | How many | What it is today | Native equivalent |
|---|---|---|---|
| Card | 1, with parameters | CSS: glass blur, edge, shadow, glow, misprint, ruled lines, oracle brackets | One Rust card drawer reading the same parameters |
| Transitions | 11 | CSS keyframes: clip inset or circle, translate, scale, skew, rotate, opacity, brightness, hue-rotate, blur, RGB split | **Data.** The same keyframes in themes.json, run by a small keyframe player |
| Overlays | 4 | grain, scan, tube, halftone, plus a flicker every 6 s | Bitmaps made once, as in the prototype |
| Backgrounds | 16 (+ sphere coming) | Canvas JavaScript, 10 to 130 lines each | **Code.** One Rust module each, on a small canvas-like layer |

So a new theme that only picks colors, fonts, texture, transition and an existing background needs no code in either
renderer. Only a **new background** is real work twice.

## The boundary already exists

The page knows nothing but `GET /feed`. That one JSON reply carries events, look, tune, sleep, paused, mode, label and
corner. A native renderer polls the same endpoint and is a drop-in replacement for the page. The Python feed, the
redaction, settings, the CLI and the sleep check stay as they are. winhost.py starts `glitchwall-render.exe` per screen
instead of a WebView2 window.

## Milestones

**M0. One theme file for both renderers** (small, worth doing anyway)
- Move `THEMES`, `FONTS`, `ANIMS` and `THEME_ANIM` out of index.html into `wallpaper/themes.json`. The page loads it,
  `themes.py` reads it (replacing the name-match test), and the native renderer reads it.
- Write the 11 transitions as keyframe data in the same file. The page turns them into CSS `@keyframes` at load, so
  there is one definition.

  *Done 2026-11-22 as `wallpaper/looks.js`.* The page loads it as a script, so exported folders opened from disk still
  work; themes.py and Rust read the JSON after `window.LOOKS =`. Applied looks are verified identical for all 361
  theme/palette pairs, every transition, font and background. **The keyframes are not data yet**; that moves to M1,
  where the native keyframe player decides the format.

**M1. Renderer skeleton, opt-in** (the big one)
- D3D11, a flip-model DXGI swap chain and a Direct2D 1.1 device context in a child window of Progman behind the icons.
  1.1 is needed for the blur, shadow (glow) and hue-rotate effects. **Check this first, day one**: the prototype
  used the older HwndRenderTarget.
- Poll `/feed` every second; handle sleep, pause, art mode, label, corner and tune.
- Bundled fonts through a DirectWrite in-memory font set; no system fallbacks.
- Cards: placement (the same best-of-80 rule), typing, output under its command, linger, and the 11 transitions from
  data. Glass blur samples our own background bitmap under the card, which is cheaper than Chromium's backdrop-filter.
- Overlays, plus backgrounds `pixel` and `none`.
- **Draw only when something changed.** A still background with no typing presents nothing. record, stop, a stilled
  oracle and newsprint then cost close to zero.
- Turned on with `glitchwall config --renderer native`; WebView2 stays the default. Measure against today.

**M2. Port the backgrounds**, in three batches
1. Simple: stars, snow, static, code, grid, print, stop, testcard.
2. Drawn: draft, notebook, halftone, record, jukebox, starburst.
3. oracle, and sphere when it lands.

Each port is checked against the page side by side in `?still` mode with the same seed.

**M3. Native becomes the default on Windows.** WebView2 stays as the fallback (`--renderer web`) and as the theme lab.

**M4 (decide after M3). Port the feed to Rust** for one process and about 50 MB. The redaction is the risky part.
It would be ported with the existing tests turned into shared test vectors.

## How new themes get made afterwards

- **Palette, font, texture or transition only:** edit themes.json. Both renderers pick it up, and the native one
  reloads it live.
- **New background:** draft it in the page, where the canvas is fast to iterate, then port it to a Rust module. The
  canvas-like layer keeps that close to a line-by-line translation.

## Decisions (taken 2026-11-22)

- **Keep both renderers.** The web page stays the reference and the theme lab; each new background is ported to Rust.
- **The exe ships inside a Windows wheel**, built on the dev PC (maturin bin mode).
- **Stay on the `windows` crate 0.58** with the GNU toolchain; move to llvm-mingw only when forced.
- **Each background sets its frame rate** in themes.json, and a still frame presents nothing.
- **60 fps only while a card transition plays** (about half a second each), then back to the background's own rate.
  Never the monitor's refresh rate: on a 200 Hz screen that would cost about as much as WebView2 does now.

## The options as they were put

1. **Two renderers for good.** The page has to stay for OBS browser sources, Wallpaper Engine, macOS and Linux. So
   every new background is written twice. The other option is native-only themes, which wouldn't show on stream
   through OBS. *Recommendation:* accept two renderers and keep the web one the lab and the reference.
2. **Shipping the exe.** glitchwall installs with `uv tool` from Python. The options:
   - put the Rust exe in a Windows wheel (maturin's bin mode), built on the dev PC;
   - build it from source at install, which needs Rust on every machine.
   *Recommendation:* the wheel.
3. **Toolchain.** Today it builds with the GNU toolchain on `windows` 0.58, the last version that needs nothing
   else. Newer versions need either llvm-mingw (FOSS, about 150 MB) or Microsoft's Build Tools (not FOSS, several
   GB). *Recommendation:* stay on 0.58 until something forces a move, then llvm-mingw.
4. **Frame rate.** 30 fps everywhere today. Calm backgrounds (print, record, halftone, stop) could run at 10-15 fps,
   with change-only drawing. *Recommendation:* a per-background rate in themes.json.

## Risks

- Flip-model swap chains as a child of Progman. The prototype's blt-model target works there; flip-model has to be
  tested.
- Transition and glow fidelity. CSS filters such as hue-rotate and backdrop blur have direct Direct2D effects, but small
  differences will show side by side.
- Multi-monitor and DPI. winhost.py handles these today; the renderer gets one window per screen from it.

## M4: Rust everything (planned 2026-11-23)

Goal: one `glitchwall.exe`, no Python, no `uv tool install`. The web page stays (OBS browser source, Wallpaper
Engine, the no-install demo, the README image tools) and is served by the Rust feed exactly as today.

What is still Python: about 3,300 lines (cli 519, winhost 513, server 355, platforms 314, redact 263, settingswin 235,
settings 224, ambient 203, prereqs 185, winexe 178, claude_logs 174, demo 97, themes 41) and 1,080 lines of tests.

Pieces, in order; each one is built, tested against the Python version and committed on its own:

1. **Redaction and log following** (redact, claude_logs): a Rust library. The riskiest part, so it goes first
   with parity tests: the Python tests' inputs and outputs are dumped to JSON fixtures, and Rust must match every
   one. Medium.
2. **The feed** (server, settings, ambient, themes, demo): same HTTP API and access checks, so the renderer and the
   page don't change. Parity tests from test_server, test_settings, test_modes. Large.
3. **The desktop host** (winhost): screens, behind the icons, sleep and fullscreen checks, restarts, moved into the
   renderer's process. Medium to large.
   Split (2026-11-25), each built, checked on the real desktop and committed on its own:
   - **3a. Sleep in the renderer.** Port covered_screens, work_areas and session_hidden (winhost) so the renderer
     knows by itself which of its screens nobody can see; the feed's ?screen= answer (asleep.json) stays for the
     web page hosts. Tests: winhost's geometry cases as Rust unit tests.
     Done (2026-11-25): desk.rs work_areas, covered (EnumWindows, DWM frame, cloaked/click-through/faded windows
     skipped), session_hidden (screen saver, locked input desktop) and asleep(); main.rs looks twice a second and
     the scene sleeps when the feed or its own look says so. On the real desktop a renderer on the demo feed (which
     never says sleep) went from 0.4% of a core to 0% under a maximized window and back.
   - **3b. One process.** `glitchwall-render host`: the feed (server.rs) on threads inside the renderer's process,
     no child processes, a screen change rebuilt in place instead of a restart. run_feed starts it when the exe
     knows it (a new FEED_PROTOCOL), as 2d did, Python staying the fallback. In parts:
     - 3b-1 (done 2026-11-25): the `host` command. One process serves the feed and draws (78 MB, against 20 + 89
       for feed and renderer apart), refuses a wrong key, starts no children; `--peek` works for trying it by hand.
       The in-place rebuild on a screen change builds and closes the old windows quietly (desk::close), but is not
       yet tried with a real monitor change.
     - 3b-2: try the rebuild with a monitor plugged in or out, and a scaling change.
     - 3b-3 (done 2026-11-25): run_feed hands over to `host` when the exe says FEED_PROTOCOL 2 (feed_protocol reads
       the number; 1 still gets the 2d feed child). Python keeps only the tray and the hot corner and watches the
       child on the main thread; after 3 starts in a minute the feed and the windows come back as before. The
       run_feed test uses stand-ins for the hosting path, so no wallpaper windows open while the tests run.
   - **3c. Hot corner.** watch_corner and bring_settings_forward in Rust; it still opens the Python settings window
     until piece 5. Done 2026-11-25 (corner.rs): FEED_PROTOCOL 3, glitchwall passes `--open-settings` (its own
     command for the settings, as a JSON list) and stops watching the corner itself; if host is given up on, the
     corner comes back to Python with the feed. On the real desktop the corner brought a minimized settings window
     back to the front, without a second copy. Opening a fresh window uses the same command Python used.
   - **3d. Tray.** The notification-area icon and its menu (mode, theme, corner, masked, agents, show, pause, quit),
     writing settings.json as tray.py does. Done 2026-11-25 (tray.rs, tray_menu and Feed::tray_change in server.rs):
     FEED_PROTOCOL 4, `--glitchwall` (glitchwall's own command, + settings / stop) replaces 3c's --open-settings;
     the corner and the tray come back to Python together if host is given up on. Saves go through the feed's
     one-at-a-time lock, like the settings window's; a new theme resets its look and motion tweaks. On the real
     desktop: one tray icon, owned by host; a left click restored the minimized settings; a right click opened
     the 11-entry menu. (A settings window left open across feed restarts and outside minimize/restore went
     black; a fresh one was fine.)
4. **The CLI and install** (cli, platforms, prereqs, winexe): `glitchwall` subcommands, autostart, the desktop
   menu entry. Medium. Split (2026-11-25):
   - **4a (done 2026-11-25). Nothing in Python left running.** `glitchwall-render run` (supervise.rs, FEED_PROTOCOL
     5): notes its pid in feed.pid (so stop, status and the tray's Quit work unchanged), keeps `host` as its child,
     starts it again when it closes, and after 3 starts in a minute starts `glitchwall run` with
     GLITCHWALL_PYTHON_FEED=1 and steps aside. cli.cmd_run hands over when started in the background (start,
     autostart) and the exe knows `run`; at a terminal it stays Python. Live: run 9 MB + host 130 MB, the 33 MB
     Python feed gone; stop ends both. Autostart still goes through pythonw for a moment (4c can point it at the
     exe).
   - **4b (done 2026-11-25).** `glitchwall-render config|themes|reset|export` (cli.rs), output and saved settings
     matched to cli.py by tests/test_cli_parity.py. Not what `glitchwall` runs yet: that stays the Python entry
     point until one exe ships. Deliberate differences: config checks values through the schema (refused: exit 2;
     Python saves whatever argparse let through), on|off in any case; restarting reuses the options `run` noted in
     run-args.json; the exe attaches to the terminal it was typed in.
   - **4c (done 2026-11-25).** `glitchwall-render install|uninstall` (install.rs): the HKCU Run value, the Start
     menu shortcut (IShellLinkW instead of a PowerShell call), the desktop right-click entry and, for a standalone
     exe, a copy of itself and the wallpaper folder in <state>\bin. tests/test_install_parity.py runs both sides
     with their own GLITCHWALL_HOME, APPDATA and a throwaway HKCU key (GLITCHWALL_REG_ROOT, which platforms.py now
     honours too), so the real registry and Start menu are never touched. FEED_PROTOCOL unchanged: Python doesn't
     call it. Deliberate differences: autostart runs `glitchwall-render.exe run --which S [--glitchwall JSON]
     --wallpaper DIR` straight away (no pythonw first; no --port, so host reads the port from the settings each
     logon); glitchwall's own command comes from --glitchwall, else the Python glitchwall the exe ships in
     (`<tool>\Scripts\pythonw.exe -m glitchwall`); with neither, the Start menu and right-click entries are skipped
     (the settings window is still Python until piece 5) and the tray and corner are off. Copying happens whenever
     the exe isn't inside a Python glitchwall (Python copies only when frozen). No prerequisite check yet (4d adds
     doctor). `--no-start` (tests, packagers) stops after the files are in place. The Python `glitchwall install`
     is unchanged and still what Lester runs.
   - **4d (done 2026-11-25).** `glitchwall-render doctor [--yes]` (doctor.rs): prereqs.py's Windows build, .NET
     Framework, WebView2 version and Claude logs checks with the same lines; `install` runs the same check first
     (4c's missing piece) and stops when something required is missing. `demo` now prints to the terminal it was
     typed in, refuses a port in use as cli.cmd_demo does, and `--open` opens the page in the browser after 0.8 s
     (its port, pace, mode and look options were already wired in 2c). tests/test_doctor_parity.py compares both
     sides on this machine (read-only). Deliberate differences: no Python or pywebview lines (the exe needs
     neither); the Windows build is read from the registry (CurrentBuildNumber) rather than GetVersionEx; a windowed
     exe can't ask at the keyboard, so without --yes the download-page offers always say "skipped", as Python's do
     when no one is at the keyboard.
5. **The settings window** (settingswin): the same settings.html in WebView2, opened from Rust instead of
   pywebview. Small to medium. Planned 2026-11-25 (not started; after the weekly reset):
   - **Why:** today an open settings window is an extra ~108 MB Python process (pywebview + .NET via pythonnet).
     In Rust it is WebView2 only, and once the switch is done .NET leaves doctor's list of needs.
   - **The crate question, first.** WebView2's COM interfaces are not in the `windows` crate, so one crate must
     come from crates.io (a download: ask Lester first). Two candidates: `webview2-com` alone (just the WebView2
     bindings; we already have our own windows, message loop and DPI code in desk.rs), or `wry` (webview2-com plus
     its own window layer, more than we need). Leaning webview2-com. The risk: we stay on `windows` 0.58 with the
     GNU toolchain, so it must be a version built on windows 0.58 (newer ones need 0.59+, which needs dlltool
     and an assembler rustup doesn't ship), and its WebView2Loader must link under GNU (or ship
     WebView2Loader.dll beside the exe). Check both before writing anything else.
   - **5a. Spike.** Add the crate, build on GNU, open a plain window showing settings.html from the running feed.
     Measure memory against the Python window. If it won't build on 0.58/GNU, stop and bring the options to
     Lester (another crate version, the loader DLL, or a toolchain change).
     Done 2026-11-25 (settingswin.rs, `glitchwall-render settings`): webview2-com 0.33.0 (MIT; with
     webview2-com-sys 0.33.0, webview2-com-macros 0.8.1, thiserror 1.0.69) is the release built on windows 0.58 and
     builds on GNU unchanged. Under GNU its loader can only be linked as Microsoft's WebView2Loader.dll (165 KB,
     shipped inside webview2-com-sys), so the exe loads it with LoadLibrary when the window opens: the exe starts
     and draws without it, and `settings` says it is missing. The DLL must go beside the exe in the wheel
     (build_release.py) and in the third-party notices: part of 5b/5e. On the real desktop the window showed the
     live settings page in the current theme. Memory, the whole process tree with WebView2's helpers: Rust 7
     processes, 262 MB private (432 MB working set); the Python window 9 processes, 347 MB private (370 MB), so
     about 85 MB less, the Python + .NET share.
   - **5b. The window.** `glitchwall-render settings`: settingswin.Settings.open's rules (560x1050 logical px,
     shrunk to fit a short screen, centred on the screen under the mouse, not resizable, background #010401),
     the title "glitchwall settings" (bring_settings_forward finds it by title), the icon, its own taskbar
     button (AppUserModelID glitchwall.settings), a private profile in <state>\webview-settings, quiet_webview's
     browser arguments, one window at a time, the feed started first when it isn't running (cmd_settings).
     Done 2026-11-30: `place()` is Settings.open's arithmetic in real pixels (unit tests against the Python
     formula, several screens and scales); WM_DPICHANGED takes Windows' suggested size on another screen;
     InPrivate like pywebview's private_mode (ICoreWebView2Environment10 controller options), so the page's
     sound setting doesn't outlive the window, as before; background #010401 before the page draws. On the
     desktop (1920x1032 work area) it opened at 695,68 529x992, as the Python rule gives, with the icon and the
     live page; a second `settings` only brought it forward; with the feed stopped it started it first. A test
     run from a background shell can't take focus (Windows' foreground rule); from the corner or tray it can.
     Still for 5e: `--wallpaper` is needed when the exe isn't inside the package (target\release in the repo),
     and WebView2Loader.dll must sit beside the exe (copied by hand for this test).
   - **5c. What the page may ask.** settings.html calls window.pywebview.api.fade / keep / feedback. A small
     script injected at page load supplies that same object over WebView2's message channel, so settings.html
     doesn't change and the Python window keeps working. fade: layered-window alpha; keep: don't slide away;
     feedback: the fixed issues URL in the browser, nothing else. Navigation is locked to the feed's own origin
     and new windows are refused.
     Done 2026-11-30: `bridge()` is injected on document creation and defines the object only when
     location.origin is the feed's; messages count only from a page `allowed()` (http://127.0.0.1:PORT followed
     by / ? or #, so 47833.evil, 478330 and user@host forms fail); `call()` takes fade {to 0-1, ms 0-5000, numbers
     only}, keep {on: a real boolean}, feedback {} and refuses the rest (unit tests, deep nesting included).
     Fade steps every 16 ms on a window timer, a newer fade taking over; keep is stored for 5d. On the desktop,
     holding a slider faded the window to alpha 30 (0.12) and letting go brought it back to 255.
   - **5d. Docking.** settingswin's _dock_loop (dock at the left, right or top edge, slide away after 3 s
     leaving a 6 px strip, back on touch, drag off to undock). In our own window procedure a drag is known from
     WM_ENTERSIZEMOVE/WM_EXITSIZEMOVE, so nothing outside the window is read.
     Done 2026-11-30: `Dock::tick` is _dock_loop's body as a pure step (unit tests: left, right, top, hide after
     3 s, back on touch, held while keep, faded or hovered, undock by dragging off, no dock toward another screen
     or without a drag), run every 80 ms on a window timer; slides step on a 16 ms timer and the dock pass waits
     for them, as the Python loop's sleeps did. On the desktop a scripted title-bar drag docked it at x=-2 (the
     non-resizable frame's 2 px border), hid it to a 6 px strip after 3 s and brought it back on touch.
   - **5e. Switch over.** The hot corner, the tray's "settings" and `glitchwall settings` open the Rust window
     when the exe knows it (a FEED_PROTOCOL bump), Python's window staying the fallback. A window left open across
     a feed restart reloads its page instead of going black (the 3d note).
     Done 2026-11-30: FEED_PROTOCOL 6. The hot corner and the tray's "Open settings" (corner::open_settings) start
     the exe's own `settings` (with --wallpaper); if it exits with an error (no WebView2Loader.dll, any failure),
     glitchwall's own command opens the Python window, with GLITCHWALL_PYTHON_SETTINGS=1 so it doesn't try Rust
     again. `glitchwall settings` (cli.settings_exe / _rust_settings) does the same first: Windows, an exe that says
     protocol 6 (searched, never run) and WebView2Loader.dll beside it, else the old path (pywebview, then the
     browser). The window watches the feed's port every 300 ms and, when it was gone and answers again, calls
     Reload (not Navigate: the same address with the same #key is only a fragment jump and loads nothing; found
     the hard way). Checked with a proxy in front of a scratch feed: restarting the proxy made the window fetch
     settings.html a second time, and the page was live. `tools/build_release.py` copies Microsoft's x64
     WebView2Loader.dll (from the crate version in renderer/Cargo.lock) into the wheel and fails if it is missing;
     THIRD_PARTY_NOTICES.md names it and the four crates. tests/test_settings_window.py: the window opens titled
     "glitchwall settings" at the size Settings.open's rule gives for its screen, the page draws (PrintWindow of the
     window's client area only), the feed refuses nothing, WM_CLOSE ends it with exit 0 (throwaway home and port;
     skipped when a settings window is already open, since only one opens); plus settings_exe's rules.
     On the desktop `glitchwall settings` (Python entry, scratch home) opened the Rust window. Lester then tried
     it by hand (2026-11-30): every hot corner opens it and docking works. (The tray click, and the corner and
     the Python entry sharing open_settings's logic only by design, not by code, stay as noted.)
     Review pass 2026-11-30 (standards + spec/security), fixed before pushing: the window only trusts a feed that
     is glitchwall's own (`feed_is_ours`: every listener on the port is the process in feed.pid or one it started,
     read from Windows' TCP table; nothing is sent to find out, so the key never goes to an unidentified peer; the
     Rust feed's `host` child holds the port, which a first version missed and the desktop check caught), at
     open and before each reload; frames, downloads and permission prompts are locked too (frames stay on the
     feed's origin, downloads cancelled, permissions denied); no DevTools and no right-click menu (F12 would show
     the key in the address); WebView2Loader.dll loads by full path with its own dependencies from its folder or
     System32 only. Not changed: Python's `_settings_api_up` still sends the key in a query to whatever answers
     (pre-existing; the fallback window uses it).
     **.NET stays in doctor's list** (prereqs.py, doctor.rs): pywebview remains the fallback settings window and
     still draws the wallpaper when `renderer` isn't native, and both need .NET Framework. It can leave once the
     Python windows are removed (the end of piece 6, the one exe).
   - **Tests:** the injected script's calls and refusals as Rust unit tests; a parity test that the window
     opens with the right title and size and loads the page from the feed with the key (run on a throwaway
     GLITCHWALL_HOME and port, closed by the test); docking by a scripted drag, as the security pass did.

6. **One exe, no Python** (planned 2026-11-30; decisions in [docs/adr/0001](adr/0001-one-exe-zip-no-python.md)).
   Agreed with Lester: a zip on GitHub (`glitchwall.exe` + `WebView2Loader.dll` + `wallpaper\`, no installer); PyPI frozen
   at 0.5.1; Python runtime code removed with a git tag marking its last version; manual updates (new zip, run
   `install`, no update check); `.NET` and pywebview leave doctor, WebView2 stays. Found in the code: the Python
   `glitchwall` command is still the entry point, and the exe lacks only start, stop, status, pause and resume; the rest
   of Python is fallback (feed, tray and corner, settings window, `renderer = web`).
   Tickets, each one fresh session, in order (each built, tested, committed on its own; commits ask Lester first):
   - **6a. Lifecycle commands in Rust.** `start`, `stop`, `status`, `pause`, `resume` in the exe, matching cli.py's
     output and effects (feed.pid, run-args.json, settings.json); parity tests as in 4b. Small to medium.
     Done 2026-11-30 (cli.rs, main.rs; parity tests in tests/test_cli_parity.py, `TestLifecycleParity`, unit test
     `status_says_what_python_says`): `stop`, `pause`, `resume` print and write exactly what Python does; `status` prints the
     same lines apart from the version (Cargo's, equal to `__version__` while both read 0.5.1) and the two window lines;
     `start` prints Python's three messages (running already, port in use, up / did not come up). Deliberate differences:
     (1) `status` always says "windows native (glitchwall-render, Direct2D)": there is no WebView2 host to name, so
     `renderer = web` is not reported; (2) `start` runs `glitchwall-render run` with the options noted in run-args.json,
     else `--which <screens setting> --wallpaper <the folder given or next to the exe>`; it makes the feed key when
     there is none yet (Python's feed does that on its own), and hands the feed no console handles, so a pipe waiting on
     `start`'s output closes when `start` ends; (3) with nothing in run-args.json, Python's own-command fallback
     (`--glitchwall`) is not passed: a standalone exe has no Python to hand over to. The tests never start a real feed
     (a port in use, and a feed.pid naming a stand-in python process, cover `start`; `stop` ends that stand-in); a real
     start and stop was run by hand in a scratch GLITCHWALL_HOME on port 47899.
   - **6b. The exe is `glitchwall.exe`, and the zip.** Rename the binary (install paths, autostart value, Start menu
     and right-click entries, find-by-name code, tests); `tools/build_release.py` makes the zip and prints its SHA-256
     instead of the wheel; `install` run from an unzipped folder copies exe, DLL and `wallpaper\` into place and
     replaces an older copy. Retire pypi.yml. Medium.
     Done 2026-11-30 (install.rs `copy_package`, tools/build_release.py `build_zip`, tests/test_build_release.py,
     `test_install_from_an_unzipped_folder_replaces_an_older_copy`, unit test `copy_package_replaces_an_older_copy`):
     the exe, its Cargo package, window class, User-Agent and every message say `glitchwall` (Python fallbacks and tests
     too); `build_release.py` builds `dist\glitchwall-<version>-windows-x64.zip` (exe, DLL and `wallpaper\` at the top,
     fixed file dates, no `config.js`) and prints its size and SHA-256; `install` from an unzipped folder copies exe, DLL
     and `wallpaper\` into `<home>\bin`, retrying while a stopped feed lets go of its exe, rebuilds `wallpaper\`, and
     deletes the 0.5.x `glitchwall-render.exe`; `pypi.yml` is deleted. Deliberate differences: (1) `install` now prints
     an extra line "copied WebView2Loader.dll ..." when the DLL sits beside the exe (the Python install has no such
     step); (2) the Python wheel is no longer built (`build_release.py` makes only the zip), and Python's own
     fallback lookup of the shipped exe now looks for `bin\glitchwall.exe`, so a source checkout needs
     GLITCHWALL_RENDER_EXE until 6c removes it; (3) a running 0.5.x install keeps its old window class name until
     restarted, so `status` may show no windows for it once; `install` restarts it. README, doctor text and
     Third-party notices wording beyond the renames wait for 6d/6e.
   - **6c. Remove Python.** Tag the last Python commit (e.g. `python-last`); delete src/glitchwall/*.py, the Python
     fallbacks in supervise/corner/settingswin, `renderer = web` and the GLITCHWALL_PYTHON_* switches; move
     `wallpaper\` out of src/glitchwall; turn the parity tests into fixtures the Rust tests read; trim pyproject to
     dev tools only. Large; the one that needs the most care.
     Done 2026-11-30 (git tag `python-last` = 307cbc6, local, not pushed): `src/` is gone (feed, tray, corner, settings
     window, WebView2 host, CLI, install, prereqs, demo, and their tests); `wallpaper\` now lives at the repo root;
     `pyproject.toml` is dev tools only (name `glitchwall-dev`, no build backend, no pywebview); the Rust program has
     no Python fallback left. Tests: Rust 66 passed, Python 65 passed (from `.venv`, `GW_FEED_EXE` set). The parity tests
     became `tests/test_cli.py`, `test_doctor.py`, `test_install.py`, `test_feed.py`, `test_demo.py`, `test_host.py`;
     what the Python said is saved in `tests/fixtures/cli.json`, `feed.json` and `demo.json` (recorded from the Python
     program just before it went, minus the `renderer` setting; the fake keys in demo.json carry the U+E000 marker).
     The Python-only unit tests (logs, redact, server, modes, settings, prereqs, winhost, winexe) went with their
     modules: their Rust twins already existed (`matches_python` and friends, fed by the older fixtures, which stay).
     `tests/test_themes.py` stays, on its own: it checks looks.js against the page and the bundled fonts.
     Deliberate differences: (1) the `renderer` setting is gone: `config` no longer lists it or takes `--renderer`, and
     an old settings.json that has it is cleaned on its next save; (2) `--glitchwall JSON` (the Python command the
     corner, tray and install used), `feed --protocol`, `FEED_PROTOCOL` and `feed --asleep` are gone: `host` always has
     the hot corner and the tray icon (the tray only if its setting is on), except with `--peek`, and they open this
     exe's own `settings` and `stop`; the feed's `sleep` field is always false (the native windows know for
     themselves); (3) `run` that cannot keep `host` going (3 starts in a minute) no longer hands over to Python: it
     forgets feed.pid and ends with "host kept ending ..." in render.log; (4) `install` always copies the package
     into `<home>\bin`, points autostart, the Start menu shortcut and the right-click entry at that copy, and
     `uninstall` no longer mentions `uv tool uninstall`; (5) the wallpaper folder is found only next to the exe (a
     checkout's build still needs `--wallpaper wallpaper`); (6) `stop`, `status` and `start` still treat a process
     named `python*` in feed.pid as glitchwall's, so the new exe can stop an old `uv tool` install's feed: drop it
     with the old-install notice in 6d; (7) `tools/build_site.py` no longer builds its made-up session from Python: it
     reads `tools/site_steps.json` (the same 193 steps, already masked, made from the Python at the tag), and the
     Pages workflow's paths follow; `showcase.py` (the README GIF recorder) and the four `*_fixtures.py` recorders went
     (they drove the Python code; they live on at the tag); `record_demo.py`, `screenshots.py`, `theme_gallery.py`
     run the exe's `demo`; `fixture_text.py` carries its own list of secret shapes. Found on the way: `reset` ends by
     starting glitchwall again (as Python did), so its test now holds the port itself: before, it only passed because
     the real wallpaper's port was taken. Left for 6d/6e: README/PRIVACY/AGENTS wording about `uv`, the Python feed and
     `.NET`; doctor's .NET line; the stale `uv.lock` (git-ignored) and `.venv`'s old packages. gitleaks isn't installed
     here: the new JSON files were checked against the redactor's secret shapes instead (no unmarked match).
   - **6d. Doctor and install notices.** Drop the .NET and pywebview checks (keep Windows build, WebView2, Claude
     logs); `install` detects an old `uv tool` glitchwall and says how to remove it (never removes it). Small.
     Done 2026-12-01 (doctor.rs `old_uv_install`/`old_uv_notice`, install.rs; Rust test
     `finds_an_old_uv_install_only_when_its_folder_is_there`, `test_install_points_at_an_old_uv_install_and_leaves_it_alone`):
     doctor and the check `install` runs first list only Windows, WebView2 and (live mode) Claude Code's logs: the .NET
     Framework check and its download offer are gone. `install` looks for a `uv tool` glitchwall (UV_TOOL_DIR, else
     XDG_DATA_HOME, else %APPDATA%, `uv\tools\glitchwall`) and, if it is there, prints one line saying it is still on
     the computer and that `uv tool uninstall glitchwall` removes it; it never removes it, and `uninstall` leaves it too.
     Deliberate difference: a `python*` process in feed.pid is still taken for glitchwall's by stop/status/start, so
     the new exe can end an old install's feed; that stays until nobody has the old one. Rust 67 passed, Python 66.
   - **6e. Docs and measurements.** README install steps, commands, FAQ, download and installed sizes, third-party
     notices (pywebview and pythonnet leave), CONTRIBUTING, AGENTS.md, the site's `uvx` line, PERFORMANCE.md and the
     README numbers re-measured on the one exe. Small to medium.
     Done 2026-12-01: README (install by zip, updating, moving from the uv version, commands note, sizes 3.0 MB / 7 MB,
     no .NET or pywebview), site install section, THIRD_PARTY_NOTICES (Python libraries out), PRIVACY (the renamed Python
     copy out, `bin\` in), AGENTS.md, CONTRIBUTING, other-agents. Re-measured on the one exe (16-core, ambient, desktop
     showing, 30 s): matrix 6.0% of one core and 117 MB, phosphor 7.0% and 115 MB; asleep 0.57% and 123 MB; the settings
     window about 440 MB working set / 240 MB private (all 7 processes, the exe and 6 WebView2 ones), measured side by side with the Python window from tag python-last, which took 528 MB / 308 MB (9 processes): the Rust window is lighter, and the old 108 MB figure counted only one process. README, site and
     PERFORMANCE.md now say 6% and 117 MB. Not re-measured: orb. docs/HISTORY.md is history and was left as written.
   - **6f. Dress rehearsal.** Build the zip, install it on a clean state (scratch home, and an upgrade over the
     current uv tool install), run, update, uninstall; then, only with Lester's explicit yes, the version bump and
     GitHub release (notes with the zip's SHA-256). Small.
     Rehearsal done 2026-12-01 (everything in a scratch home, APPDATA, HKCU key and UV_TOOL_DIR; Lester's installed
     wallpaper untouched): built `glitchwall-0.5.1-windows-x64.zip` (2.86 MB, sha256 735abcc1...05fb), unzipped it (exe,
     DLL, `wallpaper`), `install` on a clean state (checks, old-uv-install notice for a simulated tool folder, autostart,
     shortcut, right-click entry, copy into `bin`, feed up, window on the screen), `status`, `config --theme`, `pause` and
     `resume`, then `install` again from the zip over the running copy (restarted on a new pid, theme kept), then
     `uninstall` (feed stopped, autostart, shortcut and menu removed, home folder deleted, the old uv folder left
     alone). Not done, waiting for Lester's yes: an upgrade over his real `uv tool` install, the version bump and
     the GitHub release (notes with the zip's SHA-256, which changes with every build).
   Order: 6a, 6b, 6c, then 6d and 6e (independent), then 6f. Issues are not on Forgejo yet (`tea` isn't installed), so
   this list is the ticket list.

7. **A native settings window** (planned 2026-12-01; decision in [docs/adr/0002](adr/0002-native-settings-window.md)).
   **Why:** measured 2026-12-01, the WebView2 settings window takes 432 MB working set / 236 MB private across 7
   processes (the old Python one 528 / 308). A blank WebView2 page alone is 333 / 137 MB, so WebView2's engine is the
   floor and under 100 MB is impossible with it. **Target: peak under 100 MB** (hoped for: 30-50 MB), measured the same
   way (working set and private bytes summed over the window's process tree). Side gains: `WebView2Loader.dll` and the
   WebView2 requirement go (doctor, install, README, THIRD_PARTY_NOTICES, build_release.py).
   **Agreed with Lester 2026-12-01:**
   - The window is drawn with Direct2D/DirectWrite (`gfx.rs`, `fonts.rs`, `looks.rs` reused), in the same design
     language as settings.html: header (name, lamps, RESET ALL, FEEDBACK, SOUND, PAUSE), the readout line, theme drum
     (each theme a swatch in its own bundled font), COLORS / BACKDROP / FONT / ARRIVAL knobs, background options, MOTION
     faders, FEED switches and LABEL, footer key legend. Fixed 560x1050 logical px like today, shrunk in proportion on a
     short screen (layout is drawn in a design space and scaled, as the page's zoom did). Fonts stay bundled.
   - **It talks to the feed over its HTTP settings API** (GET/POST `/settings?key=`), exactly as the page did, so the
     validation lives only in the feed's settings code, and only after `feed_is_ours` (nothing sent to a feed that
     isn't glitchwall's; unchanged). A tiny std::net client, no crate.
   - **Kept from piece 5, moved over unchanged:** `place`, docking, fade (peek while a control is held), one window at
     a time, title `glitchwall settings`, icon, taskbar button, hot-corner/tray/Start-menu entry points,
     reload-when-the-feed-restarts (now: just fetch again), the feed-restart watch.
   - **Drawn only when something changed** (input, a 3 s poll that differs, the caret's blink, an animation in
     progress); idle CPU 0.
   - **Dropped on purpose:** (1) the BACKDROP knob's live still from a hidden page: replaced by **one bundled
     screenshot per backdrop** (small JPEG in `wallpaper\backdrops\`, taken once in the backdrop's home theme by a
     tool, decoded with WIC only when shown). Lester's idea; trade-off: the still no longer follows the chosen
     COLORS. (2) The ARRIVAL knob's name playing the transition's keyframe: the name just shows. (3) The drum's 3-D
     tilt: neighbours slide, shrink and fade (decide at 7e if a perspective transform is cheap).
   - **Accepted limits (Lester):** no screen-reader support (UI Automation is a large job; the keyboard stays
     complete); the LABEL box is a simple hand-built editor (typing, paste, arrows, Home/End, Backspace/Delete, Enter,
     80 chars) without input-method (IME) composition.
   - **`wallpaper\settings.html` is removed** at the end (Lester: remove). It stays in the tree as the side-by-side
     reference until 7g. The feed's `/settings` API stays; only the page and its served-page tests go.
   - **Sounds:** kept (cheap): the page's synthesized clicks/clacks/squelch are made once as small PCM buffers in memory
     and played with PlaySoundW; muted state is in memory only, as before (the page's was InPrivate).
   Tickets, each a fresh session, in order; each builds, passes tests and is committed on its own (commits ask Lester):
   - **7a. Memory spike (risk first).** A bare window with `Gfx` + the font collection + one line of text, nothing else.
     Measure. If it is more than ~60 MB, switch the window to software drawing (Direct2D into a WIC bitmap, blitted with
     GDI: no D3D device) before anything else is built. Small.
     Done 2026-12-01 (`glitchwall spike-window [--soft] [--seconds N]`, spikewin.rs; temporary, 7c replaces it): a
     560x1050-logical-px window, background #010401, one line of text in bundled IBM Plex Mono, nothing else, no WebView2.
     Measured with the 6e method (one process, so no tree to sum), 6 s after opening, scratch `GLITCHWALL_HOME`, two runs each:
     | drawing | working set | peak working set | private bytes |
     |---|---|---|---|
     | `Gfx` (D3D 11 + swap chain + Direct2D 1.1) | 43.5 MB | 47.5 MB | 32-33 MB |
     | software (Direct2D into a WIC bitmap, GDI blit) | 25 MB | 27 MB | 7 MB |
     | old WebView2 window (5a/6f, for scale) | 432 MB | n/a | 236 MB |
     Both draw the text (checked by capturing the window). **Decision: `Gfx` is under the ~60 MB line, so the window keeps
     using `Gfx`; no software switch.** It already leaves 50+ MB of the 100 MB budget for the full design. Software
     drawing is the fallback if 7c-7e push it over, and it would save about 18 MB working set / 25 MB private (and the
     Direct3D device). A real window will add its backdrop JPEG and text layouts on top of these numbers.
   - **7b. Model and feed client (no pixels).** The page's state logic as plain Rust with unit tests: the HTTP client,
     `set` (debounced 220 ms flush, a new theme drops the tweaks the old one owned), `differs`, the groups and their
     DEFAULT keys, RESET ALL's two presses and restart wait, the 3 s follow, the help/readout text (`optName`,
     `optText`, `say`'s rules). Parity: the same inputs the page's JavaScript gets, from saved cases. Medium.
     Done 2026-12-01 (`renderer/src/settingsmodel.rs`, not wired to any window yet; the WebView2 window is untouched).
     Time is passed in (`now_ms`) and the feed sits behind a small `Api` trait, so every timing rule is tested without
     sleeping: the 220 ms debounced flush, RESET ALL's arm (4 s) and restart wait, the 3 s follow (skipped while a
     change is pending or a reset runs). `FeedClient` is a std-only HTTP client for `127.0.0.1` that checks the
     feed's answer is ours (caller-supplied check) and turns errors into the page's own words. Parity: 
     `tools/gen_settings_model_cases.js` loads the page's real JavaScript out of `settings.html` in Node (browser parts
     stubbed) and saves what it answers to `tests/fixtures/settings_model.json` (names and texts, help for every key
     in each state, 37 scripted `set` cases, 56 group resets, 45 background-option cases); the Rust tests compare with
     the same inputs. `tests/fixtures/settings_reply.json` is a real `/settings` reply. Rerun the script if the page's
     logic or `looks.js` changes. Also tested: hostile answers (deep nesting, huge or wrong-typed values) don't panic.
     One thing carried over on purpose: like the page, the option names are remembered from every background
     drawn so far, so help for an old background's option key still reads. gitleaks isn't installed here; the new
     files were grepped for key patterns instead (none).
   - **7c. The look and the frame.** `wear()` (palette, the contrast rule, orb and light themes), scale-to-fit, header,
     readout, footer; `settings --shot FILE` draws one frame to a PNG with no window (for side-by-side checks and the
     test). Medium.
     Done 2026-12-02 (`renderer/src/settingsface.rs`; the WebView2 window is still the default `settings`, until 7g).
     `wear(looks, theme)` is the page's wear() (palette, the 3:1 contrast rule for dim labels, orb's red-on-black,
     light themes with solid paper panels and no glow); `draw()` paints header, readout (with the help font a
     setting names) and footer, scaled to fit the height like the page's fit(); every font from the bundled
     collection. Drawing is the software path (Direct2D into a WIC bitmap, GDI blit; no D3D device), so the 7a
     fallback is already taken. `settings --shot FILE [--theme N] [--loaded] [--width/--height/--scale]` writes a PNG with no window;
     `settings --native [--seconds N]` shows the same frame in a window (temporary entry point; 7d-7g build on it).
     `spikewin.rs` and `spike-window` are gone. Side by side with headless-Edge shots of the page (560x1050):
     header, readout and footer average colours within ~2 of 255 for phosphor and orb (`tests/test_settings_face.py`
     keeps those numbers, no Edge needed; plus a light theme check and the size options). Known small gaps: the title
     reads a little wider than the page's; the unloaded model still says "undefined" after ON AIR until 7e connects the feed.
     Memory, native window (`settings --native --loaded --theme orb`, 8 s after opening): **31.2 MB working set,
     13.3 MB private** (old WebView2 window 432 MB; 7a software spike 25 MB with one line of text). The controls and the
     backdrop stills in 7d will add to this.
   - **7d. The controls.** Drum, knobs (+ palette/font swatches, backdrop stills), faders, switches, buttons; mouse,
     wheel, keyboard and focus rings; double-click or Backspace back to default; the readout following hover/focus;
     hold-to-peek. Large.
     **Done 2026-12-02** (`renderer/src/settingsctl.rs`, wired in `settingsface.rs`): all of the above, talking to the live feed
     (`settings --native` starts it itself). Region brightness matches the page within ~2 for knobs, pixel options, faders and
     feed in phosphor and orb (`tests/test_settings_controls.py`); the drum band is matched by dimming its side items.
     Working set with a live feed: **35.8 MB, 18.4 MB private** (7c 31.2/13.3; old WebView2 window 432 MB).
     Known gaps: feed calls block the UI thread (2 s connect, 5 s read/write); backdrop stills are a dark placeholder strip
     (real stills are a follow-up); drum animation, glow and the label editor are 7e; sound is 7f.
   - **7e. The label box, glow and polish.** Hand-built editor, caret blink, the text glow and scanlines, drum
     animation (220 ms), reduced-motion respected. Medium.
     **Done 2026-12-02** (`settingsctl.rs`, `settingsface.rs`): the label box is a hand-built editor (typing, paste with
     Ctrl+V, arrows, Home/End, Backspace/Delete, Enter, click to place the caret, 80 characters, no IME; hostile pastes are
     capped and stripped of control characters, unit-tested) with a 550 ms blinking caret that stays solid while typing.
     Text glow and the brand halo are drawn as offset copies, dark themes only; light themes have none. The drum slides
     in 220 ms (ease-out, retargets mid-slide, shortest way round) and keeps 7d's dimmer side items. Reduced motion
     (Windows "animation effects" off) means no blink and no slide. Shots draw a still frame (solid cursor, no slide), so
     the 7c and 7d band checks stay as they were; `tests/test_settings_controls.py` adds label focus, glow and scan lines.
     Working set with a live feed: **36.3 MB, 17.3 MB private** (7d 35.8/18.4).
     Known gaps: the slide and blink were checked by unit tests and timers, not by eye in the live window; the label box
     has no IME or selection; feed calls still block the UI thread; backdrop stills still a placeholder; sound is 7f.
   - **7f. Sound.** Medium-small.
     **Done 2026-12-02** (`settingssound.rs`, wiring in `settingsctl.rs`, `settingsface.rs`): the seven sounds (tick, click,
     drum, clack, thunk, off-air, on-air) are built in code from the page's own recipes (decaying noise through filters,
     bent tones), as 22 kHz mono recordings made once and played with Windows' `PlaySoundW` from memory. No audio files,
     no new crates (one extra `windows` feature, `Win32_Media_Audio`). The Sound switch mutes and unmutes and plays a
     clack when turning on; the choice is saved in `settings-sound` in the state folder ("off" = silent; the page used
     browser storage). Ticks are thinned to one per 35 ms as on the page. Like the page, sound ignores reduced motion.
     `settings --sounds DIR` writes the seven WAVs; `tests/test_settings_sound.py` checks length, loudness, no clipping and
     identical bytes between runs, and cargo tests cover the recipes, WAV header and mute parsing.
     Working set with a live feed: **36.2 MB, 17.2 MB private** (7e 36.3/17.3).
     Known gaps: not checked by ear; sounds do not overlap (a new one cuts the last); similar to, not identical with,
     the Web Audio versions; no volume control (the page had none). `test_cli.py` status tests fail only while another
     glitchwall wallpaper is running on the machine.
   - **7g. Switch over and removal.** Delete the WebView2 code, the loader DLL, settings.html and the bridge; doctor
     drops the WebView2 check; install, build_release.py, README, THIRD_PARTY_NOTICES, PRIVACY, AGENTS.md, site;
     `tests/test_settings_window.py` (opens, title, size, draws a non-blank frame via the window and via `--shot`,
     WM_CLOSE exits 0; one-at-a-time; refuses a feed that isn't ours). Measure with the 6e method and record here.
     Medium.
     Done 2026-12-02: `glitchwall settings` opens the native window (`settingsface::run_window`); `settingswin.rs`,
     `wallpaper/settings.html`, `tools/gen_settings_model_cases.js`, the webview2-com crate and `WebView2Loader.dll` are
     gone (shared bits moved to `settingshost.rs`; `install` deletes a stale loader DLL on upgrade). Doctor has two checks
     left (Windows, Claude logs); the zip holds just the exe and `wallpaper\`. README, PRIVACY, AGENTS.md, CONTRIBUTING,
     THIRD_PARTY_NOTICES, site and tests updated; `settings_model.json` is now a frozen fixture. Dropped with no native
     counterpart: edge-docking, the fade/keep bridge, the reload-on-feed-restart watcher. Memory (6e method, live feed,
     8 s after opening): **38.7 MB working set, 19.0 MB private** (old WebView2 window 432 MB / 236 MB private).
     Tests: cargo 104 pass; pytest 74 pass, 2 `test_cli.py` status tests fail only because the real wallpaper is running.
     `settingsmodel::the_client_survives_hostile_answers` failed once under parallel load (2 MB reply) and passes alone
     3/3: a flaky timing test, untouched by 7g.
   Each step checks hostile input (a feed reply with deep nesting, huge strings, wrong types, an 80+ char label) and
   never touches the installed wallpaper or the real registry (scratch `GLITCHWALL_HOME` and port).

### Piece 2, the feed: how it is split (2026-11-23)

Piece 1 is done: `renderer/src/redact.rs` (c0af200) and `renderer/src/logs.rs` (9a3bd95), matched to the Python by
fixtures. The feed comes in parts, each built, tested and committed on its own:

- **2a. HTTP and events.** `glitchwall-render feed --port N` runs a Rust feed: std::net, hand-written HTTP/1.1 (local
  only, no crate), a thread per connection. `/feed` with the same Host/Origin/key checks (check_access), the safe
  headers on every reply, CORS echoed only for allowed origins, 403 with an empty body and the refusal log without
  the key, 404 for everything else when there is no static dir. The event store: redact on add, KEEP, hide_all and
  the floor, since(n, commands_only), paused. The live sources from piece 1 feed it (logs.rs Tailer), plus the
  terminal hook's files (shell_history.ShellTailer, to port).
  Parity: tests/test_feed_parity.py runs one set of HTTP checks against both feeds, each with a temp GLITCHWALL_HOME
  and events appended to a seed file it follows (the exe's test-only `--seed FILE`); the Rust one only with
  GW_FEED_EXE set. TestCheckAccess's cases are also a Rust unit test (server.rs).
  Done: server.rs (HTTP feed, event store) with its sources: logs.rs's Tailer in live mode and shell.rs (a port of
  ShellTailer) while the terminal setting is on; mask_user/mask_email follow settings.json. On real logs the Rust and
  Python feeds served identical text for every call both held. Ambient mode's generator moves to 2c.
- **2b. Settings.** settings.json load/save with the same defaults and validation (apply_changes, opts, tune, masked,
  corner, mode), LiveSettings re-read on change, `/settings` GET/POST and reset, the static files (index.html,
  settings.html, looks.js) served with `#key=`. Parity: TestSettingsWindow and test_settings.py against either feed.
  Done: settings.rs (DEFAULTS from looks.js like themes.py, apply_changes, reset, tune/opts/look/masked/corner/mode,
  display_label/live_label, the temp-file save written as json.dumps(indent=2) writes it, Live = LiveSettings) and
  server.rs (/settings GET/POST/reset, the static files from `--wallpaper DIR`, default the folder next to the exe,
  /config.js without the key, the settings fields in /feed). Parity: test_feed_parity.py now runs both feeds set up
  as run_feed has it (page served, settings editable) and checks the static files and traversal refusals, the feed
  fields for odd settings, a broken file keeping the last good settings, and the settings window's answers, saved
  file and refusals, all against what settings.py computes; settings.rs has test_settings.py's and the settings
  window's unit cases. Where Rust differs on purpose: a whole number sent as 3.0 counts as an int (the JSON reader
  can't tell), NaN/Infinity make settings.json unreadable (paused) where Python reads them, list or object values
  where Python would raise are refused or defaulted, a failed save answers 500, content types come from a fixed
  table (Python asks the registry), and the connection is closed gracefully (unread input drained) so a refused
  body never resets it. Also fixed in 2a's code: `;` no longer splits the query (parse_qs since 3.9.2), and `//x`
  is read as `/x` (http.server). Not here: the restart after RESET ALL and the per-screen sleep flag (piece 3).
- **2c. Modes.** ambient (made-up sessions) and art, follow_mode switching, the demo script. Parity: test_modes.py.
  Done: ambient.rs (ambient.py's eleven episodes and demo.py's script, the generators with pace and a prompt stop,
  random numbers seeded from BCryptGenRandom, the demo key from it too), server.rs's Sources (follow_mode: the
  mode's own source on a change, one reader per agent turned on, each stopped on its own) and `glitchwall-render
  demo [--port N] [--pace X] [--mode M] [--theme/--palette/--rain/--font/--transition NAME] [--wallpaper DIR]`
  (run_demo: random key in /config.js, settings window off, look from the settings plus the options, the rest from
  the defaults, no home or user name to mask). With --seed the seed file stands in for the agents' logs but the
  modes still follow the settings. Parity: test_feed_parity.py switches the running feed to ambient and checks what
  it makes; test_demo_parity.py runs the demo in live, ambient and art on both; TestFollowMode and TestAmbient's
  cases are Rust unit tests. The made-up text is random on both sides, so parity is in shape (kinds, projects,
  ids, timestamps, the script's own lines), not in the words drawn.
- **2d. Switch over.** `glitchwall start` runs the Rust feed when the exe is there; the Python one stays the fallback
  until pieces 3-4 replace the rest. The tray and hot corner stay in Python until piece 3 moves the desktop host.
  Done: run_feed hands the feed to `glitchwall-render feed` (server.py's RustFeed) when the native renderer draws the
  windows and the exe holds FEED_PROTOCOL ("glitchwall-feed-protocol:1"; the file is searched, never run, since an
  older exe would open windows). The Python process keeps the windows, the tray and the hot corner and starts none of
  its own sources. The Rust feed gets `--parent` (it exits within 2 s of glitchwall) and `--asleep FILE` (the host
  writes which screens are covered to <state>/asleep.json; /feed?screen=N answers sleep from it). It is started again
  if it stops; after 3 starts in a minute the Python feed takes over. GLITCHWALL_PYTHON_FEED=1 keeps everything in
  Python; renderer = web keeps it too (the WebView2 host's restart-on-reset needs the Python feed until piece 3).
  With the Rust feed RESET ALL doesn't restart the wallpaper: the native renderer takes the new look on its next poll.
  Tests: tests/test_rust_feed_host.py (which exe qualifies, the start, the asleep hand-off, a restart after a
  crash, ending with the parent, giving up to Python, and run_feed choosing each way with the windows left out).
