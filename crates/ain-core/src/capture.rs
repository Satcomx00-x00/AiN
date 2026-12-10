//! Screen captures for "screen" commands: grab the monitor under the pointer for the overlay, and
//! save finished images as PNG files.

use std::{
    fs,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{Core, Error, Res};

/// One monitor's pixels, and where that monitor sits on the desktop, in physical pixels.
pub struct Capture {
    pub origin: (i32, i32),
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

/// Captures the monitor containing the desktop point (`x`, `y`).
pub fn capture_at(x: i32, y: i32) -> Res<Capture> {
    let fail = |e: xcap::XCapError| Error::msg(format!("screen capture: {e}"));
    let monitor = xcap::Monitor::from_point(x, y).map_err(fail)?;
    let image = monitor.capture_image().map_err(fail)?;
    Ok(Capture {
        origin: (monitor.x().map_err(fail)?, monitor.y().map_err(fail)?),
        size: (image.width(), image.height()),
        rgba: image.into_raw(),
    })
}

/// How long a capture may wait: on Wayland the desktop can first ask the user, with no time limit.
const CAPTURE_WAIT: Duration = Duration::from_secs(60);

/// What to tell the user when a capture failed, or got no answer in time (`error` is None). On
/// Wayland the desktop asks the user before an app may capture the screen, and xcap reports only
/// its last fallback's error ("Cannot find required wayland protocol") once that was refused.
pub fn explain(error: Option<&str>, wayland: bool) -> String {
    match error {
        None => "The desktop didn't answer in time. Allow AiN to take screenshots when it asks, then try again.".into(),
        Some(e) if wayland && e.contains("wayland protocol") => {
            "The desktop didn't let AiN capture the screen. Try again, and choose Allow when it asks.".into()
        }
        Some(e) => format!("Couldn't capture the screen: {e}"),
    }
}

/// Captures the monitor containing the desktop point (`x`, `y`), waiting at most `CAPTURE_WAIT`
/// for it; when it fails, why, in the user's terms: the overlay says it in place of a capture.
pub fn capture_or_explain(x: i32, y: i32) -> Result<Capture, String> {
    #[cfg(target_os = "linux")]
    let wayland = crate::platform::linux::wayland();
    #[cfg(not(target_os = "linux"))]
    let wayland = false;
    match crate::platform::within(CAPTURE_WAIT, move || capture_at(x, y)) {
        Some(Ok(shot)) => Ok(shot),
        failed => {
            let error = failed.and_then(Result::err).map(|e| e.to_string());
            eprintln!("island: capture failed: {}", error.as_deref().unwrap_or("no answer in time"));
            Err(explain(error.as_deref(), wayland))
        }
    }
}

/// Fallback name in UTC, "Screenshot 2026-10-14 at 23.05.07.png"; the editor normally proposes one in local time.
pub fn file_name(unix_secs: u64) -> String {
    let (days, secs) = (unix_secs / 86_400, unix_secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("Screenshot {year:04}-{month:02}-{day:02} at {:02}.{:02}.{:02}.png", secs / 3600, secs % 3600 / 60, secs % 60)
}

/// A name the editor proposed, if it is a plain `.png` file name (no folders, no reserved characters).
pub fn safe_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ok = name.len() <= 120
        && name.to_ascii_lowercase().ends_with(".png")
        && !name.starts_with('.')
        && !name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control());
    ok.then(|| name.to_string())
}

fn screenshots_dir(core: &Core) -> Res<PathBuf> {
    let base = core.paths().pictures().ok_or_else(|| Error::msg("no Pictures folder to save in"))?;
    Ok(base.join("AiN"))
}

/// Saves `png` to Pictures/AiN under the proposed name, if it is a safe one; returns the path.
pub fn save_png(core: &Core, png: &[u8], proposed: Option<&str>) -> Res<PathBuf> {
    let dir = screenshots_dir(core)?;
    fs::create_dir_all(&dir)?;
    let name =
        proposed.and_then(safe_name).unwrap_or_else(|| file_name(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())));
    let path = dir.join(name);
    fs::write(&path, png)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_a_failed_capture_in_user_terms() {
        let refused = "screen capture: Cannot find required wayland protocol";
        assert!(explain(Some(refused), true).contains("choose Allow"));
        assert!(explain(None, true).contains("didn't answer in time"));
        assert_eq!(explain(Some(refused), false), format!("Couldn't capture the screen: {refused}"));
        assert_eq!(explain(Some("Not found monitor"), true), "Couldn't capture the screen: Not found monitor");
    }

    #[test]
    fn saves_under_a_safe_name_only() {
        let root = std::env::temp_dir().join(format!("ain-capture-{}", std::process::id()));
        let core = Core::new(crate::Paths::under(&root));
        let Ok(saved) = save_png(&core, b"png", Some("../evil.png")) else { return };
        assert!(saved.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Screenshot ")));
        let _ = fs::remove_file(saved);
    }

    #[test]
    fn names_files_by_date_and_time() {
        assert_eq!(file_name(0), "Screenshot 1970-01-01 at 00.00.00.png");
        assert_eq!(file_name(1_792_019_107), "Screenshot 2026-10-14 at 23.05.07.png");
    }

    #[test]
    fn accepts_only_plain_png_names() {
        assert_eq!(safe_name("Screenshot 2026-10-14 at 23.05.07.png").as_deref(), Some("Screenshot 2026-10-14 at 23.05.07.png"));
        assert_eq!(safe_name("../evil.png"), None);
        assert_eq!(safe_name(r"C:\x.png"), None);
        assert_eq!(safe_name("notes.txt"), None);
        assert_eq!(safe_name(".png"), None);
    }

    #[test]
    #[ignore = "captures this machine's primary screen"]
    fn smoke_captures_a_monitor() {
        let c = capture_at(10, 10).expect("capture");
        assert_eq!(c.rgba.len(), (c.size.0 * c.size.1 * 4) as usize);
        println!("captured {}x{} at {:?}", c.size.0, c.size.1, c.origin);
    }
}
