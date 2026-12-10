//! The cockpit's popup: type what to do, watch it happen, allow or refuse its changes. A small
//! launcher-style window of its own, made the first time its command asks for it and hidden
//! rather than closed, so it comes back at once with the conversation where it was. It goes away
//! on Escape, or when another window takes the focus.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ain_core::features::cockpit::{Phase, View, ViewChanged};
use gpui_kit::{
    AnyWindowHandle, App, AppContext, Context, Entity, Global, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    base::Root,
    component::{
        ActiveTheme, Theme, ThemeMode,
        input::{Enter, Escape, Input, InputState},
    },
    div, px, transparent_black,
};

use super::{native, popup};
use crate::{
    app::Ain,
    ui::{self, Look, faded},
    widget,
    widgets::cockpit::{ICON, busy, conversation, take_view},
};

/// The command this window answers.
pub const COMMAND: &str = "cockpit.ask";
const SIZE: (f32, f32) = (460.0, 440.0);
const SEND: &str = r#"<path d="M2.75 8h10.5M9.25 4l4 4-4 4"/>"#;

/// The popup's window, while there is one.
#[derive(Default)]
enum State {
    #[default]
    Closed,
    /// Asked for; the system hasn't shown it yet.
    Opening,
    Open {
        window: AnyWindowHandle,
        ask: Entity<Ask>,
    },
}

#[derive(Default)]
struct Popup(State);

impl Global for Popup {}

/// Shows the popup, ready to type in.
pub fn show(cx: &mut App) {
    let (window, ask) = match &cx.default_global::<Popup>().0 {
        State::Opening => return,
        State::Closed => return open(cx),
        State::Open { window, ask } => (*window, ask.clone()),
    };
    let shown = window.update(cx, |_, window, cx| {
        native::place_popup(window, SIZE.0, SIZE.1);
        ask.update(cx, |ask, cx| ask.show(window, cx));
        native::reveal(window);
        window.activate_window();
        native::focus(window);
    });
    // The window is gone (the system closed it): make another.
    if shown.is_err() {
        open(cx);
    }
}

fn open(cx: &mut App) {
    cx.default_global::<Popup>().0 = State::Opening;
    // The text field is the component library's: it reads on the dark panel with the dark theme.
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
    let opened = cx.open_window(options, |window, cx| {
        native::bare(window);
        native::place_popup(window, SIZE.0, SIZE.1);
        let ask = cx.new(|cx| Ask::new(window, cx));
        ask.update(cx, |ask, cx| ask.show(window, cx));
        cx.default_global::<Popup>().0 = State::Open { window: window.window_handle(), ask: ask.clone() };
        window.activate_window();
        native::focus(window);
        // The library's root is what its text field needs around it; it must not paint the
        // window's corners, which stay see-through around the panel.
        cx.new(|cx| Root::new(ask, window, cx).bg(transparent_black()))
    });
    cx.spawn(async move |cx| {
        if let Err(e) = opened.await {
            eprintln!("ain: couldn't open the cockpit's popup: {e}");
            cx.update(|cx| cx.default_global::<Popup>().0 = State::Closed);
        }
    })
    .detach();
}

/// Takes the popup off the screen, to show again later. Where a window can't be hidden, it is
/// closed and the next command makes a new one.
fn hide(window: &mut Window, cx: &mut App) {
    if !native::hide(window) {
        cx.default_global::<Popup>().0 = State::Closed;
        window.remove_window();
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// The instruction being typed, over the conversation.
struct Ask {
    input: Entity<InputState>,
    view: View,
    list: ScrollHandle,
}

impl Ask {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Tell your agent what to do…"));
        widget::follow::<ViewChanged, _>(cx, |ask, event, cx| {
            take_view(&mut ask.view, event.0, &ask.list);
            cx.notify();
        });
        // Hidden once the window loses the focus it had: a window still on its way up isn't being left.
        let mut was_active = false;
        cx.observe_window_activation(window, move |_, window, cx| {
            if window.is_window_active() {
                was_active = true;
            } else if std::mem::take(&mut was_active) {
                hide(window, cx);
            }
        })
        .detach();
        // The colors follow the settings.
        cx.observe_global::<Ain>(|_, cx| cx.notify()).detach();
        // The card's countdown.
        cx.spawn(async move |ask, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = ask.update(cx, |ask, cx| {
                    if matches!(ask.view.phase, Phase::Asking { .. }) {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
        Self { input, view: cx.global::<Ain>().services.cockpit.state(), list: ScrollHandle::new() }
    }

    /// Each time the popup is shown: the conversation as it is now, and the field ready to type in.
    fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        take_view(&mut self.view, cx.global::<Ain>().services.cockpit.state(), &self.list);
        self.input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Sends what is typed and empties the field; nothing empty, and nothing while the agent works.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() || busy(&self.view) {
            return;
        }
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        if let Err(e) = cx.global::<Ain>().services.cockpit.ask(&text) {
            eprintln!("ain: cockpit: couldn't ask: {e}");
        }
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let (hover, working) = (look.hover, busy(&self.view));
        let send = ui::round_button("send", 26.0, &look)
            .hover(move |send| send.bg(hover))
            .child(ui::icon(SEND).text_color(look.fg))
            .on_click(cx.listener(|ask, _, window, cx| ask.send(window, cx)));
        let field = Input::new(&self.input).appearance(false).disabled(working).text_size(px(15.0)).text_color(look.fg);
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .px(px(16.0))
            .py(px(9.0))
            .border_b_1()
            .border_color(faded(look.palette.fg, 0.08))
            .child(ui::icon(ICON).size(px(16.0)).text_color(look.muted))
            .child(div().flex_1().min_w_0().child(field))
            .child(send);
        let body = div().flex_1().min_h_0().flex().flex_col().px(px(16.0)).pt(px(10.0)).pb(px(14.0)).child(conversation(
            &self.view,
            now_ms(),
            &self.list,
            None,
            &look,
        ));
        // The field keeps the focus, and has its own use for these keys: they are taken on their
        // way down to it.
        popup::sheet(&look, div().child(head).child(body))
            .capture_action(cx.listener(|ask, _: &Enter, window, cx| {
                cx.stop_propagation();
                ask.send(window, cx);
            }))
            .capture_action(cx.listener(|_, _: &Escape, window, cx| {
                cx.stop_propagation();
                hide(window, cx);
            }))
    }
}
