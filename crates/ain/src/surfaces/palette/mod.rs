//! The command palette in the popup: one search for apps, files, the app's commands, system
//! actions, a calculator, the web and a terminal. Arrows move, Enter runs, Ctrl+Enter runs a
//! row's second action, Tab opens a folder, Esc closes.

mod calc;
mod fuzzy;
mod items;
mod providers;
mod recent;

use std::{
    ops::Range,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use ain_core::{
    features::{
        clipboard::Clipboard,
        palette::{self as core, App},
    },
    popup::{ActionKind, Surface},
};
use gpui_kit::{
    AppContext, ClickEvent, Context, Div, Entity, FontWeight, HighlightStyle, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledText, Window,
    component::input::{Enter, Escape, IndentInline, Input, InputEvent, InputState, MoveDown, MoveUp},
    div, hsla,
    prelude::FluentBuilder,
    px, white,
};

#[cfg(test)]
pub use self::providers::ENGINES;
pub use self::providers::engine;
use self::{
    calc::Separators,
    items::{Action, Do, Item, Mode, Query, parse_query, rank},
    providers::{BROWSED, CommandInfo, Engine, FILES_SHOWN, Lookup, Memory},
    recent::Recent,
};
use super::popup;
use crate::{
    app::{self, Ain},
    shortcuts,
    ui::{self, Look, color, faded, mix},
};

/// The command this view answers; left out of the commands it lists.
pub const COMMAND: &str = "palette.open";
/// The widget whose options are the palette's.
const ID: &str = "palette";
/// Lets the system take the popup off the screen before a command captures it.
const GONE: Duration = Duration::from_millis(150);

const SEARCH: &str = r#"<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>"#;
/// A question waiting for Enter again.
const ASK: u32 = 0xff9f0a;
const PROBLEM: u32 = 0xff6961;

/// What the header says of a mode, beside what is typed.
fn mode_label(mode: Mode) -> Option<&'static str> {
    match mode {
        Mode::All => None,
        Mode::Shell => Some("Terminal"),
        Mode::Web => Some("Web"),
        Mode::Calc => Some("Calculator"),
        Mode::Path => Some("Files"),
    }
}

/// What is said in place of results when there are none.
fn empty_text(query: &Query) -> &'static str {
    match query.mode {
        Mode::All if !query.text.is_empty() => "Nothing found.",
        Mode::All => "Type to find apps, files and commands. Start with > to run a command line, ? to search the web, = to calculate.",
        Mode::Shell => "Type a command line to run in a new terminal window.",
        Mode::Web => "Type what to search the web for.",
        Mode::Calc => "Type a calculation, like 12 * (3 + 4) or sqrt(2).",
        Mode::Path => "Nothing there.",
    }
}

/// The parts of `title` to mark, as byte ranges: each run of the characters `hits` counts.
pub fn highlight(title: &str, hits: &[usize]) -> Vec<Range<usize>> {
    let mut marks: Vec<Range<usize>> = Vec::new();
    for (place, (at, c)) in title.char_indices().enumerate() {
        if !hits.contains(&place) {
            continue;
        }
        match marks.last_mut() {
            Some(last) if last.end == at => last.end = at + c.len_utf8(),
            _ => marks.push(at..at + c.len_utf8()),
        }
    }
    marks
}

/// An app's tile: its initial, and the hue of a color of its own.
pub fn initial(name: &str) -> (String, f32) {
    let letter = name.trim().chars().next().map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect());
    let hue = name.chars().fold(7, |sum, c| (sum * 31 + c as u32) % 360);
    (letter, hue as f32)
}

/// What every source but the disk needs to answer a query.
pub struct Sources<'a> {
    pub apps: &'a [App],
    pub commands: &'a [CommandInfo],
    /// Whether signing out, restarting and shutting down ask first.
    pub confirm: bool,
    pub engine: Engine,
    pub separators: Separators,
}

/// What the sources know at once of a query; files come later (`Lookup`).
pub fn search(query: &Query, sources: &Sources, memory: Memory) -> Vec<Item> {
    let mut found = providers::calc(query, sources.separators);
    found.extend(providers::apps(sources.apps, query, memory));
    found.extend(providers::commands(sources.commands, COMMAND, query, memory));
    found.extend(providers::system(sources.confirm, query, memory));
    found.extend(providers::shell(query));
    found.extend(providers::web(query, sources.engine));
    found
}

