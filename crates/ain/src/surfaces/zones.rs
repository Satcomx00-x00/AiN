//! The zones overlay. It draws what the zones feature sends: during a drag, the zones of the screen
//! under the pointer, the one it's over lit up, in a window that takes neither the focus nor the
//! clicks; as the picker, numbered zones to click or type, ←/→ for another screen, Esc (or a click
//! beside them) to cancel, in a window that has the focus.

use ain_core::features::zones::{OverlayChanged, Rect};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Bounds, BoxShadow, Context, DisplayId, Entity, FocusHandle, FontWeight, Global, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, hsla, point, prelude::FluentBuilder, px, size,
};

use super::{digit, native};
use crate::{
    app::Ain,
    ui::{color, faded, mix},
};

/// The overlay's text, on any accent.
const FG: u32 = 0xf5f5f7;

/// One of the overlay's two windows.
#[derive(Default)]
enum Slot {
    #[default]
    Closed,
    /// Asked for; once it is up it shows whatever the zones want by then.
    Opening,
    Open(Shown),
}

#[derive(Clone)]
struct Shown {
    window: AnyWindowHandle,
    view: Entity<Overlay>,
    /// The work area it covers, in physical pixels.
    area: Rect,
    /// Whether it is on screen, rather than hidden until the next drag.
    visible: bool,
}

/// The overlay's windows: the one a drag shows, and the picker's. They differ in how they take
/// the focus and the clicks, which a window is given when it opens.
#[derive(Default)]
struct Windows {
    drag: Slot,
    picker: Slot,
}

impl Global for Windows {}

fn slot(cx: &mut App, picking: bool) -> &mut Slot {
    let windows = cx.default_global::<Windows>();
    if picking { &mut windows.picker } else { &mut windows.drag }
}

/// Follows what the zones feature wants shown, for the life of the app.
pub fn init(cx: &mut App) {
    let changes = cx.global::<Ain>().services.core.watch::<OverlayChanged>();
    cx.spawn(async move |cx| {
        while let Ok(mut content) = changes.recv().await {
            // A drag sends many: only the last is worth drawing.
            while let Ok(newer) = changes.try_recv() {
                content = newer;
            }
            cx.update(|cx| present(cx, &content));
        }
    })
    .detach();
}

/// Brings the windows in line with `content`: the one it is for covers its screen and draws it,
/// the other goes.
fn present(cx: &mut App, content: &OverlayChanged) {
    for picking in [!content.picking, content.picking] {
        let wanted = content.area.filter(|_| content.picking == picking);
        match (std::mem::take(slot(cx, picking)), wanted) {
            (Slot::Opening, _) => *slot(cx, picking) = Slot::Opening,
            (Slot::Closed, None) => {}
            (Slot::Closed, Some(area)) => open(cx, picking, area, content.unit),
            (Slot::Open(shown), None) => *slot(cx, picking) = put_away(cx, shown, picking),
            (Slot::Open(shown), Some(area)) => {
                let drawn = shown.window.update(cx, |_, window, cx| {
                    shown.view.update(cx, |overlay, cx| overlay.draw(content.clone(), cx));
                    if shown.area != area || !shown.visible {
                        os::place(window, cx, area, !shown.visible);
                    }
                });
                match drawn {
                    Ok(()) => *slot(cx, picking) = Slot::Open(Shown { area, visible: true, ..shown }),
                    // The window is gone (the system closed it): make another.
                    Err(_) => open(cx, picking, area, content.unit),
                }
            }
        }
    }
}

/// Takes a window off the screen: a drag's is hidden where it can be, to come back at once; the
/// picker's is closed.
fn put_away(cx: &mut App, shown: Shown, picking: bool) -> Slot {
    let hidden = shown.window.update(cx, |_, window, cx| {
        shown.view.update(cx, |overlay, cx| overlay.leave(cx));
        if !picking && native::hide(window) {
            return true;
        }
        window.remove_window();
        false
    });
    match hidden {
        Ok(true) => Slot::Open(Shown { visible: false, ..shown }),
        _ => Slot::Closed,
    }
}

/// The screen (`x`, `y`, `width`, `height` as GPUI counts them) a work area is on, when `unit`
/// physical pixels make one of that screen's.
fn display_at(screens: &[(f32, f32, f32, f32)], area: &Rect, unit: f32) -> Option<usize> {
    let (x, y) = area.center();
    let (x, y) = (x as f32 / unit, y as f32 / unit);
    screens.iter().position(|screen| x >= screen.0 && x < screen.0 + screen.2 && y >= screen.1 && y < screen.1 + screen.3)
}

