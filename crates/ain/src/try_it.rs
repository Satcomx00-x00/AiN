//! For looking at the app, and checking it, without a person at the keyboard (debug builds only;
//! see `AIN_TRY_FIXTURES` and `AIN_TRY_SHOT` in the README).
//!
//! `AIN_TRY_FIXTURES` is a comma-separated list of what to put in the running app, from the
//! third second on:
//! - `notes`: four notifications from three apps, so the overview has something to group;
//! - `heard`: three lines of transcript, so the overview shows its Heard panel;
//! - `update` and `updating`: the updater says a newer version is out, or is being downloaded;
//! - `wish-timer`: the Focus panel's ring asks for a new countdown, as a click on it would: the
//!   overview, if it is up, opens its dialog for one;
//! - `dnd`: checks, with the real services and no window, that a focus keeps the notifications
//!   quiet and lets them go again. It prints a line per check and exits 0, or 1 if one failed.
//!
//! `AIN_TRY_SHOT=<file.png>` writes a picture of the overview, five seconds after the start, and
//! exits (Windows only for now). It is what the window itself paints: nothing of the screen under
//! it, and the see-through parts stay see-through. With the overview not up, it says so and exits 1.

#[cfg(debug_assertions)]
mod on {
    use std::{process, time::Duration};

    use ain_core::{
        Event,
        features::transcript::{Line, LinesChanged},
        notifications::{Notice, NoticeEvent, Source, Urgency},
    };
    use gpui_kit::App;

    use crate::{
        app::Ain,
        focus,
        widgets::timer::{self, State},
    };

    pub fn at_start(cx: &mut App) {
        let wanted = std::env::var("AIN_TRY_FIXTURES").unwrap_or_default();
        let wanted: Vec<String> = wanted.split(',').map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect();
        for name in &wanted {
            if !["notes", "heard", "update", "updating", "wish-timer", "dnd"].contains(&name.as_str()) {
                eprintln!("ain: AIN_TRY_FIXTURES names no fixture: {name}");
            }
        }
        if !wanted.is_empty() {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                for name in &wanted {
                    match name.as_str() {
                        "notes" => cx.update(notes),
                        "heard" => cx.update(heard),
                        "update" | "updating" => cx.update(|cx| update(cx, name == "updating")),
                        "wish-timer" => cx.update(|cx| crate::panel::wish(cx, crate::panel::Wish::Timer)),
                        "dnd" => dnd(cx).await,
                        _ => {}
                    }
                }
            })
            .detach();
        }
        if let Some(file) = std::env::var_os("AIN_TRY_SHOT").filter(|file| !file.is_empty()) {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let taken = cx.update(|cx| super::shot::take(cx, std::path::Path::new(&file)));
                match taken {
                    Ok(()) => println!("ain-try: shot: wrote {}", file.to_string_lossy()),
                    Err(e) => {
                        eprintln!("ain-try: shot: {e}");
                        process::exit(1);
                    }
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
    }

    fn notes(cx: &mut App) {
        let notifications = std::sync::Arc::clone(&cx.global::<Ain>().services.notifications);
        let mail = Source::new("mail", "Mail", "<path d=\"M2 4h12v8H2zM2 4l6 5 6-5\"/>");
        let calendar = Source::new("calendar", "Calendar", "<path d=\"M2.5 3.5h11v10h-11zM2.5 7h11\"/>");
        let chat = Source::new("chat", "Chat", "<path d=\"M2.5 3.5h11v7h-6l-3 2.5v-2.5h-2z\"/>");
        notifications.post(&mail, Notice::new("Quarterly numbers").body("The figures are in the shared folder."));
        notifications.post(&mail, Notice::new("Lunch on Friday?").body("Thinking of the place by the river."));
        notifications.post(&calendar, Notice::new("Review at 14:00").body("Room 3, the whole team."));
        notifications.post(&chat, Notice::new("Ana").body("Pushed the fix, can you look?"));
    }

    fn heard(cx: &mut App) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        let ago = |seconds: u64| now.saturating_sub(seconds * 1000);
        let lines = vec![
            Line { at: ago(95), text: "so the plan for tomorrow is to ship the overview".into() },
            Line { at: ago(61), text: "and then look at the update banner after lunch".into() },
            Line { at: ago(12), text: "remind me to check the release page".into() },
        ];
        LinesChanged(lines).emit(&cx.global::<Ain>().services.core);
    }

    /// The updater says a newer version is out (or that it is being downloaded): a debug build
    /// has its updater off, so this is only told, and an install pressed from here finds nothing.
    fn update(cx: &mut App, downloading: bool) {
        use ain_core::updater::{Report, State, UpdateChanged};
        let version = "0.28.0".to_string();
        let state = if downloading {
            State::Downloading { version, received: 17_000_000, total: Some(40_000_000) }
        } else {
            let notes = "## Features\n\n* **overview:** notifications by app, a focus timer and a Do now list\n* **island:** a dark card behind each wing";
            State::Available { version, notes: Some(notes.into()) }
        };
        let report =
            Report { current: env!("CARGO_PKG_VERSION").into(), state, releases: "https://github.com/Satcomx00-x00/AiN/releases".into() };
        UpdateChanged(report).emit(&cx.global::<Ain>().services.core);
    }

    /// A focus keeps the notifications quiet; urgent ones still show; the focus ending lets quiet go.
    async fn dnd(cx: &gpui_kit::AsyncApp) {
        let mut failed = 0;
        let mut check = |name: &str, ok: bool| {
            println!("ain-try: dnd: {} {name}", if ok { "PASS" } else { "FAIL" });
            failed += i32::from(!ok);
        };
        let (center, events) = cx.update(|cx| {
            // A test never touches the user's music.
            crate::app::save(cx, |settings| {
                settings.set_option("timer", focus::PAUSE, serde_json::Value::Bool(false));
                settings.set_option("timer", focus::QUIET, serde_json::Value::Bool(true));
            });
            let ain = cx.global::<Ain>();
            (std::sync::Arc::clone(&ain.services.notifications), ain.services.core.watch::<NoticeEvent>())
        });
        let source = Source::new("try", "Try", "<path d=\"M3 8h10\"/>");
        let settle = || cx.background_executor().timer(Duration::from_millis(400));
        // Posts one, and says whether it was put on the screen and whether the history has it.
        let post = async |urgency: Urgency| {
            let id = center.post(&source, Notice::new("A notification from the test").urgency(urgency));
            settle().await;
            let mut shown = false;
            while let Ok(event) = events.try_recv() {
                shown |= matches!(&event, NoticeEvent::Show(n) if n.id == id);
            }
            (shown, center.list().iter().any(|n| n.id == id))
        };

        check("quiet is off before the focus", !center.settings().quiet);
        let (shown, _) = post(Urgency::Normal).await;
        check("a notification shows when nothing is quiet", shown);

        cx.update(start_focus);
        settle().await;
        check("the focus turns quiet on", center.settings().quiet);
        let (shown, kept) = post(Urgency::Normal).await;
        check("a notification during the focus isn't shown", !shown);
        check("and is kept in the history", kept);
        let (shown, _) = post(Urgency::Urgent).await;
        check("an urgent one still shows", shown);

        cx.update(end_focus);
        settle().await;
        check("the focus ending turns quiet off", !center.settings().quiet);
        let (shown, _) = post(Urgency::Normal).await;
        check("a notification shows again", shown);

        println!("ain-try: dnd: {}", if failed == 0 { "all passed" } else { "failed" });
        process::exit(i32::from(failed != 0));
    }

    fn start_focus(cx: &mut App) {
        let clock = timer::clock(cx);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
        clock.update(cx, |clock, cx| {
            let next = timer::toggle(clock.state(), now);
            clock.set(next, cx);
        });
    }

    fn end_focus(cx: &mut App) {
        let duration = timer::starting(cx);
        timer::clock(cx).update(cx, |clock, cx| clock.set(State::Idle { duration }, cx));
    }
}

