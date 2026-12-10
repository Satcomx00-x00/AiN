//! Self-update, on Windows (NSIS) and Linux (AppImage), through
//! `cargo-packager-updater`.
//!
//! Each release publishes, next to its installers, a `latest.json` manifest (version, notes, and
//! a download URL plus signature per platform). The app reads the latest one from GitHub Releases
//! ([`config::REPO`]), compares versions, and on the user's go downloads the installer for its own
//! platform, checks its signature against [`PUBLIC_KEY`], and installs it; the app then restarts.
//!
//! The app only ever checks on its own (shortly after launch, then every few hours); downloading
//! and installing wait for the user. Debug builds and copies installed by npm or bun (which update
//! them) report `disabled` and never reach the network.
//! A copy installed from a `.deb` or `.rpm` is updated by its package manager, not here: there the
//! install step says so.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::Duration,
};

use cargo_packager_updater::{Config, Update, semver::Version, url::Url};
use serde::{Deserialize, Serialize};

use crate::{Core, Error, Event, Res, config};

/// The repository (`owner/repo`) whose releases carry `latest.json`: [`config::REPO`].
fn repo() -> String {
    config::REPO.get()
}

/// The key releases are signed with (minisign, base64): an update signed by another is refused.
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJEREIxQjYzNjU5RTVBMTgKUldRWVdwNWxZeHZiTFR6ckFET0ZtT1lJWFBQME5LTkExY01EL0RtcnJGcWZaSkVsNEczMHdsWmQK";

/// The releases page of `repo` on `github`, for people who'd rather download by hand.
pub fn releases(github: &str, repo: &str) -> String {
    format!("{}/{repo}/releases", github.trim_end_matches('/'))
}

/// The latest release's `latest.json`.
pub fn manifest(github: &str, repo: &str) -> String {
    format!("{}/latest/download/latest.json", releases(github, repo))
}

/// `latest.json`'s URL: GitHub's, unless [`config::UPDATE_URL`] overrides it, to try updates against
/// a local server (see docs/updates.md). The signature is checked all the same.
fn manifest_url() -> String {
    config::UPDATE_URL.set().unwrap_or_else(|| manifest(&config::GITHUB_URL.get(), &repo()))
}

/// First check, once the app has settled after launch.
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// Then this often, for apps left running for days.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Where the updater stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum State {
    /// Updates are off in this build (a debug build, or one a package manager updates).
    Disabled {
        reason: String,
    },
    /// Not checked yet.
    Idle,
    Checking,
    UpToDate,
    /// A newer version is out; `notes` are its release notes (Markdown).
    Available {
        version: String,
        notes: Option<String>,
    },
    /// Bytes received so far, out of `total` when the server says.
    Downloading {
        version: String,
        received: u64,
        total: Option<u64>,
    },
    /// Downloaded and verified; the installer runs, then the app restarts.
    Installing {
        version: String,
    },
    /// The last check or install failed; checking again starts over.
    Failed {
        message: String,
    },
}

impl State {
    /// A check or an install is under way: nothing else may start.
    pub fn busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading { .. } | Self::Installing { .. })
    }

    /// A check may start from here.
    pub fn can_check(&self) -> bool {
        !self.busy() && !matches!(self, Self::Disabled { .. })
    }
}

/// What the settings window shows: the running version, the updater's state, and where releases live.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub current: String,
    pub state: State,
    pub releases: String,
}

/// Sent on every change of state, download progress included.
#[derive(Debug, Clone)]
pub struct UpdateChanged(pub Report);
impl Event for UpdateChanged {}

