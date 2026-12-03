"""One-command release prep: python tools/release.py 0.6.3

Bumps renderer/Cargo.toml and Cargo.lock, writes a CHANGELOG.md entry from the commit subjects since the last tag,
builds the zip (tools/build_release.py), writes dist/release-notes.md (changelog + zip SHA-256), commits and tags
"vX.Y.Z" locally. Nothing is pushed. Then run tools/publish_release.ps1 to push and publish the GitHub release;
the homelab n8n job picks the new GitHub release up and updates buenaobra.net by itself. No model involved.
"""
from __future__ import annotations

import hashlib
import re
import subprocess
import sys
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_release  # noqa: E402


def git(*a: str) -> str:
    return subprocess.run(["git", *a], cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip()


def main() -> int:
    if len(sys.argv) != 2 or not re.fullmatch(r"\d+\.\d+\.\d+", sys.argv[1]):
        print(__doc__)
        return 2
    new = sys.argv[1]
    if git("status", "--porcelain"):
        print("working tree not clean; commit or stash first")
        return 1
    last = git("describe", "--tags", "--abbrev=0")
    if last == f"v{new}":
        print(f"v{new} already exists")
        return 1
    subjects = [s for s in git("log", f"{last}..HEAD", "--no-merges", "--format=%s").splitlines() if s]
    if not subjects:
        print(f"no commits since {last}")
        return 1

    cargo = ROOT / "renderer" / "Cargo.toml"
    cargo.write_text(re.sub(r'^version = "[^"]+"', f'version = "{new}"', cargo.read_text(encoding="utf-8"), count=1, flags=re.M), encoding="utf-8", newline="")
    lock = ROOT / "renderer" / "Cargo.lock"
    lock.write_text(re.sub(r'(name = "glitchwall"\r?\nversion = )"[^"]+"', rf'\1"{new}"', lock.read_text(encoding="utf-8"), count=1), encoding="utf-8", newline="")

    bullets = "\n".join(f"- {s}" for s in reversed(subjects))
    entry = f"## v{new} ({date.today().isoformat()})\n\n{bullets}\n"
    log = ROOT / "CHANGELOG.md"
    old = log.read_text(encoding="utf-8") if log.exists() else "# Changelog\n"
    head, _, rest = old.partition("\n")
    log.write_text(f"{head}\n\n{entry}\n{rest.lstrip()}", encoding="utf-8", newline="")

    if build_release.main() != 0:
        return 1
    zp = build_release.OUT / f"glitchwall-{new}-windows-x64.zip"
    digest = hashlib.sha256(zp.read_bytes()).hexdigest()
    (build_release.OUT / "release-notes.md").write_text(f"{entry}\nSHA-256 of `{zp.name}`: `{digest}`\n", encoding="utf-8", newline="")

    git("add", "CHANGELOG.md", "renderer/Cargo.toml", "renderer/Cargo.lock")
    git("commit", "-m", f"release v{new}")
    git("tag", "-a", f"v{new}", "-m", f"v{new}")
    print(f"\ncommitted and tagged v{new} (not pushed). Next: tools/publish_release.ps1")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
