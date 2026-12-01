# Issue tracker: Forgejo

Issues and specs for glitchwall live on Lester's own Forgejo: `https://git.buenaobra.net/marklesterb28/glitchwall/issues`
(the `origin` remote, `forgejo:marklesterb28/glitchwall.git`). Use the `tea` CLI (Gitea/Forgejo's own) for every
operation, with `--repo marklesterb28/glitchwall`.

GitHub issues on the public mirror are where users report (the settings window's feedback button opens them).
Read them with `gh issue list --repo marklesterb28/glitchwall` when triaging; work is tracked on Forgejo.

## Setup (once)

`tea` 0.16.0 is installed (winget Gitea.tea) and signed in to Forgejo (2026-11-30) with a token named `tea` limited to
this repo (issue read/write, repository read; a repo-limited token can't read the user, so `tea login add` refuses it
and the login is a hand-written config). Two quirks:

- Claude Desktop's shell sees a private copy of AppData, so the config lives in `~\.config	ea\config.yml` and every
  command needs `$env:XDG_CONFIG_HOME = "$env:USERPROFILE\.config"` first (also refresh PATH from the registry).
- Check each command's flags with `tea <command> --help` before first use: they vary between tea versions.

Labels (the five in triage-labels.md) exist on the repo. Issues #1-#6 are piece 6's tickets (6a-6f).

## Conventions

- **Create an issue**: `tea issues create --title "..." --description "..."`.
- **Read an issue**: `tea issues <number> --comments`.
- **List issues**: `tea issues list --state open --labels "..." --output json`.
- **Comment**: `tea comment <number> "..."`.
- **Apply / remove labels**: `tea issues edit <number> --add-labels "..."` / `--remove-labels "..."`.
- **Close**: `tea issues close <number>` (comment first if there's an explanation).
- **Parent / child**: Forgejo has no sub-issues; put `Part of #<parent>` at the top of the child body and add
  the child to a task list in the parent.

## Pull requests as a triage surface

**PRs as a request surface: no.** _(Set to `yes` if external PRs should count as feature requests; `/triage` reads
this flag.)_

## When a skill says "publish to the issue tracker"

Create a Forgejo issue.

## When a skill says "fetch the relevant ticket"

Read it as in **Read an issue** above.

## Wayfinding operations

Used by `/wayfinder`. The **map** is a single issue with **child** issues as tickets.

- **Map**: one issue labelled `wayfinder:map`, holding the Notes / Decisions-so-far / Fog body.
- **Child ticket**: an issue with `Part of #<map>` at the top, listed in the map's task list. Labels:
  `wayfinder:<type>` (`research`/`prototype`/`grilling`/`task`).
- **Blocking**: a `Blocked by: #<n>, #<n>` line at the top of the child body (Forgejo's issue dependencies can be
  set in the web UI too). A ticket is unblocked when every blocker is closed.
- **Frontier query**: the map's open children with no open blocker and no assignee; first in map order wins.
- **Claim**: assign yourself (`tea issues edit <n> --add-assignees <login>`), the session's first write.
- **Resolve**: comment the answer, close, then add a pointer (gist + link) to the map's Decisions-so-far.