/// The updater. Its `check_now` and `install` reach the network and wait: call them off the main thread.
pub struct Updates {
    core: Core,
    report: Mutex<Report>,
    /// The update the last check found, ready to download.
    pending: Mutex<Option<Update>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Asks the release host for a newer version than `current`.
fn find(current: &str) -> Result<Option<Update>, String> {
    let version: Version = current.parse().map_err(|e| format!("this build's version ({current}) isn't one: {e}"))?;
    let endpoint: Url = manifest_url().parse().map_err(|e| format!("the update address isn't one: {e}"))?;
    let config = Config { endpoints: vec![endpoint], pubkey: PUBLIC_KEY.into(), ..Default::default() };
    cargo_packager_updater::check_update(version, config).map_err(|e| e.to_string())
}

impl Updates {
    pub fn report(&self) -> Report {
        lock(&self.report).clone()
    }

    /// Moves to `next` if `allowed` holds for the current state, atomically; tells whether it did.
    fn transition(&self, allowed: impl FnOnce(&State) -> bool, next: State) -> bool {
        let report = {
            let mut report = lock(&self.report);
            if !allowed(&report.state) {
                return false;
            }
            report.state = next;
            report.clone()
        };
        UpdateChanged(report).emit(&self.core);
        true
    }

    fn set(&self, next: State) -> Report {
        self.transition(|_| true, next);
        self.report()
    }

    /// Checks now, unless updates are off or a check or install is already running; returns where
    /// that leaves the updater.
    pub fn check_now(&self) -> Report {
        if !self.transition(State::can_check, State::Checking) {
            return self.report();
        }
        let next = match find(&self.report().current) {
            Ok(Some(update)) => {
                let state = State::Available { version: update.version.clone(), notes: update.body.clone() };
                *lock(&self.pending) = Some(update);
                state
            }
            Ok(None) => State::UpToDate,
            Err(message) => State::Failed { message },
        };
        self.set(next)
    }

    /// Downloads the update the last check found and installs it. Once it returns `Ok`, the app
    /// must restart to run the new version; on Windows the installer ends the app itself, so it
    /// never returns there.
    pub fn install(&self) -> Res<()> {
        let Some(update) = lock(&self.pending).take() else {
            return Err(Error::msg("No update to install: check for updates first."));
        };
        let version = update.version.clone();
        let start = State::Downloading { version: version.clone(), received: 0, total: None };
        if !self.transition(|state| matches!(state, State::Available { .. }), start) {
            return Err(Error::msg("An update is already being installed."));
        }
        let progress = Mutex::new(Progress::default());
        let result = update.download_and_install_extended(
            |chunk, total| {
                let mut progress = lock(&progress);
                if progress.add(chunk as u64, total) {
                    self.set(State::Downloading { version: version.clone(), received: progress.received, total });
                }
            },
            || _ = self.set(State::Installing { version: version.clone() }),
        );
        if let Err(e) = result {
            let message = e.to_string();
            self.set(State::Failed { message: message.clone() });
            return Err(Error::Message(message));
        }
        Ok(())
    }

    /// Opens the releases page in the browser.
    pub fn open_releases(&self) -> Res<()> {
        crate::platform::open_url(&releases(&config::GITHUB_URL.get(), &repo()))?;
        Ok(())
    }
}

/// Emits download progress at most once per percent (or per 512 KiB when the size is unknown),
/// so a fast download doesn't flood the windows with events.
#[derive(Debug, Default)]
pub struct Progress {
    pub received: u64,
    reported: u64,
}

impl Progress {
    const STEP_UNKNOWN: u64 = 512 * 1024;

    /// Adds a chunk; true when it's worth reporting.
    pub fn add(&mut self, chunk: u64, total: Option<u64>) -> bool {
        self.received += chunk;
        let step = total.map_or(Self::STEP_UNKNOWN, |t| (t / 100).max(1));
        let due = self.received - self.reported >= step || total.is_some_and(|t| self.received >= t);
        if due {
            self.reported = self.received;
        }
        due
    }
}

/// Whether this path lies in a package manager's install (npm, bun, pnpm, yarn: all `node_modules`).
fn in_node_modules(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "node_modules")
}

/// The installed file: the AppImage itself rather than its mount point, else the executable.
fn installed_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())
}

