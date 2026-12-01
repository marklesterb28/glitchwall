"""Build the release zip: glitchwall.exe, WebView2Loader.dll and the wallpaper folder, nothing else.

    python tools/build_release.py

Builds the renderer (cargo, release) and zips it with the DLL and the wallpaper folder (page, fonts, looks) under
dist/glitchwall-<version>-windows-x64.zip, with the files at the top of the zip. Prints the zip's path and SHA-256
for the release notes. Standard library only. See docs/adr/0001-one-exe-zip-no-python.md.
"""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXE = ROOT / "renderer" / "target" / "release" / "glitchwall.exe"
WALLPAPER = ROOT / "src" / "glitchwall" / "wallpaper"   # moves with 6c
OUT = ROOT / "dist"


def loader_dll() -> Path:
    """Microsoft's WebView2Loader.dll (x64), as shipped inside the webview2-com-sys crate that the renderer's lock
    file names: the settings window loads it from beside the exe (piece 5e)."""
    import re
    lock = (ROOT / "renderer" / "Cargo.lock").read_text(encoding="utf-8")
    m = re.search(r'name = "webview2-com-sys"\s+version = "([^"]+)"', lock)
    if not m:
        raise SystemExit("webview2-com-sys is not in renderer/Cargo.lock")
    cargo = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    found = sorted(cargo.glob(f"registry/src/*/webview2-com-sys-{m.group(1)}/x64/WebView2Loader.dll"))
    if not found:
        raise SystemExit(f"WebView2Loader.dll of webview2-com-sys {m.group(1)} not found: run cargo build first")
    return found[0]


def run(*cmd: str, cwd: Path = ROOT) -> None:
    print("$", " ".join(cmd), flush=True)
    subprocess.run(cmd, cwd=cwd, check=True)


def version() -> str:
    import re
    m = re.search(r'^version = "([^"]+)"', (ROOT / "renderer" / "Cargo.toml").read_text(encoding="utf-8"), re.M)
    if not m:
        raise SystemExit("no version in renderer/Cargo.toml")
    return m.group(1)


def build_zip(exe: Path, dll: Path, wallpaper: Path, out: Path) -> None:
    """The zip's whole content: glitchwall.exe, WebView2Loader.dll, wallpaper/** (never a config.js or __pycache__)."""
    out.parent.mkdir(parents=True, exist_ok=True)
    def add(z: zipfile.ZipFile, f: Path, name: str) -> None:   # a fixed date: some font files are dated before 1980
        info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        z.writestr(info, f.read_bytes())

    with zipfile.ZipFile(out, "w") as z:
        add(z, exe, "glitchwall.exe")
        add(z, dll, "WebView2Loader.dll")
        for f in sorted(wallpaper.rglob("*")):
            if f.is_file() and f.name != "config.js" and "__pycache__" not in f.parts:
                add(z, f, "wallpaper/" + f.relative_to(wallpaper).as_posix())


def main() -> int:
    if os.name != "nt":
        print("build the release on Windows: the renderer is a Windows exe", file=sys.stderr)
        return 1
    run("cargo", "build", "--release", cwd=ROOT / "renderer")
    OUT.mkdir(exist_ok=True)
    for old in OUT.glob("glitchwall-*.zip"):
        old.unlink()
    zip_path = OUT / f"glitchwall-{version()}-windows-x64.zip"
    build_zip(EXE, loader_dll(), WALLPAPER, zip_path)
    with zipfile.ZipFile(zip_path) as z:
        names = z.namelist()
    assert "glitchwall.exe" in names and "WebView2Loader.dll" in names and "wallpaper/looks.js" in names, "zip incomplete"
    digest = hashlib.sha256(zip_path.read_bytes()).hexdigest()
    print(f"\n{zip_path}\n{zip_path.stat().st_size / 1e6:.1f} MB  sha256 {digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