/// Where a window covering `area` opens: on which screen, and its bounds as GPUI counts them.
fn placement(cx: &App, area: &Rect, unit: f64) -> (Option<DisplayId>, Bounds<Pixels>) {
    let unit = if unit > 0.0 { unit as f32 } else { 1.0 };
    let displays = cx.displays();
    let screens: Vec<(f32, f32, f32, f32)> = displays
        .iter()
        .map(|display| {
            let bounds = display.bounds();
            (f32::from(bounds.origin.x), f32::from(bounds.origin.y), f32::from(bounds.size.width), f32::from(bounds.size.height))
        })
        .collect();
    let display = display_at(&screens, area, unit).and_then(|at| displays.get(at)).map(|display| display.id());
    let logical = |physical: i32| px(physical as f32 / unit);
    (display, Bounds::new(point(logical(area.x), logical(area.y)), size(logical(area.w), logical(area.h))))
}

fn open(cx: &mut App, picking: bool, area: Rect, unit: f64) {
    *slot(cx, picking) = Slot::Opening;
    let (display_id, bounds) = placement(cx, &area, unit);
    let options = WindowOptions {
        titlebar: None,
        focus: picking,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        app_id: Some("dev.satcom.ain".into()),
        // The zones light up under the pointer while another window has the focus: see the island's options.
        inactive_frame_interval: None,
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        native::bare(window);
        // Exactly over the work area, whatever frame the system gives the window.
        os::place(window, cx, area, false);
        if !picking {
            os::pass_clicks(window);
        }
        let view = cx.new(|cx| Overlay::new(picking, window, cx));
        *slot(cx, picking) = Slot::Open(Shown { window: window.window_handle(), view: view.clone(), area, visible: true });
        view
    });
    cx.spawn(async move |cx| match opened.await {
        Ok(window) => cx.update(|cx| {
            if picking {
                let _ = window.update(cx, |overlay, window, cx| {
                    window.activate_window();
                    os::focus(window);
                    window.focus(&overlay.focus, cx);
                });
            }
            // What the zones want may have changed while the window was on its way.
            let now = cx.global::<Ain>().services.zones.overlay();
            present(cx, &now);
        }),
        Err(e) => {
            eprintln!("ain: couldn't open the zones overlay: {e}");
            cx.update(|cx| *slot(cx, picking) = Slot::Closed);
        }
    })
    .detach();
}

/// What the picker's hint line says.
pub fn hint(content: &OverlayChanged) -> String {
    let count = content.zones.len();
    let pick = if count > 1 { format!("Press 1–{count} or click a zone") } else { "Press 1 or click the zone".to_string() };
    let screens =
        if content.screens > 1 { format!(" · ← → screen {} of {}", content.screen + 1, content.screens) } else { String::new() };
    format!("{pick}{screens} · Esc to cancel")
}

/// What a key or a click asks of the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The zone at this index, from 0.
    Snap(u32),
    /// This many screens on (negative: back).
    Screen(i32),
    Cancel,
}

/// What a key asks for while `content` is shown: nothing during a drag; as the picker, a zone's
/// number, ←/→ or Tab/Shift+Tab for another screen, Esc to cancel. Other keys are left alone.
pub fn choice(content: &OverlayChanged, key: &str, shift: bool) -> Option<Choice> {
    if !content.picking {
        return None;
    }
    if let Some(digit) = digit(key) {
        return (digit <= content.zones.len()).then_some(Choice::Snap(digit as u32 - 1));
    }
    match key {
        "right" => Some(Choice::Screen(1)),
        "left" => Some(Choice::Screen(-1)),
        "tab" => Some(Choice::Screen(if shift { -1 } else { 1 })),
        "escape" => Some(Choice::Cancel),
        _ => None,
    }
}

/// A zone's fill: stronger when it is lit up.
fn fill(accent: u32, lit: bool) -> Hsla {
    faded(accent, if lit { 0.42 } else { 0.16 })
}

/// A zone's border: the accent itself when lit up, a little lighter and see-through otherwise.
fn edge(accent: u32, lit: bool) -> Hsla {
    if lit {
        return color(accent);
    }
    let mut edge = mix(0xffffff, accent, 0.125);
    edge.a = 0.8;
    edge
}