/// Why updates are off in this build, if they are.
fn disabled_reason() -> Option<&'static str> {
    if cfg!(debug_assertions) {
        return Some("Development build: updates are off.");
    }
    installed_path()
        .is_some_and(|p| in_node_modules(&p))
        .then_some("Installed with npm or bun: update with `bun update -g @satcomx00/ain`.")
}

/// Starts the updater: it checks shortly after launch, then every few hours, on a thread of its own.
pub fn init(core: &Core) -> std::io::Result<Arc<Updates>> {
    let disabled = disabled_reason();
    let state = disabled.map_or(State::Idle, |reason| State::Disabled { reason: reason.into() });
    let report = Report { current: env!("CARGO_PKG_VERSION").to_string(), state, releases: releases(&config::GITHUB_URL.get(), &repo()) };
    let updates = core.manage(Updates { core: core.clone(), report: Mutex::new(report), pending: Mutex::new(None) });
    if disabled.is_none() {
        let checker = Arc::clone(&updates);
        thread::Builder::new().name("update-check".into()).spawn(move || {
            thread::sleep(FIRST_CHECK);
            loop {
                checker.check_now();
                thread::sleep(EVERY);
            }
        })?;
    }
    Ok(updates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_urls() {
        assert_eq!(manifest("https://github.com/", "me/app"), "https://github.com/me/app/releases/latest/download/latest.json");
        assert_eq!(releases("https://git.example", "me/app"), "https://git.example/me/app/releases");
        assert!(manifest(config::GITHUB_URL.default, config::REPO.default).parse::<Url>().is_ok());
    }

    #[test]
    fn package_manager_installs() {
        assert!(in_node_modules(Path::new("/usr/lib/node_modules/@satcomx00/ain-linux-x64/AiN.AppImage")));
        assert!(in_node_modules(Path::new("C:/Users/me/.bun/install/global/node_modules/@satcomx00/ain-win32-x64/ain.exe")));
        assert!(!in_node_modules(Path::new("/opt/not_node_modules/AiN.AppImage")));
    }

    #[test]
    fn one_thing_at_a_time() {
        let version = || "1.0.0".to_string();
        assert!(State::Idle.can_check());
        assert!(State::UpToDate.can_check());
        assert!(State::Failed { message: "offline".into() }.can_check());
        assert!(State::Available { version: version(), notes: None }.can_check());
        assert!(!State::Checking.can_check());
        assert!(!State::Downloading { version: version(), received: 0, total: None }.can_check());
        assert!(!State::Installing { version: version() }.can_check());
        assert!(!State::Disabled { reason: "dev".into() }.can_check());
    }

    #[test]
    fn progress_reports_each_percent_and_the_end() {
        let mut p = Progress::default();
        assert!(!p.add(5, Some(1000)), "under 1%");
        assert!(p.add(5, Some(1000)), "1% reached");
        assert!(!p.add(9, Some(1000)));
        assert!(p.add(981, Some(1000)), "complete");
        assert_eq!(p.received, 1000);
    }

    #[test]
    fn progress_without_a_size_reports_by_amount() {
        let mut p = Progress::default();
        assert!(!p.add(100 * 1024, None));
        assert!(p.add(412 * 1024, None));
        assert!(!p.add(1, None));
    }

    #[test]
    fn a_debug_build_never_checks_and_says_why() {
        let core = Core::new(crate::Paths::under(std::path::Path::new("unused")));
        let updates = init(&core).unwrap();
        assert!(matches!(updates.report().state, State::Disabled { .. }));
        assert_eq!(updates.check_now(), updates.report(), "nothing changed, nothing was asked");
        assert!(updates.install().is_err());
        assert_eq!(updates.report().current, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn the_release_key_is_a_minisign_public_key() {
        use base64::Engine;
        let text = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY).unwrap()).unwrap();
        assert!(text.starts_with("untrusted comment: minisign public key"), "{text}");
    }
}
