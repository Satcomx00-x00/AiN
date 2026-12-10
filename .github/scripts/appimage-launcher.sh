#!/usr/bin/env bash
# The AppImage's launcher (AppRun), fetched before cargo-packager would: it saves the file as
# rwxrw-r-- and copies it into the AppDir as rwxr--r--, which appimagetool refuses ("some users
# cannot execute it"). cargo-packager only downloads the file when its cache doesn't hold it.
set -euo pipefail

arch=$(uname -m)
tools="${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage"
mkdir -p "$tools"
curl --fail --silent --show-error --location --retry 3   --output "$tools/AppRun-$arch"   "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-$arch"
chmod 755 "$tools/AppRun-$arch"
