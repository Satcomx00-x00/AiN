//! Feasibility spike: the island as a native GPUI window (transparent, undecorated, on top,
//! unfocused, taking input only where the pill is drawn).
use std::time::Duration;

use gpui_kit::{
    App, Bounds, Context, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, prelude::*, px, rgb,
    size, white,
};

const CANVAS: (f32, f32) = (520., 220.);
const PILL: (f32, f32) = (200., 32.);
const OPEN: (f32, f32) = (480., 188.);

static IS_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn top() -> f32 {
    std::env::var("AIN_SPIKE_Y").ok().and_then(|y| y.parse().ok()).unwrap_or(0.)
}

/// Windows: no tint, no shadow, and clicks fall through wherever the cursor is off the pill.
#[cfg(windows)]
fn go_native(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Dwm::{DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute},
        System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
        UI::WindowsAndMessaging::*,
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(raw) = handle.as_raw() else { return };
    let hwnd = HWND(raw.hwnd.get() as *mut _);
    #[repr(C)]
    struct Accent(u32, u32, u32, u32);
    #[repr(C)]
    struct Data(u32, *mut Accent, usize);
    unsafe {
        let policy = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, (&raw const policy).cast(), 4);
        if let Ok(user32) = GetModuleHandleA(windows::core::s!("user32.dll"))
            && let Some(set) = GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute"))
        {
            let set: unsafe extern "system" fn(HWND, *mut Data) -> i32 = std::mem::transmute(set);
            let mut accent = Accent(0, 0, 0, 0);
            set(hwnd, &mut Data(0x13, &mut accent, 16));
        }
    }
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        let hwnd = HWND(hwnd as *mut _);
        let mut through = false;
        loop {
            std::thread::sleep(Duration::from_millis(16));
            let (mut cursor, mut rect) = (POINT::default(), RECT::default());
            unsafe {
                if GetCursorPos(&mut cursor).is_err() || GetWindowRect(hwnd, &mut rect).is_err() {
                    continue;
                }
                let scale = (rect.right - rect.left) as f32 / CANVAS.0;
                let (w, h) = if IS_OPEN.load(std::sync::atomic::Ordering::Relaxed) { OPEN } else { PILL };
                let (w, h) = ((w + 12.) * scale, (h + 6.) * scale);
                let left = rect.left as f32 + ((rect.right - rect.left) as f32 - w) / 2.;
                let (x, y) = (cursor.x as f32, cursor.y as f32);
                let inside = x >= left && x < left + w && y >= rect.top as f32 && y < rect.top as f32 + h;
                if inside == through {
                    through = !inside;
                    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    let bits = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, if through { style | bits } else { style & !bits });
                }
            }
        }
    });
}
#[cfg(not(windows))]
fn go_native(_: &Window) {}

struct Island {
    open: bool,
}

impl Island {
    fn shape(&self) -> (f32, f32) {
        if self.open { OPEN } else { PILL }
    }
}

impl Render for Island {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (w, h) = self.shape();
        let left = (CANVAS.0 - w) / 2.;
        // The window never moves or resizes: only the pill's area takes the pointer.
        window.set_input_region(Some(&[Bounds::new(point(px(left), px(0.)), size(px(w), px(h)))]));
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        div().size_full().flex().justify_center().child(
            div()
                .id("island")
                .w(px(w))
                .h(px(h))
                .bg(rgb(0x000000))
                .rounded_b(px(if self.open { 24. } else { 16. }))
                .flex()
                .items_center()
                .justify_center()
                .text_color(white())
                .text_size(px(13.))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.open = *hovered;
                    IS_OPEN.store(this.open, std::sync::atomic::Ordering::Relaxed);
                    cx.notify();
                }))
                .child(format!("{:02}:{:02}:{:02}", (clock / 3600) % 24, (clock / 60) % 60, clock % 60)),
        )
    }
}

fn main() {
    gpui_kit::application().run(|cx: &mut App| {
        let display = cx.primary_display().map(|d| d.bounds());
        let x = display.map_or(px(0.), |b| b.origin.x + (b.size.width - px(CANVAS.0)) / 2.);
        cx.open_window(
            WindowOptions {
                titlebar: None,
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                kind: WindowKind::PopUp,
                window_background: WindowBackgroundAppearance::Transparent,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(x, px(top())), size(px(CANVAS.0), px(CANVAS.1))))),
                ..Default::default()
            },
            |window, cx| {
                go_native(window);
                cx.new(|cx: &mut Context<Island>| {
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor().timer(Duration::from_secs(1)).await;
                            if this.update(cx, |_, cx| cx.notify()).is_err() {
                                break;
                            }
                        }
                    })
                    .detach();
                    Island { open: false }
                })
            },
        )
        .detach_and_log_err(cx);
    });
}
