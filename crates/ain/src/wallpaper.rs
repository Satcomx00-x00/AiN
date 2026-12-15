//! How bright the desktop wallpaper is where the island's wings go, so that their card can be a
//! little lighter on a dark desktop and darker on a bright one. Read from the wallpaper's own file, off the
//! main thread, and again whenever the file or the choice of file changes.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use gpui_kit::{App, Global};
use image::{
    ImageReader, RgbaImage,
    imageops::{self, FilterType},
};

/// How often the wallpaper is looked at again.
const EVERY: Duration = Duration::from_secs(30);
/// A wallpaper bigger than this isn't read: the answer isn't worth the wait.
const LARGEST: u64 = 96 * 1024 * 1024;
/// The wallpaper is shrunk to this before it is measured.
const SAMPLE: (u32, u32) = (64, 36);
/// Where the wings are over the screen, as fractions of its width (two bands) and of its height.
const BANDS: [(f32, f32); 2] = [(0.18, 0.42), (0.58, 0.82)];
const DEPTH: f32 = 0.2;

/// The last measure, 0 (black) to 1 (white); `None` while unknown, or where the wallpaper isn't a file.
#[derive(Clone, Default)]
struct Measured(Arc<Mutex<Option<f32>>>);

impl Global for Measured {}

/// The wallpaper's brightness behind the wings, if it is known.
pub fn brightness(cx: &App) -> Option<f32> {
    let measured = cx.try_global::<Measured>()?;
    *measured.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts watching the wallpaper.
pub fn init(cx: &mut App) {
    let measured = Measured::default();
    cx.set_global(measured.clone());
    cx.background_executor()
        .spawn(async move {
            let mut seen: Option<(PathBuf, Option<SystemTime>)> = None;
            loop {
                let now = current().map(|path| {
                    let stamp = std::fs::metadata(&path).and_then(|meta| meta.modified()).ok();
                    (path, stamp)
                });
                if now != seen {
                    let value = now.as_ref().and_then(|(path, _)| measure(path));
                    *measured.0.lock().unwrap_or_else(|e| e.into_inner()) = value;
                    seen = now;
                }
                std::thread::sleep(EVERY);
            }
        })
        .detach();
}

/// The brightness of the part of the picture the wings go over.
fn measure(path: &Path) -> Option<f32> {
    if std::fs::metadata(path).ok()?.len() > LARGEST {
        return None;
    }
    let picture = ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(brightness_of(&imageops::resize(&picture.into_rgba8(), SAMPLE.0, SAMPLE.1, FilterType::Triangle)))
}

/// The mean brightness, 0–1, of the wings' bands in the top of `picture`, a pixel counting as the
/// eye sees it: green most, then red, then blue.
fn brightness_of(picture: &RgbaImage) -> f32 {
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let (mut sum, mut count) = (0.0f32, 0.0f32);
    for y in 0..((height * DEPTH).ceil() as u32).min(picture.height()) {
        for (from, to) in BANDS {
            for x in (width * from) as u32..((width * to) as u32).min(picture.width()) {
                let [r, g, b, _] = picture.get_pixel(x, y).0;
                sum += (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b)) / 255.0;
                count += 1.0;
            }
        }
    }
    if count == 0.0 { 0.0 } else { sum / count }
}

/// The file the desktop's wallpaper is, where there is one (a plain color, or no answer, is none).
#[cfg(windows)]
fn current() -> Option<PathBuf> {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};

    let mut buffer = [0u16; 520];
    // SAFETY: the call writes at most as many UTF-16 units as it is told the buffer holds.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buffer.len() as u32,
            Some(buffer.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    let length = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
    (length > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..length])))
}

#[cfg(target_os = "linux")]
fn current() -> Option<PathBuf> {
    // GNOME names the picture in two keys, one for each of its color schemes.
    let ask = |schema: &str, key: &str| {
        let said = std::process::Command::new("gsettings").args(["get", schema, key]).output().ok()?;
        said.status.success().then(|| String::from_utf8_lossy(&said.stdout).trim().to_string())
    };
    let dark = ask("org.gnome.desktop.interface", "color-scheme").is_some_and(|scheme| scheme.contains("dark"));
    let key = if dark { "picture-uri-dark" } else { "picture-uri" };
    let uri = ask("org.gnome.desktop.background", key)?;
    from_uri(uri.trim_matches('\''))
}

/// The file a `file://` address names, its percent-encoded characters decoded.
#[cfg(any(target_os = "linux", test))]
fn from_uri(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%').then(|| path.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())).flatten();
        match escaped {
            Some(byte) => {
                decoded.push(byte);
                at += 3;
            }
            None => {
                decoded.push(bytes[at]);
                at += 1;
            }
        }
    }
    (!decoded.is_empty()).then(|| PathBuf::from(String::from_utf8_lossy(&decoded).into_owned()))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn current() -> Option<PathBuf> {
    None
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    fn picture(paint: impl Fn(u32, u32) -> [u8; 4]) -> RgbaImage {
        RgbaImage::from_fn(SAMPLE.0, SAMPLE.1, |x, y| Rgba(paint(x, y)))
    }

    #[test]
    fn a_white_picture_is_bright_and_a_black_one_is_not() {
        assert!(brightness_of(&picture(|_, _| [255, 255, 255, 255])) > 0.99);
        assert!(brightness_of(&picture(|_, _| [0, 0, 0, 255])) < 0.01);
    }

    #[test]
    fn only_the_top_beside_the_island_counts() {
        // Bright where the wings are (the top fifth, beside the middle), dark behind the island and under it.
        let wings = picture(|x, y| {
            let beside = (x as f32 / SAMPLE.0 as f32 - 0.5).abs() > 0.07;
            if y < 8 && beside { [255, 255, 255, 255] } else { [0, 0, 0, 255] }
        });
        assert!(brightness_of(&wings) > 0.99, "{}", brightness_of(&wings));
        let elsewhere =
            picture(|x, y| if y >= 9 || (x as f32 / SAMPLE.0 as f32 - 0.5).abs() < 0.05 { [255, 255, 255, 255] } else { [0, 0, 0, 255] });
        assert!(brightness_of(&elsewhere) < 0.01);
    }

    #[test]
    fn green_weighs_more_than_blue() {
        let green = brightness_of(&picture(|_, _| [0, 255, 0, 255]));
        let blue = brightness_of(&picture(|_, _| [0, 0, 255, 255]));
        assert!(green > 0.7 && blue < 0.1, "{green} {blue}");
    }

    #[test]
    fn reads_a_picture_address() {
        assert_eq!(from_uri("file:///home/me/Pictures/a%20b.jpg"), Some(PathBuf::from("/home/me/Pictures/a b.jpg")));
        assert_eq!(from_uri("file:///usr/share/backgrounds/x.png"), Some(PathBuf::from("/usr/share/backgrounds/x.png")));
        assert_eq!(from_uri("https://example.com/x.png"), None);
        assert_eq!(from_uri("file://"), None);
    }
}
