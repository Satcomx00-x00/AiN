//! The command palette's backend: the installed apps, an index of the user's files, and what the
//! palette does with them (open, show in their folder, run a command in a terminal, lock, sleep…).
//! The app ranks and draws; each OS lists and starts its apps its own way (`windows.rs`,
//! `linux.rs`).

#[cfg(any(target_os = "linux", test))]
mod desktop;
mod files;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as os;
#[cfg(windows)]
use windows as os;

/// Elsewhere there are no apps to list, and nothing to run commands or system actions with.
#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use std::{io, path::Path};

    use super::{App, SystemAction};

    pub struct Launch;

    pub fn apps() -> Vec<(App, Launch)> {
        Vec::new()
    }
    pub fn launch(_: &Launch) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
    pub fn terminal(_: &str) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
    pub fn reveal(path: &Path) -> io::Result<()> {
        crate::platform::reveal(path.parent().unwrap_or(path))
    }
    pub fn system(_: SystemAction) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
    pub fn locale() -> String {
        String::new()
    }
}

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

pub use files::Hit;

use crate::{
    Core, Error, Event, Res,
    settings::{self, SettingsChanged},
};

pub const FEATURE: &str = "palette";
/// Apps are listed again when asked for after this long, so one installed meanwhile shows up.
const APPS_FRESH: Duration = Duration::from_secs(60);
/// The most results one search returns.
const MAX_RESULTS: u32 = 50;

/// An installed app, as the system's own launcher lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    /// What `launch` takes; unique among the apps listed.
    pub id: String,
    pub name: String,
    /// Other words to find it by (a generic name, keywords, its program's name); may be empty.
    pub keywords: String,
    /// A hint under its name: what it is, or where.
    pub detail: String,
}

/// What the palette can ask of the system itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemAction {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
    EmptyTrash,
}

impl SystemAction {
    /// Its name where one is kept, e.g. in what the palette remembers: "shutDown".
    pub fn id(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Sleep => "sleep",
            Self::SignOut => "signOut",
            Self::Restart => "restart",
            Self::ShutDown => "shutDown",
            Self::EmptyTrash => "emptyTrash",
        }
    }
}

#[derive(Default)]
struct Apps {
    list: Vec<(App, os::Launch)>,
    listed: Option<Instant>,
}

/// The palette's handle on the system. Every method but `files` may block: call them off the
/// main thread.
pub struct Palette {
    apps: Mutex<Apps>,
    files: Arc<files::Index>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The folders to index, from the settings: the home folder and the ones added, or none when
/// file search is off.
fn roots(settings: &Value, home: Option<&Path>) -> Vec<PathBuf> {
    if settings::option(settings, FEATURE, "files").and_then(Value::as_bool) == Some(false) {
        return Vec::new();
    }
    let added = settings::option(settings, FEATURE, "folders").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in home.map(Path::to_path_buf).into_iter().chain(added.filter_map(|f| files::expand(f.trim(), home))) {
        if !roots.contains(&root) {
            roots.push(root);
        }
    }
    roots
}

fn limit(n: u32) -> usize {
    n.clamp(1, MAX_RESULTS) as usize
}

impl Palette {
    /// The installed apps. The first call after a minute lists them again.
    pub fn apps(&self) -> Vec<App> {
        if lock(&self.apps).listed.is_none_or(|at| at.elapsed() > APPS_FRESH) {
            let list = os::apps();
            *lock(&self.apps) = Apps { list, listed: Some(Instant::now()) };
        }
        lock(&self.apps).list.iter().map(|(app, _)| app.clone()).collect()
    }

    /// Starts an app `apps` listed.
    pub fn launch(&self, id: &str) -> Res<()> {
        let apps = lock(&self.apps);
        let (_, launch) = apps.list.iter().find(|(app, _)| app.id == id).ok_or_else(|| Error::msg("This app is no longer installed."))?;
        os::launch(launch).map_err(|e| Error::msg(format!("Couldn't start it: {e}")))
    }

    /// Files and folders whose name has every word of `query`, best first.
    pub fn files(&self, query: &str, limit: u32) -> Vec<Hit> {
        let home = dirs::home_dir();
        self.files.search(query, self::limit(limit)).iter().map(|item| files::hit(&item.path, item.dir, home.as_deref())).collect()
    }