/// How many of the window's pixels make one of the pixels the zones are counted in.
fn factor(unit: f64, window_scale: f32) -> f32 {
    if unit > 0.0 && window_scale > 0.0 { unit as f32 / window_scale } else { 1.0 }
}

pub struct Overlay {
    content: OverlayChanged,
    /// Whether this is the picker's window, rather than a drag's.
    picker: bool,
    focus: FocusHandle,
    /// The window is on its way out: losing the focus then cancels nothing.
    leaving: bool,
}

impl Overlay {
    fn new(picker: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        if picker {
            window.focus(&focus, cx);
            // Going to another window cancels the picker, leaving the focus there. Only once it
            // had the focus: a window that is still on its way up isn't being left.
            let mut was_active = false;
            cx.observe_window_activation(window, move |overlay, window, cx| {
                if window.is_window_active() {
                    was_active = true;
                } else if std::mem::take(&mut was_active) && overlay.content.picking && !overlay.leaving {
                    ask(cx, |zones| zones.cancel(false));
                }
            })
            .detach();
        }
        // The zones take the accent color chosen in Settings.
        cx.observe_global::<Ain>(|_, cx| cx.notify()).detach();
        let mut overlay = Self { content: OverlayChanged::default(), picker, focus, leaving: false };
        overlay.content = overlay.fitting(cx.global::<Ain>().services.zones.overlay());
        overlay
    }

    /// `content` if it is this window's to draw, else nothing.
    fn fitting(&self, content: OverlayChanged) -> OverlayChanged {
        if content.picking == self.picker { content } else { OverlayChanged::default() }
    }

    fn draw(&mut self, content: OverlayChanged, cx: &mut Context<Self>) {
        self.content = self.fitting(content);
        self.leaving = false;
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        self.leaving = true;
        cx.notify();
    }

    fn act(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if !self.content.picking {
            return;
        }
        ask(cx, |zones| match choice {
            Choice::Snap(zone) => zones.snap(zone),
            Choice::Screen(by) => zones.screen(by),
            Choice::Cancel => zones.cancel(true),
        });
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if let Some(choice) = choice(&self.content, &keystroke.key, keystroke.modifiers.shift) {
            cx.stop_propagation();
            self.act(choice, cx);
        }
    }
}

fn ask(cx: &App, what: impl FnOnce(&ain_core::features::zones::Zones) -> ain_core::Res<()>) {
    if let Err(e) = what(&cx.global::<Ain>().services.zones) {
        eprintln!("ain: zones: {e}");
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = cx.global::<Ain>().palette.accent;
        let picking = self.content.picking;
        let scale = factor(self.content.unit, window.scale_factor());
        let zones: Vec<_> = self
            .content
            .zones
            .iter()
            .enumerate()
            .map(|(at, zone)| {
                let lit = self.content.lit.contains(&(at as u32));
                let number = div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_w(px(44.0))
                    .h(px(44.0))
                    .px(px(12.0))
                    .rounded(px(22.0))
                    .bg(hsla(0.0, 0.0, 0.0, 0.45))
                    .text_size(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(!picking && !lit, |number| number.opacity(0.7))
                    .child(SharedString::from((at + 1).to_string()));
                div()
                    .id(("zone", at))
                    .absolute()
                    .left(px(zone.x as f32 * scale))
                    .top(px(zone.y as f32 * scale))
                    .w(px(zone.w as f32 * scale))
                    .h(px(zone.h as f32 * scale))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.0))
                    .border_2()
                    .border_color(edge(accent, lit))
                    .bg(fill(accent, lit))
                    .when(picking, |zone| {
                        zone.cursor_pointer().hover(|zone| zone.bg(faded(accent, 0.32))).on_click(cx.listener(move |overlay, _, _, cx| {
                            cx.stop_propagation();
                            overlay.act(Choice::Snap(at as u32), cx);
                        }))
                    })
                    .child(number)
            })
            .collect();
        let line = picking.then(|| {
            let pill = div()
                .px(px(14.0))
                .py(px(8.0))
                .rounded_full()
                .bg(gpui_kit::rgba(0x141416eb))
                .shadow(vec![BoxShadow {
                    color: hsla(0.0, 0.0, 0.0, 0.6),
                    offset: point(px(0.0), px(8.0)),
                    blur_radius: px(24.0),
                    spread_radius: px(-8.0),
                    inset: false,
                }])
                .text_size(px(12.5))
                .whitespace_nowrap()
                .child(hint(&self.content));
            div().absolute().left_0().right_0().bottom(px(28.0)).flex().justify_center().child(pill)
        });
        div()
            .id("zones")
            .relative()
            .size_full()
            .text_size(px(13.0))
            .text_color(color(FG))
            .track_focus(&self.focus)
            // The picker dims the screen a little, so its zones stand out; a click beside them cancels it.
            .when(picking, |root| {
                root.bg(hsla(0.0, 0.0, 0.0, 0.22))
                    .on_key_down(cx.listener(Self::key))
                    .on_click(cx.listener(|overlay, _, _, cx| overlay.act(Choice::Cancel, cx)))
            })
            .children(zones)
            .children(line)
    }
}

