//! The command popup: a small launcher-style window on top of everything, on the screen under
//! the pointer. There is one, made the first time a command asks for it and hidden rather than
//! closed, so it comes back at once. It goes away on Escape, or when another window takes the focus.
//! It shows one command at a time: the clipboard history's picker, or the command palette.

use gpui_kit::{
    AnyWindowHandle, App, AppContext, BoxShadow, Context, Div, Entity, IntoElement, ParentElement, Render, Styled, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    base::Root,
    component::{ActiveTheme, Theme, ThemeMode},
    div, hsla, point, px, transparent_black,
};

use super::{
    Surfaces, native,
    palette::{self, Palette},
    picker::{self, Picker},
};
use crate::ui::{Look, color, faded};

const SIZE: (f32, f32) = (460.0, 440.0);
/// The room the window leaves around its panel, for the panel's shadow: top, sides, bottom.
const MARGIN: (f32, f32, f32) = (8.0, 14.0, 20.0);

/// The popup's window, while there is one.
#[derive(Default)]
pub enum State {
    #[default]
    Closed,
    /// Asked for; the system hasn't shown it yet.
    Opening,
    Open {
        window: AnyWindowHandle,
        host: Entity<Host>,
        /// Whether it is on screen, rather than hidden until next time.
        visible: bool,
    },
}

/// The commands that live in the popup.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Picker,
    Palette,
}

impl Shown {
    fn of(command: &str) -> Option<Self> {
        match command {
            picker::COMMAND => Some(Self::Picker),
            palette::COMMAND => Some(Self::Palette),
            _ => None,
        }
    }
}

/// What the popup's window holds: each command's view, built once, and the one it shows.
pub struct Host {
    picker: Entity<Picker>,
    palette: Entity<Palette>,
    shown: Shown,
}

impl Host {
    fn new(shown: Shown, window: &mut Window, cx: &mut Context<Self>) -> Self {
        hide_when_left(window, cx);
        Self { picker: cx.new(|cx| Picker::new(window, cx)), palette: cx.new(|cx| Palette::new(window, cx)), shown }
    }

    /// Puts a command's view in the window, starting over.
    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = shown;
        match shown {
            Shown::Picker => self.picker.update(cx, |picker, cx| picker.show(window, cx)),
            Shown::Palette => self.palette.update(cx, |palette, cx| palette.show(window, cx)),
        }
        cx.notify();
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        match self.shown {
            Shown::Picker => self.picker.clone().into_any_element(),
            Shown::Palette => self.palette.clone().into_any_element(),
        }
    }
}

/// Shows the popup for `command`, remembering who had the focus so the command can paste there.
pub fn show(cx: &mut App, command: &str) {
    let Some(shown) = Shown::of(command) else {
        return eprintln!("ain: no popup for {command}");
    };
    let surfaces = cx.default_global::<Surfaces>();
    let previous = surfaces.previous.clone();
    let (window, host, visible) = match &surfaces.popup {
        State::Opening => return,
        State::Closed => {
            previous.remember();
            return open(cx, shown);
        }
        State::Open { window, host, visible } => (*window, host.clone(), *visible),
    };
    // While it is up, the focus is its own: the one to give it back to is already known.
    if !visible {
        previous.remember();
    }
    let up = window.update(cx, |_, window, cx| {
        native::place_popup(window, SIZE.0, SIZE.1);
        host.update(cx, |host, cx| host.show(shown, window, cx));
        native::reveal(window);
        window.activate_window();
        native::focus(window);
    });
    match up {
        Ok(()) => cx.default_global::<Surfaces>().popup = State::Open { window, host, visible: true },
        // The window is gone (the system closed it): make another.
        Err(_) => open(cx, shown),
    }
}

fn open(cx: &mut App, shown: Shown) {
    cx.default_global::<Surfaces>().popup = State::Opening;
    // The search field is the component library's: it reads on the dark panel with the dark theme.
    if !cx.theme().mode.is_dark() {
        Theme::change(ThemeMode::Dark, None, cx);
    }
    let options = WindowOptions {
        titlebar: None,
        focus: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        kind: WindowKind::PopUp,
        window_background: WindowBackgroundAppearance::Transparent,
        window_bounds: Some(WindowBounds::Windowed(native::popup_bounds(cx, SIZE.0, SIZE.1))),
        app_id: Some("dev.satcom.ain".into()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        native::bare(window);
        native::place_popup(window, SIZE.0, SIZE.1);
        let host = cx.new(|cx| Host::new(shown, window, cx));
        host.update(cx, |host, cx| host.show(shown, window, cx));
        cx.default_global::<Surfaces>().popup = State::Open { window: window.window_handle(), host: host.clone(), visible: true };
        window.activate_window();
        native::focus(window);
        // The library's root is what its text field needs around it; it must not paint the
        // window's corners, which stay see-through around the panel.
        cx.new(|cx| Root::new(host, window, cx).bg(transparent_black()))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = opened.await {
            eprintln!("ain: couldn't open the popup: {e}");
            cx.update(|cx| cx.default_global::<Surfaces>().popup = State::Closed);
        }
    })
    .detach();
}

/// Takes the popup off the screen, to show again later. Where a window can't be hidden, it is
/// closed and the next command makes a new one.
pub fn hide(window: &mut Window, cx: &mut App) {
    let surfaces = cx.default_global::<Surfaces>();
    if native::hide(window) {
        if let State::Open { visible, .. } = &mut surfaces.popup {
            *visible = false;
        }
    } else {
        surfaces.popup = State::Closed;
        window.remove_window();
    }
}

/// Hides the popup when its window loses the focus to another.
pub fn hide_when_left<V: 'static>(window: &mut Window, cx: &mut Context<V>) {
    // Only once it had the focus: a window that is still on its way up isn't being left.
    let mut was_active = false;
    cx.observe_window_activation(window, move |_, window, cx| {
        if window.is_window_active() {
            was_active = true;
        } else if std::mem::take(&mut was_active) {
            hide(window, cx);
        }
    })
    .detach();
}

/// The popup's panel: a rounded sheet with its shadow, in the island's colors, filling the
/// window but for the room its shadow needs. Give it the command's view as children.
pub fn sheet(look: &Look, content: Div) -> Div {
    let panel = content
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(18.0))
        .border_1()
        .border_color(faded(look.palette.fg, 0.08))
        .bg(color(look.palette.bg))
        .text_color(look.fg)
        .text_size(px(13.0))
        .shadow(vec![BoxShadow {
            color: hsla(0.0, 0.0, 0.0, 0.55),
            offset: point(px(0.0), px(8.0)),
            blur_radius: px(14.0),
            spread_radius: px(-4.0),
            inset: false,
        }]);
    div().size_full().pt(px(MARGIN.0)).px(px(MARGIN.1)).pb(px(MARGIN.2)).child(panel)
}
