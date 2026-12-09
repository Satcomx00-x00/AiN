# Updates

AiN updates itself on Windows, macOS and Linux with
[`cargo-packager-updater`](https://docs.rs/cargo-packager-updater). The code is in
[`crates/ain-core/src/updater.rs`](../crates/ain-core/src/updater.rs); Settings › About shows it
([`crates/ain/src/settings/about.rs`](../crates/ain/src/settings/about.rs)).

> [!IMPORTANT]
> The app's side is in place. The release workflow (`.github/workflows/release.yml`) and its
> manifest checker still build and publish the way the Tauri app did, and must be rewritten for
> `cargo packager` before a release is cut from the native app: see [Not done yet](#not-done-yet).

## How it works

1. **Publish.** Each release build signs its installer with the private key and adds an entry for
   its platform to the release's `latest.json`:

   ```json
   {
     "version": "0.12.0",
     "notes": "…release notes…",
     "pub_date": "2026-12-16T12:00:00Z",
     "platforms": {
       "windows-x86_64": { "url": "https://…/AiN_0.12.0_x64-setup.exe", "signature": "…", "format": "nsis" },
       "macos-x86_64":   { "url": "https://…/AiN.app.tar.gz",            "signature": "…", "format": "app" },
       "linux-x86_64":   { "url": "https://…/AiN_0.12.0_x86_64.AppImage", "signature": "…", "format": "appimage" }
     }
   }
   ```

2. **Check.** The app fetches the latest release's `latest.json` from [GitHub](#release-host), and
   compares its `version` with its own (semver). It checks on its own (30 s after launch, then
   every 6 h), but never downloads without the user.
3. **Install.** On the user's go it downloads the file for its own platform, verifies its
   signature against the public key built into the app (`PUBLIC_KEY` in `updater.rs`), installs it
   and restarts.

| Platform | Installed as | What the updater does |
| --- | --- | --- |
| Windows | NSIS (`-setup.exe`) | runs the installer in passive mode (progress bar, no questions); per-user install, so no admin prompt |
| macOS | `.app` | replaces the bundle with the one from `.app.tar.gz` |
| Linux | AppImage | replaces the AppImage file in place |
| Linux | `.deb` / `.rpm` | not updated by the app: the package manager does it |

The state the backend reports (and emits as `UpdateChanged` on every change):

```mermaid
stateDiagram-v2
    [*] --> disabled: debug build
    [*] --> idle
    idle --> checking
    upToDate --> checking
    failed --> checking
    available --> checking
    checking --> upToDate
    checking --> available
    checking --> failed
    available --> downloading: install
    downloading --> installing
    downloading --> failed
    installing --> [*]: restart
```

Only one check or install runs at a time: a check asked for while one is running returns the
current state instead.

## Release host

Releases come from GitHub: `REPO` in `updater.rs` (`Satcomx00-x00/AiN`) gives
`https://github.com/<repo>/releases/latest/download/latest.json`, which GitHub redirects to the
`latest.json` asset of the newest published (non-draft, non-prerelease) release. The release
workflow only publishes a release once its builds are uploaded, so apps never see a half-built one.

The repository must stay public: a private one would need a token shipped inside the app.

## The signing key

Releases are signed with a minisign key pair; the app trusts the public half built into it
(`PUBLIC_KEY`), the same one the Tauri app trusted, so a native release can be offered to the
installed Tauri app as an update. The private half and its password are the repository secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

Losing the private key means installed apps can never be updated again (they only trust the key
they were built with): back it up.

## Tests

| Where | What | When |
| --- | --- | --- |
| `updater.rs`, `about.rs` (`#[cfg(test)]`) | The updater's states (one check or install at a time, off in debug builds), download progress, what the Updates card shows for each state, the built-in key is a minisign public key | every CI run |
| [`check-update-manifest.py`](../.github/scripts/check-update-manifest.py) | The release's `latest.json` announces this version, has every platform, points each entry at a file of the release, and each signature verifies against the app's key | each release, while still a draft: a failure leaves it unpublished |
| [`test-check-update-manifest.sh`](../.github/scripts/test-check-update-manifest.sh) | The checker above, against the signed fixtures (`crates/ain-core/tests/fixtures/updater/`, signed with a test-only key) | every CI run |

Not covered: the download-verify-install flow against a local server (the Tauri app had such a
test on Tauri's mock runtime), and running the installers themselves.

## Testing an update by hand

Without publishing anything: an older build reads `latest.json` from a local server through
`AIN_UPDATE_URL` (the signature is still checked). Build an old and a new version (release builds:
debug builds have updates off), sign the new installer (`cargo packager signer sign`), put it
beside a `latest.json` whose entry carries the installer's URL and the content of its `.sig`,
serve the folder (`python -m http.server 8765`), and start the old build with
`AIN_UPDATE_URL=http://localhost:8765/latest.json`; then Settings › About › Check for updates →
Install and restart.

## Not done yet

- **The release workflow.** `release.yml` still bumps `ain/package.json`, builds with
  `tauri-action` and checks `latest.json` against `tauri.conf.json`: it must bump the workspace
  version, build with `cargo packager` (plus an `.rpm`), sign, write `latest.json` (with both the
  native platform names and, for the release that moves Tauri installs over, Tauri's
  `darwin-x86_64`), and the checker must read the key from `updater.rs`. Until then, don't merge
  the native app into `main`: every green run there cuts a release.
- A notice on the island itself when an update is available (only Settings and the tray show it).
- A setting to turn automatic checks off, or a beta channel (a second `latest.json`).
- macOS code signing and notarization; arm64 builds (Apple Silicon, Windows/Linux ARM) — each
  new target adds its own entry to `latest.json`.