/// The results and the selection among them.
#[derive(Default)]
pub struct List {
    /// Everything found for the query so far.
    found: Vec<Item>,
    /// The best of it, as listed.
    shown: Vec<Item>,
    index: usize,
    /// Whether the user moved the selection since typing, so late results don't take it away.
    moved: bool,
    /// The item waiting for Enter again before an action that can't be undone.
    armed: Option<String>,
}

impl List {
    /// Starts over on a new query's first results.
    fn start(&mut self, found: Vec<Item>, recent: &Recent, now: u64) {
        (self.found, self.moved, self.armed) = (found, false, None);
        self.draw(recent, now);
    }

    /// Adds results that arrived late.
    fn extend(&mut self, items: Vec<Item>, recent: &Recent, now: u64) {
        self.found.extend(items);
        self.draw(recent, now);
    }

    fn draw(&mut self, recent: &Recent, now: u64) {
        let keep = self.selected().filter(|_| self.moved).map(|item| item.key.clone());
        self.shown = rank(&self.found, recent, now);
        self.index = keep.and_then(|key| self.shown.iter().position(|item| item.key == key)).unwrap_or(0);
    }

    fn selected(&self) -> Option<&Item> {
        self.shown.get(self.index)
    }

    fn select(&mut self, index: usize) {
        self.index = index.min(self.shown.len().saturating_sub(1));
    }

    /// The arrows: a pending question is dropped, and the selection is the user's from now on.
    fn step(&mut self, by: isize) {
        self.armed = None;
        self.moved = true;
        self.select(self.index.saturating_add_signed(by));
    }

    /// The pointer over row `index`.
    fn point(&mut self, index: usize) -> bool {
        let elsewhere = index != self.index;
        if elsewhere {
            self.moved = true;
            self.select(index);
        }
        elsewhere
    }

    /// What Enter (or Ctrl+Enter, `secondary`) runs on row `index` now. Nothing when the row has
    /// no such action, or when its action asks first: Enter must then be pressed again.
    fn pick(&mut self, index: usize, secondary: bool) -> Option<(Item, Action)> {
        let item = self.shown.get(index)?;
        let action = if secondary { item.secondary.clone()? } else { item.primary.clone() };
        if item.confirm.is_some() && !secondary && self.armed.as_deref() != Some(&item.key) {
            self.armed = Some(item.key.clone());
            self.index = index;
            return None;
        }
        self.armed = None;
        Some((item.clone(), action))
    }

    /// Drops a pending question; `false` when there was none.
    fn disarm(&mut self) -> bool {
        self.armed.take().is_some()
    }

    /// The question row `item` is waiting on, if it is.
    fn asking<'a>(&self, item: &'a Item) -> Option<&'a str> {
        item.confirm.as_deref().filter(|_| self.armed.as_deref() == Some(&item.key))
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// Every command of every widget, with the shortcut the settings give it.
fn commands(cx: &Context<Palette>) -> Vec<CommandInfo> {
    let chosen = &cx.global::<Ain>().settings.shortcuts;
    shortcuts::entries()
        .iter()
        .map(|entry| CommandInfo {
            id: entry.id(),
            label: entry.command.label,
            description: entry.command.description,
            icon: entry.widget.icon,
            shortcut: shortcuts::shortcut_of(entry, chosen),
        })
        .collect()
}

/// Does what an item asks of the system; an error is worded for the user. Blocking.
fn perform(run: Do, palette: &core::Palette, clipboard: &Clipboard) -> Result<(), String> {
    let done = match run {
        Do::Launch(id) => palette.launch(&id),
        Do::Open(path) => palette.open(&path),
        Do::Reveal(path) => palette.reveal(&path),
        Do::Run(command) => palette.run(&command),
        Do::System(action) => palette.system(action),
        Do::Url(url) => palette.open_url(&url),
        Do::Copy(text) => return clipboard.copy(text).map_err(|e| e.to_string()),
        // The app's own: done on its thread, not here.
        Do::Command(_) | Do::Settings | Do::Quit => Ok(()),
    };
    done.map_err(|e| e.to_string())
}

