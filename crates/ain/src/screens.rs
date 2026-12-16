//! The screens the pill can sit on, as the system lists them now, and the one the settings pick:
//! the island, the toasts and the popups go there. The list is read again every two seconds, to
//! notice a screen plugged in, out or rearranged.

use std::{rc::Rc, time::Duration};

use ain_core::{
    Event,
    island::screens::{Monitor, Screen, ScreensChanged, describe, pick},
};
use gpui_kit::{App, BorrowAppContext, Bounds, Global, Pixels, PlatformDisplay, point, px, size};

use crate::app::Ain;

/// How often the screens are listed again.
const POLL: Duration = Duration::from_secs(2);

/// A rectangle of the desktop, in device pixels: left, top, width, height.
pub type Rect = (i32, i32, u32, u32);

/// A connected screen with the part of it windows may use (without the taskbar).
#[derive(Debug, Clone, PartialEq)]
struct Found {
    screen: Screen,
    work: Rect,
}

/// Where the chosen screen is, in device pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub bounds: Rect,
    /// The part of it windows may use.
    pub work: Rect,
    /// Device pixels per logical pixel there.
    pub scale: f32,
}

/// The screens connected when last listed.
#[derive(Default)]
pub struct Screens(Vec<Found>);

impl Global for Screens {}

fn found(cx: &App) -> Vec<Found> {
    let (monitors, primary, work) = os::monitors(cx);
    describe(&monitors, primary.and_then(|at| monitors.get(at)))
        .into_iter()
        .zip(work)
        .map(|(screen, work)| Found { screen, work })
        .collect()
}

/// The connected screens, for Settings to pick the pill's from; `ScreensChanged` says when they change.
pub fn connected(cx: &App) -> Vec<Screen> {
    cx.try_global::<Screens>().map(|screens| screens.0.iter().map(|found| found.screen.clone()).collect()).unwrap_or_default()
}

/// The screen everything goes on: the one picked in Settings while it is connected, else the primary.
pub fn place(cx: &App) -> Option<Place> {
    let screens = &cx.try_global::<Screens>()?.0;
    let listed: Vec<Screen> = screens.iter().map(|found| found.screen.clone()).collect();
    let wanted = cx.try_global::<Ain>().and_then(|ain| ain.settings.general.screen.clone());
    let chosen = screens.get(pick(&listed, wanted.as_deref())?)?;
    let Screen { x, y, width, height, scale, .. } = chosen.screen;
    Some(Place { bounds: (x, y, width, height), work: chosen.work, scale: scale as f32 })
}

/// Whether `display` (in GPUI's units) is the screen at `bounds` (in device pixels): the same
/// corner, once both are counted in the same unit.
fn same(display: (f32, f32, f32), bounds: Rect) -> bool {
    let (left, top, width) = display;
    if width <= 0.0 {
        return false;
    }
    let unit = bounds.2 as f32 / width;
    (left * unit - bounds.0 as f32).abs() < 2.0 && (top * unit - bounds.1 as f32).abs() < 2.0
}

/// GPUI's display for the chosen screen, to open a window on; the primary one when it isn't found.
pub fn display(cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    let chosen = place(cx).and_then(|place| {
        cx.displays().into_iter().find(|display| {
            let bounds = display.bounds();
            same((f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width)), place.bounds)
        })
    });
    chosen.or_else(|| cx.primary_display()).or_else(|| cx.displays().into_iter().next())
}

/// Where the screen at `chosen` is inside `whole`, the size of a GPUI display (in its units), when
/// that display is every screen at once: an X11 display is the whole X screen, so a window sized
/// to it stretches over all the monitors. `None` where `whole` already is one screen: the screens
/// are listed one by one (Wayland, Windows), or there is only one.
fn cut(whole: (f32, f32), screens: &[Rect], chosen: Rect) -> Option<(f32, f32, f32, f32)> {
    if screens.len() < 2 || whole.0 <= 0.0 || whole.1 <= 0.0 {
        return None;
    }
    let right = screens.iter().map(|screen| screen.0 + screen.2 as i32).max()?;
    let bottom = screens.iter().map(|screen| screen.1 + screen.3 as i32).max()?;
    // Device pixels per GPUI unit; the display is all the screens only if both sides agree on it.
    let unit = right as f32 / whole.0;
    if unit <= 0.0 || (bottom as f32 / whole.1 - unit).abs() > 0.02 * unit {
        return None;
    }
    Some((chosen.0 as f32 / unit, chosen.1 as f32 / unit, chosen.2 as f32 / unit, chosen.3 as f32 / unit))
}

