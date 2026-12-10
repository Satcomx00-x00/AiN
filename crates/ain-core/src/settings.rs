//! User settings: a JSON file in the app's config folder, broadcast to every listener on change,
//! plus launching at login.
//!
//! The file is kept as JSON, as saved: each reader takes what it knows from it and falls back to
//! its defaults, so a file written by another version still loads. A missing or unreadable file
//! reads as `null`.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde_json::Value;

use crate::{Core, Error, Event, Res};

const FILE: &str = "settings.json";
/// The name launching at login is registered under.
pub(crate) const APP_NAME: &str = "AiN";

/// The settings, as saved; sent to every listener after each save.
#[derive(Debug, Clone)]
pub struct SettingsChanged(pub Value);
impl Event for SettingsChanged {}

struct Store {
    path: PathBuf,
    /// Serializes writes so two quick saves can't interleave.
    lock: Mutex<()>,
}

pub fn read(path: &Path) -> Value {
    fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
}

/// Writes through a temporary file and a rename, so a crash never leaves half a file behind.
pub fn write(path: &Path, value: &Value) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(io::Error::other)?)?;
    fs::rename(&tmp, path)
}

/// The saved settings.
pub fn current(core: &Core) -> Value {
    core.try_state::<Store>().map_or(Value::Null, |store| read(&store.path))
}

/// One feature's saved option, e.g. `option(&settings, "dictation", "mode")`.
pub fn option<'a>(settings: &'a Value, feature: &str, key: &str) -> Option<&'a Value> {
    settings.get("options")?.get(feature)?.get(key)
}

/// Saves `value` as the settings and tells every listener.
pub fn set(core: &Core, value: Value) -> Res<()> {
    let store = core.state::<Store>()?;
    let _guard = store.lock.lock().unwrap_or_else(|e| e.into_inner());
    write(&store.path, &value)?;
    crate::net::follow(&value);
    SettingsChanged(value).emit(core);
    Ok(())
}

/// Changes the saved settings from a feature's backend (the cockpit remembering "always allow"),
/// then tells every listener, as a save from Settings does.
pub fn update(core: &Core, change: impl FnOnce(&mut Value)) -> Res<()> {
    let store = core.try_state::<Store>().ok_or(Error::WorkerGone)?;
    let _guard = store.lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut value = read(&store.path);
    change(&mut value);
    write(&store.path, &value)?;
    SettingsChanged(value).emit(core);
    Ok(())
}

/// Takes the settings window somewhere, e.g. "widgets:dictation": a section, then a widget's card.
#[derive(Debug, Clone)]
pub struct Navigate(pub String);
impl Event for Navigate {}

/// A place in the settings window: lowercase words, digits, `-` and `:`, then an URL-encoded
/// query after `?` (`page:notes?id=a%40b`).
pub fn valid_target(target: &str) -> bool {
    let (place, query) = target.split_once('?').unwrap_or((target, ""));
    !place.is_empty()
        && place.len() <= 64
        && place.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == ':')
        && query.len() <= 960
        && query.chars().all(|c| c.is_ascii_alphanumeric() || "-_.*+%=&".contains(c))
}

/// Asks the island to play a startup animation now, by its id: the Play button in Settings.
#[derive(Debug, Clone)]
pub struct PlayGreeting(pub String);
impl Event for PlayGreeting {}

/// A startup animation's id: 2–32 lowercase letters, digits or dashes, starting with a letter.
pub fn valid_greeting(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Plays the startup animation `id` on the island, e.g. "sparkle".
pub fn play_greeting(core: &Core, id: String) -> Res<()> {
    if !valid_greeting(&id) {
        return Err(Error::msg(format!("not a startup animation: {id:?}")));
    }
    PlayGreeting(id).emit(core);
    Ok(())
}

/// Asks the island to show a sample notification: the Test button in Settings → Notifications.
#[derive(Debug, Clone)]
pub struct TestNotification;
impl Event for TestNotification {}

/// Shows a sample notification on the island, as the notification settings have it.
pub fn test_notification(core: &Core) {
    TestNotification.emit(core);
}

/// This app's launch-at-login entry: the registry's Run key on Windows, an autostart desktop file
/// on Linux.
pub fn launcher() -> Res<auto_launch::AutoLaunch> {
    let failed = |e: &dyn std::fmt::Display| Error::msg(format!("launch at login: {e}"));
    let exe = std::env::current_exe()?;
    auto_launch::AutoLaunchBuilder::new().set_app_name(APP_NAME).set_app_path(&exe.display().to_string()).build().map_err(|e| failed(&e))
}

pub fn autostart() -> Res<bool> {
    launcher()?.is_enabled().map_err(|e| Error::msg(format!("launch at login: {e}")))
}

pub fn set_autostart(enabled: bool) -> Res<()> {
    let launcher = launcher()?;
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    result.map_err(|e| Error::msg(format!("launch at login: {e}")))
}

/// Starts keeping the settings, in the app's config folder.
pub fn init(core: &Core) {
    let path = core.paths().config.join(FILE);
    crate::net::follow(&read(&path));
    core.manage(Store { path, lock: Mutex::new(()) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_tolerates_a_missing_or_broken_file() {
        let dir = std::env::temp_dir().join(format!("island-settings-{}", std::process::id()));
        let path = dir.join(FILE);
        assert_eq!(read(&path), Value::Null);

        let value = serde_json::json!({ "version": 1, "general": { "openDelay": 200 } });
        write(&path, &value).unwrap();
        assert_eq!(read(&path), value);

        fs::write(&path, "{ not json").unwrap();
        assert_eq!(read(&path), Value::Null);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn greeting_ids_are_short_lowercase_words() {
        for ok in ["hello", "my-wave", "a1", &"a".repeat(32)] {
            assert!(valid_greeting(ok), "{ok}");
        }
        for bad in ["", "a", "Wave", "1wave", "-wave", "wa ve", "wave!", &"a".repeat(33)] {
            assert!(!valid_greeting(bad), "{bad}");
        }
    }

    #[test]
    fn accepts_only_plain_settings_targets() {
        for ok in [
            "widgets",
            "widgets:dictation",
            "widgets:cpu-alarm2",
            "page:notes",
            "page:cal?calendar=me%40gmail.com&event=abc_2026T09Z&n=a+b",
        ] {
            assert!(valid_target(ok), "{ok}");
        }
        let long = format!("page:x?q={}", "a".repeat(960));
        for bad in [
            "",
            "Widgets",
            "widgets/../x",
            "a b",
            "x#y",
            "widgets:<script>",
            &"a".repeat(65),
            "?a=b",
            "page:x?a=<b>",
            "page:x?a#b",
            "page:x?a b",
            "page:x?a=\"b\"",
            &long,
        ] {
            assert!(!valid_target(bad), "{bad}");
        }
    }

    #[test]
    fn reads_one_features_option() {
        let settings = serde_json::json!({ "options": { "dictation": { "mode": "hold" } } });
        assert_eq!(option(&settings, "dictation", "mode").and_then(Value::as_str), Some("hold"));
        assert_eq!(option(&settings, "media", "mode"), None);
        assert_eq!(option(&Value::Null, "dictation", "mode"), None);
    }
}