    /// The entries of the folder a typed path points at ("~/Doc", "C:\Users\"), whose name starts
    /// with its last part.
    pub fn browse(&self, path: &str, limit: u32) -> Vec<Hit> {
        let home = dirs::home_dir();
        files::browse(path, home.as_deref(), self::limit(limit)).into_iter().map(|(p, dir)| files::hit(&p, dir, home.as_deref())).collect()
    }

    /// Opens a file or a folder with its default app.
    pub fn open(&self, path: &str) -> Res<()> {
        Ok(crate::platform::open_path(Path::new(path))?)
    }

    /// Shows a file in its folder, selected where the file manager can.
    pub fn reveal(&self, path: &str) -> Res<()> {
        let path = Path::new(path);
        if !path.exists() {
            return Err(Error::msg("It is no longer there."));
        }
        Ok(os::reveal(path)?)
    }

    /// Runs a command line in a new terminal window, which stays open after it.
    pub fn run(&self, command: &str) -> Res<()> {
        if command.trim().is_empty() {
            return Err(Error::msg("Type a command to run."));
        }
        os::terminal(command.trim()).map_err(|e| Error::msg(format!("Couldn't open a terminal: {e}")))
    }

    /// Locks, sleeps, signs out, restarts, shuts down, or empties the trash.
    pub fn system(&self, action: SystemAction) -> Res<()> {
        os::system(action).map_err(|e| Error::msg(format!("Couldn't do it: {e}")))
    }

    /// Opens an https link in the default browser.
    pub fn open_url(&self, url: &str) -> Res<()> {
        Ok(crate::platform::open_url(url)?)
    }
}

/// The language the user reads numbers in, as the system names it ("fr-FR" on Windows,
/// "fr_FR.UTF-8" on Linux); empty when it doesn't say.
pub fn locale() -> String {
    os::locale()
}

pub fn init(core: &Core) -> Res<Arc<Palette>> {
    let home = dirs::home_dir();
    let files = files::Index::new();
    files.set_roots(roots(&settings::current(core), home.as_deref()));
    let palette = core.manage(Palette { apps: Mutex::default(), files: Arc::clone(&files) });
    SettingsChanged::listen_any(core, move |SettingsChanged(settings)| files.set_roots(roots(settings, home.as_deref())));
    // Lists the apps now, so the palette's first opening finds them ready.
    let listing = Arc::clone(&palette);
    thread::Builder::new().name("palette-apps".into()).spawn(move || drop(listing.apps()))?;
    Ok(palette)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn indexes_home_and_added_folders_unless_turned_off() {
        let (home, shared) = if cfg!(windows) { (r"C:\Users\me", r"D:\shared") } else { ("/home/me", "/srv/shared") };
        let home = Path::new(home);
        let settings = json!({ "options": { "palette": { "folders": ["~/Work", shared, "relative", "", "~"] } } });
        assert_eq!(roots(&settings, Some(home)), [home.to_path_buf(), home.join("Work"), PathBuf::from(shared)]);
        assert_eq!(roots(&Value::Null, Some(home)), [home.to_path_buf()]);
        assert!(roots(&json!({ "options": { "palette": { "files": false } } }), Some(home)).is_empty());
    }

    #[test]
    fn limits_results() {
        assert_eq!((limit(0), limit(8), limit(500)), (1, 8, MAX_RESULTS as usize));
    }

    #[test]
    fn names_system_actions_in_camel_case() {
        assert_eq!(
            (SystemAction::ShutDown.id(), SystemAction::EmptyTrash.id(), SystemAction::Lock.id()),
            ("shutDown", "emptyTrash", "lock")
        );
    }

    #[test]
    fn refuses_what_it_cannot_do_in_words() {
        let palette = Palette { apps: Mutex::default(), files: files::Index::new() };
        assert_eq!(palette.launch("gone").unwrap_err().to_string(), "This app is no longer installed.");
        assert_eq!(palette.run("  ").unwrap_err().to_string(), "Type a command to run.");
        let missing = std::env::temp_dir().join(format!("ain-palette-missing-{}", std::process::id()));
        assert_eq!(palette.reveal(&missing.display().to_string()).unwrap_err().to_string(), "It is no longer there.");
        assert!(palette.open_url("http://example.com").is_err(), "https only");
        assert!(palette.files("anything", 10).is_empty(), "no folders, nothing indexed");
    }
}