/// Whether the app talks to an X server, whose one display is every monitor at once.
#[cfg(target_os = "linux")]
fn x11() -> bool {
    crate::island::x11()
}

#[cfg(not(target_os = "linux"))]
fn x11() -> bool {
    false
}

/// The chosen screen as a window should cover it, in GPUI's units, out of `whole` (the bounds of
/// the display opened on). On an X11 desktop with several monitors that display is all of them, and
/// the chosen screen is cut out of it; elsewhere it is `whole` itself.
pub fn area(cx: &App, whole: Bounds<Pixels>) -> Bounds<Pixels> {
    let (true, Some(screens), Some(place)) = (x11(), cx.try_global::<Screens>(), place(cx)) else { return whole };
    let listed: Vec<Rect> =
        screens.0.iter().map(|found| (found.screen.x, found.screen.y, found.screen.width, found.screen.height)).collect();
    let whole_size = (f32::from(whole.size.width), f32::from(whole.size.height));
    match cut(whole_size, &listed, place.bounds) {
        Some((x, y, width, height)) => Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
        None => whole,
    }
}

/// Lists the screens, then keeps the list current.
pub fn init(cx: &mut App) {
    let now = found(cx);
    cx.set_global(Screens(now));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            cx.update(|cx| {
                let now = found(cx);
                if cx.global::<Screens>().0 == now {
                    return;
                }
                ScreensChanged(now.iter().map(|found| found.screen.clone()).collect()).emit(&cx.global::<Ain>().services.core);
                cx.update_global::<Screens, _>(|screens, _| screens.0 = now);
            });
        }
    })
    .detach();
}

/// The picker's value for "the primary screen", which saves as no screen at all.
pub const PRIMARY: &str = "primary";

/// One choice of the screen picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    pub detail: String,
    pub badge: Option<&'static str>,
}

/// What a screen is called: its monitor's own name, or its id where the system knows none.
fn called(screen: &Screen) -> &str {
    if screen.label.is_empty() { &screen.id } else { &screen.label }
}

fn resolution(screen: &Screen) -> String {
    let scale = if screen.scale == 1.0 { String::new() } else { format!(" · {}%", (screen.scale * 100.0).round()) };
    format!("{} × {}{scale}", screen.width, screen.height)
}

/// The choices for the pill's screen: the primary (default), each connected screen, and the saved
/// one while it's unplugged.
pub fn choices(screens: &[Screen], chosen: Option<&str>) -> Vec<Choice> {
    let primary = screens.iter().find(|screen| screen.primary);
    let first = Choice {
        value: PRIMARY.into(),
        label: "Primary screen".into(),
        detail: primary.map_or("The system's main screen".into(), |primary| format!("Now {}", called(primary))),
        badge: None,
    };
    let connected = screens.iter().map(|screen| Choice {
        value: screen.id.clone(),
        label: called(screen).into(),
        detail: resolution(screen),
        badge: screen.primary.then_some("Primary"),
    });
    let away = chosen.filter(|chosen| !screens.iter().any(|screen| screen.id == *chosen)).map(|chosen| Choice {
        value: chosen.into(),
        label: chosen.into(),
        detail: "Not connected: the pill is on the primary screen until it's back".into(),
        badge: Some("Unplugged"),
    });
    std::iter::once(first).chain(connected).chain(away).collect()
}

/// What `general.screen` saves for a picker value.
pub fn setting(value: &str) -> Option<String> {
    (value != PRIMARY).then(|| value.to_string())
}