#[cfg(debug_assertions)]
pub use on::at_start;

/// Release builds look at nothing and check nothing.
#[cfg(not(debug_assertions))]
pub fn at_start(_: &mut gpui_kit::App) {}

#[cfg(debug_assertions)]
mod shot {
    use gpui_kit::App;

    /// The overview's window as a PNG: what the window itself paints, not the screen under it, so
    /// nothing of the desktop is in the picture and the see-through parts stay see-through.
    #[cfg(windows)]
    pub fn take(cx: &mut App, file: &std::path::Path) -> Result<(), String> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::{
            Foundation::{HWND, RECT},
            Graphics::Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject,
                GetDC, GetDIBits, ReleaseDC, SelectObject,
            },
            Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
            UI::WindowsAndMessaging::GetWindowRect,
        };
        /// `PrintWindow` asks the window for everything it draws, even what the system composes.
        const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

        let window = crate::surfaces::overview_window(cx).ok_or("the overview isn't open")?;
        let hwnd = window
            .update(cx, |_, window, _| match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Win32(raw)) => Some(HWND(raw.hwnd.get() as *mut _)),
                _ => None,
            })
            .map_err(|e| format!("couldn't reach the overview's window: {e}"))?
            .ok_or("the overview's window has no Win32 handle")?;
        // SAFETY: plain GDI calls on handles made here and released before returning.
        unsafe {
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect).map_err(|e| format!("couldn't measure the window: {e}"))?;
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            if w <= 0 || h <= 0 {
                return Err("the window has no size".into());
            }
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(memory, bitmap.into());
            let printed = PrintWindow(hwnd, memory, FULL_CONTENT);
            let mut pixels = vec![0u8; (w * h * 4) as usize];
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // Negative: the top row first.
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let rows = GetDIBits(memory, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            SelectObject(memory, old);
            _ = DeleteObject(bitmap.into());
            _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            if !printed.as_bool() || rows == 0 {
                return Err("the window wouldn't be drawn into a picture".into());
            }
            // GDI gives blue, green, red, unused; the picture wants red, green, blue, and a window
            // that isn't see-through has nothing in the last byte, so it is made opaque.
            let see_through = pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0);
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
                if !see_through {
                    pixel[3] = 255;
                }
            }
            image::save_buffer(file, &pixels, w as u32, h as u32, image::ColorType::Rgba8)
                .map_err(|e| format!("couldn't write {}: {e}", file.display()))
        }
    }

    #[cfg(not(windows))]
    pub fn take(_: &mut App, _: &std::path::Path) -> Result<(), String> {
        Err("AIN_TRY_SHOT is only done on Windows for now".into())
    }
}
