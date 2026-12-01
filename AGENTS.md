# glitchwall: notes for coding agents

glitchwall is a local-only live Windows wallpaper that shows a coding agent's tool calls (Claude Code, opt-in
Gemini CLI and Codex CLI) as cards over themed backgrounds. It is one Rust program, `glitchwall.exe` (`renderer/`):
a **feed** follows the logs, masks them and serves them on `127.0.0.1`, and a Direct2D **renderer** draws every
screen behind the desktop icons. It ships as a zip with `WebView2Loader.dll` and `wallpaper\` (ADR 0001); no Python
runs at all. Public: GitHub `marklesterb28/glitchwall` (PyPI stays frozen at 0.5.1). Layout and the file-by-file
map: [CONTRIBUTING.md](CONTRIBUTING.md).

## Build and test

Commands are in CONTRIBUTING.md. Two gotchas it doesn't carry:

- The Python tests only run the built exe (and check the page's data): `uv pip install pytest` once, then
  `$env:GW_FEED_EXE = (Resolve-Path renderer\target\release\glitchwall.exe).Path; .venv\Scripts\python.exe -m pytest -q`.
  What the old Python program printed is saved in `tests/fixtures/*.json`; its last version is git tag `python-last`.
- Rust: prepend `$env:USERPROFILE\.cargo\bin` to PATH. Stay on `windows` 0.58 with the GNU toolchain (newer
  versions need dlltool and an assembler). After moving the repo folder, `cargo clean` first: test binaries
  keep the old path.
- `renderer\target\release\glitchwall.exe` outside the package needs `--wallpaper wallpaper`,
  and `settings` needs `WebView2Loader.dll` beside the exe (from the webview2-com-sys crate, `x64\`).
- To try a theme without touching the installed wallpaper: a scratch `GLITCHWALL_HOME`, `glitchwall run --port 47899`,
  then the exe with `--port 47899 --peek --wallpaper ...`.

The installed wallpaper runs from its own copy in `~/.glitchwall/bin` (`install` from the zip `tools/build_release.py`
builds), not from this checkout. Stop it (`glitchwall stop`, settings window closed) before reinstalling.

## The native program

The Rust port is done: Python is gone (piece 6). The plan, measurements and every decision live in
[docs/native-plan.md](docs/native-plan.md). Read it before touching `renderer/`, and record what you finish there.
Output that must not drift (settings, feed replies, `config`, logs, masking) is checked against saved fixtures in
`tests/fixtures/`. A new background is written twice, as a canvas scene in `wallpaper/index.html` and in `renderer/src/bg.rs`, and
compared side by side.

## Themes

Read [docs/THEMES.md](docs/THEMES.md) before adding or changing a look. Every font is bundled in
`wallpaper/fonts/` with its licence in `fonts/licenses/` (OFL preferred), and the font-count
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
