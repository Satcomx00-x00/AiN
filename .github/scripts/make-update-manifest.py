#!/usr/bin/env python3
"""Writes a release's update manifest (`latest.json`) from its signed installers.

For each platform it finds the installer the app updates itself with and its `.sig` in the assets
folder, and writes the entry installed apps read: the file's download URL, its signature, and its
format. macOS gets two names: `macos-x86_64`, which the native app asks for, and `darwin-x86_64`,
which the Tauri app before it asked for, so that those installs move over too.

Usage: make-update-manifest.py ASSETS_DIR REPO TAG NOTES_FILE > latest.json
"""

import json
import sys
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote

# Platform names -> (how to recognize the installer, its format for the updater).
INSTALLERS = [
    (("windows-x86_64",), "-setup.exe", "nsis"),
    (("linux-x86_64",), ".AppImage", "appimage"),
    (("macos-x86_64", "darwin-x86_64"), ".app.tar.gz", "app"),
]


def entry(assets: Path, repo: str, tag: str, suffix: str, format_: str) -> dict[str, str]:
    found = sorted(p for p in assets.iterdir() if p.name.endswith(suffix))
    if len(found) != 1:
        raise SystemExit(f"expected one *{suffix} in {assets}, found {[p.name for p in found]}")
    installer = found[0]
    signature = installer.with_name(installer.name + ".sig")
    if not signature.is_file():
        raise SystemExit(f"{installer.name} has no .sig: it wasn't signed")
    return {
        "url": f"https://github.com/{repo}/releases/download/{tag}/{quote(installer.name)}",
        "signature": signature.read_text().strip(),
        "format": format_,
    }


def main(assets: str, repo: str, tag: str, notes: str) -> int:
    platforms = {}
    for names, suffix, format_ in INSTALLERS:
        made = entry(Path(assets), repo, tag, suffix, format_)
        for name in names:
            platforms[name] = made
    manifest = {
        "version": tag.removeprefix("v"),
        "notes": Path(notes).read_text().strip(),
        "pub_date": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
    }
    json.dump(manifest, sys.stdout, indent=2)
    print()
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 5:
        raise SystemExit(__doc__)
    sys.exit(main(*sys.argv[1:]))
