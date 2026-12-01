# glitchwall: notes for coding agents

glitchwall is a local-only live Windows wallpaper that shows a coding agent's tool calls (Claude Code, opt-in
Gemini CLI and Codex CLI) as cards over themed backgrounds. A Python **feed** follows the logs, masks them and
serves them on `127.0.0.1`; a Rust **renderer** (`renderer/`, Direct2D) draws every screen behind the desktop
icons. Public: GitHub `marklesterb28/glitchwall`, PyPI `glitchwall`. Layout and the file-by-file map:
[CONTRIBUTING.md](CONTRIBUTING.md).

## Build and test

Commands are in CONTRIBUTING.md. Two gotchas it doesn't carry:

- Run the Python tests from the project venv, so `install` sees a lasting environment:
  `uv pip install pytest` once, then
  `$env:GW_FEED_EXE = (Resolve-Path renderer\target\release\glitchwall.exe).Path; .venv\Scripts\python.exe -m pytest -q`.
  (`uv run --with pytest` runs from uv's cache, which glitchwall reads as a temporary uvx copy, and the two
  `test_install_parity` tests then fail.)
- Rust: prepend `$env:USERPROFILE\.cargo\bin` to PATH. Stay on `windows` 0.58 with the GNU toolchain (newer
  versions need dlltool and an assembler). After moving the repo folder, `cargo clean` first: test binaries
  keep the old path.
- `renderer\target\release\glitchwall.exe` outside the package needs `--wallpaper src\glitchwall\wallpaper`,
  and `settings` needs `WebView2Loader.dll` beside the exe (from the webview2-com-sys crate, `x64\`).
- To try a theme without touching the installed wallpaper: a scratch `GLITCHWALL_HOME`, `glitchwall run --port 47899`,
  then the exe with `--port 47899 --peek --wallpaper ...`.

The installed wallpaper runs from its own copy (`install` from the zip `tools/build_release.py` builds, or the older
`uv tool` wheel), not from this checkout. Stop it (`glitchwall stop`, settings window closed) before reinstalling.

## Where things are going: the native renderer

The Rust port replaces Python piece by piece; the plan, measurements and every decision live in
[docs/native-plan.md](docs/native-plan.md). Read it before touching `renderer/`, and record each finished piece
there. Every Rust feature keeps **parity** with its Python twin: same output, checked by tests that run both.
A new background is written twice, as a canvas scene in `wallpaper/index.html` and in `renderer/src/bg.rs`, and
compared side by side.

## Themes

Read [docs/THEMES.md](docs/THEMES.md) before adding or changing a look. Every font is bundled in
`src/glitchwall/wallpaper/fonts/` with its licence in `fonts/licenses/` (OFL preferred), and the font-count
test updated; themes never lean on system fonts. Exactly four options per background. Our own sign words; real
brands, games and film props stay out (streams must be safe).

## Privacy and security

glitchwall reads people's terminals, so every capture feature is opt-in and explained in plain words in the
README ("What it does, and what it never does", "Your terminal commands"): what is recorded, where, what is masked,
how to turn it off, what `uninstall` removes. Keep those claims exactly true. Treat all log input as hostile.
Before asking to commit capture or parsing code, run the security pass: hostile-input tests (deep JSON nesting
and the like), Ruff `S` rules, Clippy, gitleaks on the changed files. See [SECURITY.md](SECURITY.md) and
[docs/PRIVACY.md](docs/PRIVACY.md).

Fake keys in `tests/fixtures/*.json` carry an invisible U+E000 after their first two characters
(`tools/fixture_text.py`); new fake keys must follow that, or GitHub's push protection rejects the push.

## Git and publishing

- `origin` is Forgejo (`forgejo:marklesterb28/glitchwall.git`); its push mirror publishes every push to GitHub.
  A push is publishing: ask Lester each time. After a push, check
  `git ls-remote https://github.com/marklesterb28/glitchwall.git refs/heads/main` matches within ~30 s; if not,
  press "Synchronize now" on the mirror row in the Forgejo repo settings.
- Commits: ask first; stage explicit paths; author
  `Mark Lester Buenaobra <130198532+marklesterb28@users.noreply.github.com>`.
- History is never rewritten (the repo has forks).
- Out of git: `uv.lock`, `renderer/target/`, exes, `mockups-20th/`, `.scratch/`.
- Releases (version bump, GitHub release, PyPI) need Lester's explicit yes. GitHub release with the
  zip and its SHA-256 in the notes. PyPI is frozen at 0.5.1 (ADR 0001): `pypi.yml` is gone.

## README links

Link repo files in Markdown (`[![alt](docs/x.jpg)](docs/x.jpg)`), even inside an HTML `<table>` (Markdown on
its own lines, blank lines around it). Forgejo leaves relative links inside raw `<a href>` untouched and they 404.
Keep links absolute where PyPI renders the README.

## Working with Lester

- "Maybe a bug" or "is this intended?": investigate, make the case for or against a change, and let Lester
  decide before editing. Clear defects he asked to fix: just fix them.

## Agent skills

### Issue tracker

Forgejo issues on `marklesterb28/glitchwall`, through the `tea` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five defaults: needs-triage, needs-info, ready-for-agent, ready-for-human, wontfix. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root, made when first needed. See `docs/agents/domain.md`.