#[cfg(windows)]
mod os {
    use ain_core::features::zones::Rect;
    use gpui_kit::{App, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT},
    };

    use crate::surfaces::native;

    /// Makes the window cover exactly `area`, in physical pixels, and shows it again if it was
    /// hidden (`reveal`): once what runs now is done, so the window hears of its new size.
    pub fn place(window: &mut Window, cx: &mut App, area: Rect, reveal: bool) {
        native::cover_later(window, cx, (area.x, area.y), (area.w.max(1) as u32, area.h.max(1) as u32), reveal);
    }

    /// Lets every click through to what is under the window, which never takes the focus either:
    /// the window being dragged keeps both.
    pub fn pass_clicks(window: &mut Window) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::Win32(raw) = handle.as_raw() else { return };
        let hwnd = HWND(raw.hwnd.get() as *mut _);
        let bits = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0) as isize;
        // SAFETY: reads and rewrites the extended style of this process's own window.
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | bits);
        }
    }

    /// Activating the window is enough here.
    pub fn focus(_: &mut Window) {}
}

/// On X11 (GNOME's Wayland too, through XWayland) the overlay is an unmanaged window: the window
/// manager neither places it nor gives it the keyboard, so both are asked of the X server.
#[cfg(target_os = "linux")]
mod os {
    use ain_core::features::zones::Rect;
    use gpui_kit::{App, Window};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        connection::Connection,
        protocol::{
            shape::{ConnectionExt as _, SK, SO},
            xproto::{ClipOrdering, ConfigureWindowAux, ConnectionExt as _, InputFocus},
        },
        rust_connection::RustConnection,
    };

    /// Runs `request` on the X11 window behind `window`, if it is one. Each request is checked,
    /// which waits for the server's answer: one it refuses would otherwise fail unseen.
    fn with_x11(window: &Window, what: &str, request: impl FnOnce(&RustConnection, u32) -> Result<(), String>) {
        let id = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Xcb(handle)) => handle.window.get(),
            Ok(RawWindowHandle::Xlib(handle)) => match u32::try_from(handle.window) {
                Ok(id) => id,
                Err(_) => return,
            },
            _ => return,
        };
        let done = RustConnection::connect(None).map_err(|e| e.to_string()).and_then(|(connection, _)| {
            request(&connection, id)?;
            connection.flush().map_err(|e| e.to_string())
        });
        if let Err(e) = done {
            eprintln!("ain: zones: couldn't {what} the overlay: {e}");
        }
    }

    /// Makes the window cover exactly `area`, in physical pixels. A window is never hidden here,
    /// so there is none to show again.
    pub fn place(window: &mut Window, _: &mut App, area: Rect, _reveal: bool) {
        with_x11(window, "place", |connection, id| {
            let to = ConfigureWindowAux::new().x(area.x).y(area.y).width(area.w.max(1) as u32).height(area.h.max(1) as u32);
            connection.configure_window(id, &to).map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())
        });
    }

    /// Lets every click through to what is under the window: an empty input shape.
    pub fn pass_clicks(window: &mut Window) {
        with_x11(window, "shape", |connection, id| {
            let asked = connection.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &[]);
            asked.map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())
        });
    }

    /// Gives the window the keyboard.
    pub fn focus(window: &mut Window) {
        with_x11(window, "focus", |connection, id| {
            let asked = connection.set_input_focus(InputFocus::POINTER_ROOT, id, x11rb::CURRENT_TIME);
            asked.map_err(|e| e.to_string())?.check().map_err(|e| e.to_string())
        });
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os {
    use ain_core::features::zones::Rect;
    use gpui_kit::{App, Window};

    pub fn place(_: &mut Window, _: &mut App, _: Rect, _: bool) {}
    pub fn pass_clicks(_: &mut Window) {}
    pub fn focus(_: &mut Window) {}
}

#[cfg(test)]
mod tests {
    use ain_core::features::zones::Zone;

    use super::*;

    fn zones() -> Vec<Zone> {
        [10.0, 320.0, 630.0].map(|x| Zone { x, y: 10.0, w: 300.0, h: 400.0 }).to_vec()
    }

    fn picker() -> OverlayChanged {
        OverlayChanged { zones: zones(), picking: true, screens: 1, ..OverlayChanged::default() }
    }

    #[test]
    fn ignores_keys_during_a_drag() {
        let drag = OverlayChanged { picking: false, ..picker() };
        assert_eq!(["1", "right", "tab", "escape"].map(|key| choice(&drag, key, false)), [None; 4]);
    }

    #[test]
    fn as_the_picker_snaps_to_the_zone_typed() {
        let picker = picker();
        assert_eq!(choice(&picker, "2", false), Some(Choice::Snap(1)));
        assert_eq!(choice(&picker, "3", false), Some(Choice::Snap(2)));
        assert_eq!(choice(&picker, "9", false), None, "there is no ninth zone");
        // A layout that keeps its digits under Shift.
        assert_eq!(choice(&picker, "&", false), Some(Choice::Snap(0)));
    }

    #[test]
    fn as_the_picker_moves_between_screens_and_cancels_on_esc() {
        let picker = OverlayChanged { screens: 2, ..picker() };
        assert_eq!(choice(&picker, "right", false), Some(Choice::Screen(1)));
        assert_eq!(choice(&picker, "left", false), Some(Choice::Screen(-1)));
        assert_eq!(choice(&picker, "escape", false), Some(Choice::Cancel));
    }

    #[test]
    fn as_the_picker_moves_between_screens_on_tab_and_shift_tab_and_leaves_other_keys_alone() {
        let picker = OverlayChanged { screens: 2, ..picker() };
        assert_eq!(choice(&picker, "tab", false), Some(Choice::Screen(1)));
        assert_eq!(choice(&picker, "tab", true), Some(Choice::Screen(-1)));
        assert_eq!(choice(&picker, "a", false), None);
    }

    #[test]
    fn says_how_to_pick_with_the_screens_when_there_are_several() {
        let base = OverlayChanged { screen: 1, screens: 3, ..picker() };
        assert_eq!(hint(&base), "Press 1–3 or click a zone · ← → screen 2 of 3 · Esc to cancel");
        let one = OverlayChanged { zones: zones()[..1].to_vec(), ..picker() };
        assert_eq!(hint(&one), "Press 1 or click the zone · Esc to cancel");
    }

    #[test]
    fn draws_the_zones_in_the_accent_color_lighting_the_ones_under_the_pointer() {
        let accent = 0xff2d55;
        assert_eq!(edge(accent, true), color(accent));
        assert_eq!((fill(accent, false).a, fill(accent, true).a), (0.16, 0.42));
        assert_eq!(edge(accent, false).a, 0.8);
        assert_ne!(fill(accent, true), fill(0x0a84ff, true));
    }

    #[test]
    fn draws_the_zones_where_they_go_whatever_the_windows_scale() {
        assert_eq!(factor(2.0, 2.0), 1.0);
        assert_eq!(factor(2.0, 1.0), 2.0, "a window that counts in physical pixels");
        assert_eq!(factor(0.0, 1.5), 1.0, "nothing to draw yet");
    }

    #[test]
    fn opens_on_the_screen_the_work_area_is_on() {
        // A plain screen, then one at 150% to its right, as GPUI counts them.
        let screens = [(0.0, 0.0, 1920.0, 1080.0), (1280.0, 0.0, 1706.6666, 960.0)];
        assert_eq!(display_at(&screens, &Rect::new(0, 0, 1920, 1040), 1.0), Some(0));
        assert_eq!(display_at(&screens, &Rect::new(1920, 0, 2560, 1400), 1.5), Some(1));
        assert_eq!(display_at(&screens, &Rect::new(-5000, 0, 100, 100), 1.0), None);
    }
}