#[cfg(windows)]
mod os {
    use gpui_kit::App;
    use windows::{
        Win32::{
            Devices::Display::{
                DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
                DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED, DISPLAYCONFIG_PATH_INFO,
                DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
                GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
            },
            Foundation::{ERROR_SUCCESS, LPARAM, RECT},
            Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW},
            UI::{
                HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
                WindowsAndMessaging::MONITORINFOF_PRIMARY,
            },
        },
        core::BOOL,
    };

    use super::{Monitor, Rect};

    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector `monitors` passes, which outlives the enumeration.
        let handles = unsafe { &mut *(list.0 as *mut Vec<HMONITOR>) };
        handles.push(monitor);
        true.into()
    }

    fn text(wide: &[u16]) -> String {
        String::from_utf16_lossy(wide).trim_end_matches('\0').trim().to_string()
    }

    /// What each display device's monitor is called, by the device's name ("\\.\DISPLAY1"): the
    /// name the monitor gives itself ("DELL U2720Q"), which a laptop's own panel doesn't have.
    fn labels() -> Vec<(String, String)> {
        let (mut path_count, mut mode_count) = (0u32, 0u32);
        // SAFETY: the call writes the two counts it is given.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        // SAFETY: each buffer holds as many elements as its count says; the call fills them and
        // writes back how many it filled.
        let listed = unsafe {
            QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut path_count, paths.as_mut_ptr(), &mut mode_count, modes.as_mut_ptr(), None)
        };
        if listed != ERROR_SUCCESS {
            return Vec::new();
        }
        paths.truncate(path_count as usize);
        let mut labels = Vec::new();
        for path in &paths {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            // SAFETY: each header starts the structure whose size and kind it announces, which the call fills.
            let known =
                unsafe { DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0 };
            if !known {
                continue;
            }
            let built_in = [
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
                DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
            ]
            .contains(&target.outputTechnology);
            let name = text(&target.monitorFriendlyDeviceName);
            let label = if name.is_empty() && built_in { "Built-in display".to_string() } else { name };
            labels.push((text(&source.viewGdiDeviceName), label));
        }
        labels
    }

    fn rect(of: RECT) -> Rect {
        (of.left, of.top, (of.right - of.left).max(0) as u32, (of.bottom - of.top).max(0) as u32)
    }

    /// Every monitor (named as Windows names its display devices, "\\.\DISPLAY1", and called as
    /// it calls itself), which one is the primary, and each one's work area.
    pub fn monitors(_: &App) -> (Vec<Monitor>, Option<usize>, Vec<Rect>) {
        let labels = labels();
        let mut handles: Vec<HMONITOR> = Vec::new();
        // SAFETY: `each` only pushes to `handles`, which lives through the call.
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut handles as isize)) };
        let (mut monitors, mut primary, mut work) = (Vec::new(), None, Vec::new());
        for handle in handles {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            let (mut dpi, mut dpi_y) = (0, 0);
            // SAFETY: the calls read one monitor into the locals they are given; `info` starts
            // with the MONITORINFO its size field announces the longer form of.
            let known = unsafe {
                if !GetMonitorInfoW(handle, (&raw mut info).cast::<MONITORINFO>()).as_bool() {
                    continue;
                }
                GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y).is_ok()
            };
            let name = String::from_utf16_lossy(&info.szDevice).trim_end_matches('\0').to_string();
            let label = labels.iter().find(|(device, label)| *device == name && !label.is_empty()).map(|(_, label)| label.clone());
            let (bounds, usable) = (rect(info.monitorInfo.rcMonitor), rect(info.monitorInfo.rcWork));
            if info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0 {
                primary = Some(monitors.len());
            }
            monitors.push(Monitor {
                name: (!name.is_empty()).then_some(name),
                label,
                position: (bounds.0, bounds.1),
                size: (bounds.2, bounds.3),
                scale: if known && dpi > 0 { f64::from(dpi) / 96.0 } else { 1.0 },
            });
            work.push(usable);
        }
        (monitors, primary, work)
    }
}

#[cfg(target_os = "linux")]
mod os {
    use gpui_kit::App;
    use x11rb::{
        connection::Connection,
        protocol::{randr::ConnectionExt as _, xproto::ConnectionExt as _},
        rust_connection::RustConnection,
    };