pub struct Palette {
    search: Entity<InputState>,
    recent: Recent,
    /// How the user's language writes numbers.
    separators: Separators,
    /// The installed apps, as last listed.
    apps: Vec<App>,
    query: Query,
    list: List,
    /// The query's version: results for an older one are dropped.
    version: u64,
    /// An action is running: another waits.
    busy: bool,
    /// What the footer says, and whether it is a problem.
    status: Option<(SharedString, bool)>,
    scroll: ScrollHandle,
}

impl Palette {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search apps, files and commands…"));
        cx.subscribe(&search, |palette: &mut Self, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                palette.typed(cx);
            }
        })
        .detach();
        // The colors, the commands' shortcuts and the palette's options follow the settings.
        cx.observe_global::<Ain>(|_, cx| cx.notify()).detach();
        let remembered = cx.global::<Ain>().services.core.paths().data.join(recent::FILE);
        Self {
            search,
            recent: Recent::load(Some(remembered)),
            separators: Separators::of(&core::locale()),
            apps: Vec::new(),
            query: Query::default(),
            list: List::default(),
            version: 0,
            busy: false,
            status: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Starts over, each time the popup is shown: an empty search, and the apps listed again.
    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| {
            search.set_value("", window, cx);
            search.focus(window, cx);
        });
        self.typed(cx);
        // The apps listed last time show at once; the fresh list replaces them when it arrives.
        let palette = Arc::clone(&cx.global::<Ain>().services.palette);
        cx.spawn(async move |view, cx| {
            let apps = cx.background_spawn(async move { palette.apps() }).await;
            _ = view.update(cx, |view, cx| {
                view.apps = apps;
                view.ask(false, cx);
            });
        })
        .detach();
    }

    /// The query changed: the selection and any question start over with it.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.status = None;
        self.ask(true, cx);
    }

    /// Searches every source: what they know at once is listed now, the files as they arrive.
    /// `fresh` for a new query; otherwise the same one is asked again, the selection kept.
    fn ask(&mut self, fresh: bool, cx: &mut Context<Self>) {
        self.version += 1;
        let version = self.version;
        let query = parse_query(&self.search.read(cx).value());
        let commands = commands(cx);
        let ain = cx.global::<Ain>();
        let sources = Sources {
            apps: &self.apps,
            commands: &commands,
            confirm: ain.settings.flag(ID, "confirm", true),
            engine: engine(ain.settings.text(ID, "engine")),
            separators: self.separators,
        };
        let now = now_ms();
        let found = search(&query, &sources, Memory { recent: &self.recent, now });
        let lookup = Lookup::of(&query, ain.settings.flag(ID, "files", true));
        let palette = Arc::clone(&ain.services.palette);
        self.query = query;
        if fresh {
            self.list.start(found, &self.recent, now);
        } else {
            self.list.found = found;
            self.list.draw(&self.recent, now);
        }
        self.drawn(cx);
        let Some(lookup) = lookup else { return };
        cx.spawn(async move |view, cx| {
            let (lookup, hits) = cx
                .background_spawn(async move {
                    let hits = match &lookup {
                        Lookup::Files(text) => palette.files(text, FILES_SHOWN),
                        Lookup::Browse(path) => palette.browse(path, BROWSED),
                    };
                    (lookup, hits)
                })
                .await;
            let items = lookup.items(&hits);
            _ = view.update(cx, |view, cx| {
                if view.version == version && !items.is_empty() {
                    view.list.extend(items, &view.recent, now_ms());
                    view.drawn(cx);
                }
            });
        })
        .detach();
    }

    /// The list or the selection changed: the selected row is brought into view.
    fn drawn(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(self.list.index);
        cx.notify();
    }

    /// Runs row `index`: its first action, or its second with Ctrl.
    fn execute(&mut self, index: usize, secondary: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some((item, action)) = self.list.pick(index, secondary) else { return self.drawn(cx) };
        self.status = None;
        self.recent.note(&item.key, now_ms());
        match action.run {
            Do::Command(id) => self.run_command(id, window, cx),
            Do::Settings => {
                popup::hide(window, cx);
                app::open_settings(cx, None);
            }
            Do::Quit => app::quit(cx),
            run => {
                self.busy = true;
                let ain = cx.global::<Ain>();
                let (palette, clipboard) = (Arc::clone(&ain.services.palette), Arc::clone(&ain.services.clipboard));
                cx.spawn_in(window, async move |view, cx| {
                    let done = cx.background_spawn(async move { perform(run, &palette, &clipboard) }).await;
                    _ = view.update_in(cx, |view, window, cx| {
                        view.busy = false;
                        match done {
                            Ok(()) => popup::hide(window, cx),
                            Err(problem) => view.status = Some((problem.into(), true)),
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    /// Runs one of the app's own commands, which takes care of the window itself: another popup
    /// command takes this one's place, the others need it gone first.
    fn run_command(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = shortcuts::entries().into_iter().find(|entry| entry.id() == id) else { return };
        let surface = entry.command.surface;
        match surface {
            // Once this view is done with the window, which the command shows its own view in.
            Surface::Popup => cx.defer(move |cx| shortcuts::trigger(cx, &id, surface, ActionKind::Tap)),
            Surface::Action => {
                popup::hide(window, cx);
                cx.defer(move |cx| shortcuts::trigger(cx, &id, surface, ActionKind::Tap));
            }
            // Nothing of ours may be in the capture.
            Surface::Screen => {
                popup::hide(window, cx);
                cx.spawn(async move |_, cx| {
                    cx.background_executor().timer(GONE).await;
                    cx.update(|cx| shortcuts::trigger(cx, &id, surface, ActionKind::Tap));
                })
                .detach();
            }
        }
    }

    /// Tab on a folder: its path becomes the query, to browse into it.
    fn complete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.list.selected().and_then(|item| item.complete.clone()) else { return };
        self.search.update(cx, |search, cx| search.set_value(path, window, cx));
        self.typed(cx);
    }

    fn row(&self, index: usize, item: &Item, look: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = index == self.list.index;
        let marked = HighlightStyle {
            color: Some(mix(look.palette.accent, look.palette.fg, 0.65)),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let marks = highlight(&item.title, &item.hits).into_iter().map(|range| (range, marked));
        let title = StyledText::new(SharedString::from(item.title.clone())).with_highlights(marks);
        let under = match self.list.asking(item) {
            Some(question) => div().text_color(color(ASK)).child(SharedString::from(question.to_string())),
            None => div().text_color(look.muted).child(SharedString::from(item.subtitle.clone())),
        };
        let meta = match &item.shortcut {
            Some(shortcut) => div().flex().children(shortcuts::keycaps(shortcut).into_iter().map(|key| keycap(key.into(), look))),
            None => div().child(item.kind.label()),
        };
        div()
            .id(("result", index))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.0))
            .px(px(10.0))
            .py(px(8.0))
            .rounded(px(10.0))
            .when(selected, |row| row.bg(faded(look.palette.accent, 0.22)))
            .on_mouse_move(cx.listener(move |palette, _, _, cx| {
                if palette.list.point(index) {
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |palette, event: &ClickEvent, window, cx| {
                palette.execute(index, event.modifiers().control, window, cx);
            }))
            .child(tile(item, look))
            .child(
                div().flex_1().min_w_0().flex().flex_col().child(div().truncate().child(title)).child(under.truncate().text_size(px(11.5))),
            )
            .child(meta.flex_none().items_center().text_size(px(11.0)).text_color(look.muted))
    }

    /// What the keys do on the selected row.
    fn keys(&self, look: &Look) -> Div {
        let item = self.list.selected();
        let hint = |keys: &[&'static str], does: &'static str| {
            let keys = keys.iter().map(|key| keycap((*key).into(), look));
            div().flex().flex_none().items_center().gap(px(3.0)).children(keys).when(!does.is_empty(), |hint| hint.child(does))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .child(hint(&["↑", "↓"], ""))
            .children(item.map(|item| hint(&["↵"], item.primary.label)))
            .children(item.and_then(|item| item.secondary.as_ref()).map(|second| hint(&["Ctrl", "↵"], second.label)))
            .children(item.and_then(|item| item.complete.as_ref()).map(|_| hint(&["Tab"], "Open folder")))
            .child(hint(&["Esc"], ""))
    }
}

/// A row's tile: its icon, or for an app its initial on a color of its own.
fn tile(item: &Item, look: &Look) -> Div {
    let tile = div().flex().flex_none().items_center().justify_center().size(px(24.0)).rounded(px(7.0));
    match item.icon {
        Some(icon) => tile.bg(look.faint).child(ui::icon(icon).text_color(look.muted)),
        None => {
            let (letter, hue) = initial(&item.title);
            tile.bg(hsla(hue / 360.0, 0.52, 0.40, 1.0))
                .text_color(white())
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(letter))
        }
    }
}

/// A key's name, in the footer and beside a command.
fn keycap(name: SharedString, look: &Look) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(18.0))
        .h(px(18.0))
        .mx(px(1.0))
        .px(px(4.0))
        .rounded(px(5.0))
        .text_size(px(10.5))
        .bg(faded(look.palette.fg, 0.09))
        .child(name)
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let line = faded(look.palette.fg, 0.08);

        let mode = mode_label(self.query.mode).map(|mode| {
            div().flex_none().px(px(8.0)).py(px(2.0)).rounded_full().bg(faded(look.palette.accent, 0.22)).text_size(px(11.0)).child(mode)
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .px(px(16.0))
            .py(px(9.0))
            .border_b_1()
            .border_color(line)
            .child(ui::icon(SEARCH).size(px(16.0)).text_color(look.muted))
            .child(div().flex_1().min_w_0().child(Input::new(&self.search).appearance(false).text_size(px(15.0)).text_color(look.fg)))
            .children(mode);

        let body = if self.list.shown.is_empty() {
            // A column, so the line is as wide as the sheet and wraps inside it.
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .justify_center()
                .p(px(24.0))
                .text_center()
                .text_color(look.muted)
                .child(empty_text(&self.query))
                .into_any_element()
        } else {
            let rows: Vec<_> = self.list.shown.iter().enumerate().map(|(index, item)| self.row(index, item, &look, cx)).collect();
            div()
                .id("results")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .p(px(6.0))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows)
                .into_any_element()
        };

        let status = self.status.clone().map(|(text, problem)| div().when(problem, |status| status.text_color(color(PROBLEM))).child(text));
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .px(px(14.0))
            .py(px(9.0))
            .border_t_1()
            .border_color(line)
            .text_size(px(11.5))
            .text_color(look.muted)
            .child(div().flex_1().min_w_0().truncate().children(status))
            .child(self.keys(&look));

        // The search field keeps the focus, and has its own use for these keys: they are taken
        // on their way down to it.
        popup::sheet(&look, div().child(head).child(body).child(foot))
            .capture_action(cx.listener(|palette, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                palette.list.step(-1);
                palette.drawn(cx);
            }))
            .capture_action(cx.listener(|palette, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                palette.list.step(1);
                palette.drawn(cx);
            }))
            .capture_action(cx.listener(|palette, enter: &Enter, window, cx| {
                cx.stop_propagation();
                palette.execute(palette.list.index, enter.secondary, window, cx);
            }))
            .capture_action(cx.listener(|palette, _: &IndentInline, window, cx| {
                cx.stop_propagation();
                palette.complete(window, cx);
            }))
            .capture_action(cx.listener(|palette, _: &Escape, window, cx| {
                cx.stop_propagation();
                // Esc first drops a pending question; the window closes on the next one.
                if palette.list.disarm() {
                    cx.notify();
                } else {
                    popup::hide(window, cx);
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use ain_core::features::palette::Hit;

    use super::*;

    fn app(id: &str, name: &str, keywords: &str, detail: &str) -> App {
        App { id: id.into(), name: name.into(), keywords: keywords.into(), detail: detail.into() }
    }

    fn installed() -> Vec<App> {
        vec![
            app("firefox", "Firefox", "Web Browser", "Browse the web"),
            app("files", "Files", "File manager", "Access and organize files"),
            app("calc", "Calculator", "", "Accessories"),
        ]
    }

    fn listed() -> Vec<CommandInfo> {
        vec![
            CommandInfo {
                id: "clipboard.history".into(),
                label: "Clipboard history",
                description: "Pick a copied text",
                icon: "",
                shortcut: Some("Super+Shift+KeyB".into()),
            },
            CommandInfo { id: COMMAND.into(), label: "Command palette", description: "", icon: "", shortcut: None },
        ]
    }

    /// The palette's list after `typed`, with nothing remembered: the engine is Qwant, and the
    /// final system actions ask first when `confirm`.
    fn open(typed: &str, confirm: bool) -> List {
        let (apps, commands, recent) = (installed(), listed(), Recent::load(None));
        let sources =
            Sources { apps: &apps, commands: &commands, confirm, engine: engine(Some("qwant")), separators: Separators::of("en") };
        let mut list = List::default();
        list.start(search(&parse_query(typed), &sources, Memory { recent: &recent, now: 0 }), &recent, 0);
        list
    }

    fn titles(list: &List) -> Vec<&str> {
        list.shown.iter().map(|item| item.title.as_str()).collect()
    }

    /// What Enter does on the selected row.
    fn enter(list: &mut List) -> Option<Do> {
        list.pick(list.index, false).map(|(_, action)| action.run)
    }

    #[test]
    fn finds_apps_and_the_apps_commands_but_not_itself_and_starts_the_first_on_enter() {
        assert_eq!(titles(&open("fi", true))[..2], ["Files", "Firefox"]);
        assert!(!titles(&open("palette", true)).contains(&"Command palette"));
        let mut list = open("firefox", true);
        assert_eq!(titles(&list)[0], "Firefox");
        assert_eq!(
            list.pick(0, false).map(|(item, action)| (item.key, action)),
            Some(("app:firefox".into(), Action::new("Open", Do::Launch("firefox".into()))))
        );
    }

    #[test]
    fn shows_a_commands_shortcut_and_runs_it_leaving_the_window_to_the_command() {
        let mut list = open("clipboard", true);
        let shortcut = list.selected().and_then(|item| item.shortcut.clone()).unwrap();
        assert_eq!(shortcuts::keycaps(&shortcut).concat(), "WinShiftB");
        assert_eq!(enter(&mut list), Some(Do::Command("clipboard.history".into())));
    }

    #[test]
    fn works_out_a_calculation_first_and_copies_its_result() {
        let mut list = open("12 * (3 + 4)", true);
        assert_eq!(titles(&list)[0], "= 84");
        assert_eq!(enter(&mut list), Some(Do::Copy("84".into())));
    }

    #[test]
    fn runs_a_command_line_after_its_prefix_and_searches_the_chosen_engine_after_a_question_mark() {
        assert_eq!(mode_label(parse_query("> echo hi").mode), Some("Terminal"));
        assert_eq!(enter(&mut open("> echo hi", true)), Some(Do::Run("echo hi".into())));
        assert_eq!(enter(&mut open("?café crème", true)), Some(Do::Url("https://www.qwant.com/?q=caf%C3%A9%20cr%C3%A8me".into())));
        assert_eq!(
            (mode_label(Mode::All), mode_label(Mode::Web), mode_label(Mode::Calc), mode_label(Mode::Path)),
            (None, Some("Web"), Some("Calculator"), Some("Files"))
        );
    }

    #[test]
    fn asks_before_shutting_down_and_esc_takes_the_question_back() {
        let mut list = open("shut down", true);
        assert_eq!(enter(&mut list), None);
        let asked = list.selected().cloned().unwrap();
        assert_eq!(list.asking(&asked), Some("Press Enter again to shut down"));
        assert!(list.disarm(), "Esc is taken");
        assert_eq!(list.asking(&asked), None);
        assert!(!list.disarm(), "nothing to take back: Esc is the window's");
        assert_eq!(enter(&mut list), None);
        assert_eq!(enter(&mut list), Some(Do::System(core::SystemAction::ShutDown)));
        // Without the question, the first Enter does it; the arrows drop a pending one.
        assert_eq!(enter(&mut open("shut down", false)), Some(Do::System(core::SystemAction::ShutDown)));
        let mut list = open("shut down", true);
        assert_eq!(enter(&mut list), None);
        list.step(1);
        list.step(-1);
        assert_eq!(enter(&mut list), None, "asked again");
    }

    #[test]
    fn moves_the_selection_with_the_arrows_and_stops_at_both_ends() {
        let mut list = open("fi", true);
        assert_eq!(list.selected().map(|item| item.primary.label), Some("Open"));
        list.step(1);
        assert_eq!((list.index, list.selected().map(|item| item.title.as_str())), (1, Some("Firefox")));
        list.step(-1);
        list.step(-1);
        assert_eq!(list.index, 0);
        list.step(100);
        assert_eq!(list.index, list.shown.len() - 1);
        assert_eq!(list.selected().and_then(|item| item.complete.clone()), None, "Tab has nothing to open");
    }

    fn hit(path: &str, name: &str, dir: bool) -> Hit {
        Hit { path: path.into(), name: name.into(), folder: "~".into(), dir }
    }

    #[test]
    fn opens_a_file_shows_it_in_its_folder_with_ctrl_and_opens_a_folder_on_tab() {
        let recent = Recent::load(None);
        let mut list = open("docu", true);
        let late = Lookup::Files("docu".into())
            .items(&[hit("/home/me/Documents", "Documents", true), hit("/home/me/report.pdf", "report.pdf", false)]);
        list.extend(late, &recent, 0);
        let at = |list: &List, title: &str| list.shown.iter().position(|item| item.title == title).unwrap();
        let report = at(&list, "report.pdf");
        assert!(list.point(report) && !list.point(report), "the pointer selects a row once");
        let selected = list.selected().cloned().unwrap();
        assert_eq!((selected.secondary.as_ref().map(|second| second.label), selected.complete), (Some("Show in folder"), None));
        assert_eq!(list.pick(report, true).map(|(_, action)| action.run), Some(Do::Reveal("/home/me/report.pdf".into())));
        assert_eq!(list.pick(report, false).map(|(_, action)| action.run), Some(Do::Open("/home/me/report.pdf".into())));
        let folder = at(&list, "Documents");
        list.point(folder);
        assert_eq!(list.selected().and_then(|item| item.complete.as_deref()), Some("/home/me/Documents/"));
    }

    #[test]
    fn keeps_the_selection_when_late_results_arrive() {
        let recent = Recent::load(None);
        let late = || Lookup::Files("fi".into()).items(&[hit("/home/me/final.pdf", "final.pdf", false)]);
        let mut list = open("fi", true);
        list.step(1);
        let chosen = list.selected().map(|item| item.key.clone());
        list.extend(late(), &recent, 0);
        assert!(titles(&list).contains(&"final.pdf"));
        assert_eq!(list.selected().map(|item| item.key.clone()), chosen);
        // Untouched, the selection stays on the best result, wherever the late ones land.
        let mut list = open("fi", true);
        list.extend(late(), &recent, 0);
        assert_eq!(list.index, 0);
    }

    #[test]
    fn does_nothing_on_enter_with_nothing_to_run_or_no_second_action() {
        let mut list = open(">", true);
        assert!(titles(&list).is_empty());
        assert_eq!(enter(&mut list), None);
        assert_eq!(empty_text(&parse_query(">")), "Type a command line to run in a new terminal window.");
        let mut list = open("firefox", true);
        assert_eq!(list.pick(list.index, true), None);
        assert_eq!(list.pick(99, false), None);
    }

    #[test]
    fn says_why_the_list_is_empty() {
        assert!(empty_text(&parse_query("")).starts_with("Type to find apps, files and commands."));
        assert_eq!(empty_text(&parse_query("zzzz")), "Nothing found.");
        assert_eq!(empty_text(&parse_query("?")), "Type what to search the web for.");
        assert_eq!(empty_text(&parse_query("=")), "Type a calculation, like 12 * (3 + 4) or sqrt(2).");
        assert_eq!(empty_text(&parse_query("/nowhere/")), "Nothing there.");
        assert!(titles(&open("", true)).is_empty(), "nothing typed, nothing remembered");
    }

    #[test]
    fn shows_what_was_run_before_when_nothing_is_typed() {
        let (apps, commands, mut recent) = (installed(), listed(), Recent::load(None));
        recent.note("app:files", 1);
        recent.note("system:lock", 2);
        recent.note("system:lock", 3);
        let sources = Sources { apps: &apps, commands: &commands, confirm: true, engine: engine(None), separators: Separators::of("en") };
        let mut list = List::default();
        list.start(search(&parse_query(""), &sources, Memory { recent: &recent, now: 3 }), &recent, 3);
        assert_eq!(titles(&list), ["Lock", "Files"]);
    }

    #[test]
    fn marks_the_matched_characters() {
        assert_eq!(highlight("Firefox", &[0, 1, 4]), [0..2, 4..5]);
        assert_eq!(highlight("Café crème", &[3, 4, 5, 7]), [3..7, 8..10]);
        assert!(highlight("Firefox", &[]).is_empty() && highlight("", &[0]).is_empty());
    }

    #[test]
    fn gives_an_app_its_initial_and_one_with_no_name_a_question_mark() {
        assert_eq!(initial(" ").0, "?");
        assert_eq!(initial("firefox").0, "F");
        let (_, hue) = initial("Firefox");
        assert!((0.0..360.0).contains(&hue) && hue == initial("Firefox").1 && hue != initial("Files").1);
    }
}