    use super::{Monitor, Rect};
    use ain_core::island::screens::edid_name;

    /// The monitors as RandR lists them, named by their output ("DP-1") and called as their EDID
    /// says ("DELL U2720Q"), in the X server's pixels.
    fn x11() -> Option<(Vec<Monitor>, Option<usize>, Vec<Rect>)> {
        let (connection, screen) = RustConnection::connect(None).ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let listed = connection.randr_get_monitors(root, true).ok()?.reply().ok()?.monitors;
        let edid =
            connection.intern_atom(true, b"EDID").ok().and_then(|atom| atom.reply().ok()).map(|atom| atom.atom).filter(|atom| *atom != 0);
        let (mut monitors, mut primary, mut work) = (Vec::new(), None, Vec::new());
        for monitor in listed {
            let name = connection.get_atom_name(monitor.name).ok().and_then(|name| name.reply().ok());
            let name = name.map(|name| String::from_utf8_lossy(&name.name).into_owned()).filter(|name| !name.is_empty());
            // The EDID's first block, 128 bytes, counted in 4-byte units; of any type.
            let label = edid.zip(monitor.outputs.first()).and_then(|(edid, output)| {
                let block = connection.randr_get_output_property(*output, edid, 0u32, 0, 32, false, false).ok()?.reply().ok()?;
                edid_name(&block.data)
            });
            if monitor.primary {
                primary = Some(monitors.len());
            }
            let (position, size) = ((i32::from(monitor.x), i32::from(monitor.y)), (u32::from(monitor.width), u32::from(monitor.height)));
            monitors.push(Monitor { name, label, position, size, scale: 1.0 });
            work.push((position.0, position.1, size.0, size.1));
        }
        (!monitors.is_empty()).then_some((monitors, primary, work))
    }

    /// The monitors: RandR's on X11; under a Wayland compositor GPUI's displays, which have no name.
    pub fn monitors(cx: &App) -> (Vec<Monitor>, Option<usize>, Vec<Rect>) {
        if crate::island::x11()
            && let Some(listed) = x11()
        {
            return listed;
        }
        let main = cx.primary_display().map(|display| display.id());
        let (mut monitors, mut primary, mut work) = (Vec::new(), None, Vec::new());
        for display in cx.displays() {
            let bounds = display.bounds();
            let position = (f32::from(bounds.origin.x).round() as i32, f32::from(bounds.origin.y).round() as i32);
            let size = (f32::from(bounds.size.width).round() as u32, f32::from(bounds.size.height).round() as u32);
            if main == Some(display.id()) {
                primary = Some(monitors.len());
            }
            monitors.push(Monitor { name: None, label: None, position, size, scale: 1.0 });
            work.push((position.0, position.1, size.0, size.1));
        }
        (monitors, primary, work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(id: &str, primary: bool, scale: f64) -> Screen {
        Screen { id: id.into(), name: id.into(), label: id.into(), width: 2560, height: 1440, x: 0, y: 0, scale, primary }
    }

    #[test]
    fn calls_a_screen_by_its_monitors_name_and_saves_its_id() {
        let named = |id: &str, label: &str, primary| Screen { label: label.into(), ..screen(id, primary, 1.0) };
        let screens = [named(r"\\.\DISPLAY1", "DELL U2720Q", true), named(r"\\.\DISPLAY27", "", false)];
        assert_eq!(
            choices(&screens, Some(r"\\.\DISPLAY9")),
            [
                choice(PRIMARY, "Primary screen", "Now DELL U2720Q", None),
                choice(r"\\.\DISPLAY1", "DELL U2720Q", "2560 × 1440", Some("Primary")),
                choice(r"\\.\DISPLAY27", r"\\.\DISPLAY27", "2560 × 1440", None),
                choice(
                    r"\\.\DISPLAY9",
                    r"\\.\DISPLAY9",
                    "Not connected: the pill is on the primary screen until it's back",
                    Some("Unplugged")
                ),
            ]
        );
    }

    fn choice(value: &str, label: &str, detail: &str, badge: Option<&'static str>) -> Choice {
        Choice { value: value.into(), label: label.into(), detail: detail.into(), badge }
    }

    #[test]
    fn offers_the_primary_first_then_each_screen_with_its_resolution() {
        let (laptop, external) = (screen("Built-in", true, 2.0), screen("DELL U2720Q", false, 1.0));
        assert_eq!(
            choices(&[laptop, external], None),
            [
                choice(PRIMARY, "Primary screen", "Now Built-in", None),
                choice("Built-in", "Built-in", "2560 × 1440 · 200%", Some("Primary")),
                choice("DELL U2720Q", "DELL U2720Q", "2560 × 1440", None),
            ]
        );
    }

    #[test]
    fn keeps_an_unplugged_choice_listed_saying_where_the_pill_is_meanwhile() {
        let (laptop, external) = (screen("Built-in", true, 2.0), screen("DELL U2720Q", false, 1.0));
        let options = choices(std::slice::from_ref(&laptop), Some("DELL U2720Q"));
        assert_eq!(options.last().map(|last| (last.value.as_str(), last.badge)), Some(("DELL U2720Q", Some("Unplugged"))));
        assert_eq!(choices(&[laptop, external], Some("DELL U2720Q")).len(), 3);
    }

    #[test]
    fn works_with_no_screen_known_or_none_primary() {
        assert_eq!(choices(&[], None), [choice(PRIMARY, "Primary screen", "The system's main screen", None)]);
        assert_eq!(choices(&[screen("DELL U2720Q", false, 1.0)], None)[0].detail, "The system's main screen");
    }

    #[test]
    fn saves_the_primary_as_no_screen() {
        assert_eq!(setting(PRIMARY), None);
        assert_eq!(setting("DELL U2720Q"), Some("DELL U2720Q".into()));
    }

    #[test]
    fn cuts_the_chosen_monitor_out_of_an_x11_display_that_spans_them_all() {
        // Two monitors side by side: the X screen is 1600 + 1280 wide, 900 high, and GPUI's one display is all of it.
        let (left, right) = ((0, 0, 1600, 900), (1600, 0, 1280, 720));
        let screens = [left, right];
        assert_eq!(cut((2880.0, 900.0), &screens, left), Some((0.0, 0.0, 1600.0, 900.0)));
        assert_eq!(cut((2880.0, 900.0), &screens, right), Some((1600.0, 0.0, 1280.0, 720.0)));
        // At 200% the display counts half as many units: the monitor's rectangle shrinks the same.
        assert_eq!(cut((1440.0, 450.0), &screens, right), Some((800.0, 0.0, 640.0, 360.0)));
        // One above the other.
        let stacked = [(0, 0, 1920, 1080), (0, 1080, 1920, 1080)];
        assert_eq!(cut((1920.0, 2160.0), &stacked, stacked[1]), Some((0.0, 1080.0, 1920.0, 1080.0)));
    }

    #[test]
    fn leaves_a_display_that_already_is_one_screen_alone() {
        let screens = [(0, 0, 1600, 900), (1600, 0, 1280, 720)];
        // Wayland and Windows list the screens one by one: this display is the left monitor only.
        assert_eq!(cut((1600.0, 900.0), &screens, screens[0]), None);
        assert_eq!(cut((1280.0, 720.0), &screens, screens[1]), None);
        // A single monitor, and a display that says nothing.
        assert_eq!(cut((1920.0, 1080.0), &[(0, 0, 1920, 1080)], (0, 0, 1920, 1080)), None);
        assert_eq!(cut((0.0, 0.0), &screens, screens[0]), None);
    }

    #[test]
    fn finds_a_screen_among_the_displays_whatever_their_unit() {
        // A 4K screen at 150% to the right of a 1080p one: GPUI counts it in its own logical pixels.
        assert!(same((1920.0 / 1.5, 0.0, 2560.0), (1920, 0, 3840, 2160)));
        assert!(same((0.0, 0.0, 1920.0), (0, 0, 1920, 1080)));
        assert!(!same((0.0, 0.0, 1920.0), (1920, 0, 3840, 2160)));
        assert!(!same((0.0, 0.0, 0.0), (0, 0, 1920, 1080)));
    }
}
