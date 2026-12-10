//! What the speech widgets' Settings panels share: the rows they are drawn with, the engine picker
//! (the feature's own model on this computer, or one of the AI providers set up in Settings → AI
//! providers, then that provider's model and voice), and the picker of a model downloaded to this
//! computer, with its download.

use std::sync::Arc;

use ain_core::{
    Res,
    features::{ModelInfo, Status, dictation::Dictation, tts::Tts},
    providers::{self, Provider},
};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext, Context, Div, Entity, Focusable, FontWeight, IntoElement, ParentElement, Render,
    SharedString, Styled, Subscription, Window,
    component::{
        ActiveTheme, IndexPath, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputEvent, InputState},
        progress::Progress,
        searchable_list::SearchableListItem,
        select::{Select, SelectEvent, SelectState},
        v_flex,
    },
    div,
    prelude::FluentBuilder,
    px,
};
use serde::Deserialize;
use serde_json::Value;

use super::dictation::{Speedometer, downloading, now_ms, progress_of, size};
use crate::app::{self, Ain};

/// A panel's groups, one under the other, as the page they are on lays its own.
pub(super) fn panel() -> Div {
    v_flex().gap_5()
}

/// Settings that belong together, in a card under a title: the page's own groups look the same.
pub(super) fn section(title: &'static str, rows: Vec<AnyElement>, cx: &App) -> Div {
    let theme = cx.theme();
    let (border, muted) = (theme.border, theme.muted_foreground);
    let rows = rows
        .into_iter()
        .enumerate()
        .map(|(at, row)| div().when_some((at > 0).then_some(border), |row, border| row.border_t_1().border_color(border)).child(row));
    let card = v_flex().rounded(px(10.0)).border_1().border_color(border).bg(theme.secondary.opacity(0.35)).overflow_hidden();
    v_flex().gap_2().child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(title)).child(card.children(rows))
}

/// A small line of secondary text.
pub(super) fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_xs().text_color(cx.theme().muted_foreground).child(text.into())
}

/// A label with its hint under it: the left side of a row.
pub(super) fn caption(label: &'static str, hint: impl Into<SharedString>, cx: &App) -> Div {
    let hint: SharedString = hint.into();
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_0p5()
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
        .when(!hint.is_empty(), |caption| caption.child(note(hint, cx)))
}

/// One setting: its label and hint on the left, its control on the right.
pub(super) fn field(label: &'static str, hint: impl Into<SharedString>, control: impl IntoElement, cx: &App) -> AnyElement {
    h_flex()
        .items_center()
        .justify_between()
        .gap_4()
        .px_4()
        .py_3()
        .child(caption(label, hint, cx))
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A download's bar, `progress` (0–1) of the way.
pub(super) fn progress_bar(id: &'static str, progress: f32) -> Div {
    div().pt_1().child(Progress::new(id).value(progress * 100.0))
}

/// Runs `then` on this view with its window, once what the view is doing now is over: for what a
/// backend event changes in a control that needs the window to change.
pub(super) fn in_window<V: 'static>(
    window: AnyWindowHandle,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, &mut Window, &mut Context<V>) + 'static,
) {
    let view = cx.weak_entity();
    cx.defer(move |cx| {
        // The window may have closed meanwhile, and the view with it.
        _ = window.update(cx, |_, window, cx| view.update(cx, |view, cx| then(view, window, cx)));
    });
}

/// Runs `job` off the main thread (it reads the disk, the credential store or the network); a
/// failure is logged, named by `what`.
pub(super) fn in_background(cx: &mut App, what: &'static str, job: impl FnOnce() -> Res<()> + Send + 'static) {
    cx.background_spawn(async move {
        if let Err(e) = job() {
            eprintln!("ain: {what}: {e}");
        }
    })
    .detach();
}

/// One line of a drop-down: what is stored, its name, and what the list says beside it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Entry {
    pub value: SharedString,
    pub label: SharedString,
    /// One line under the name; "" for none.
    pub detail: SharedString,
    /// A figure at the end of the line (a size); "" for none.
    pub meta: SharedString,
    /// A small tag ("Downloaded"); "" for none.
    pub badge: SharedString,
}

impl Entry {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self { value: value.into(), label: label.into(), ..Self::default() }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = meta.into();
        self
    }

    pub fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = badge.into();
        self
    }
}

impl SearchableListItem for Entry {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, tag) = (theme.muted_foreground, theme.secondary);
        // The list sizes a line to what it holds: the figure goes before the detail, which may be cut short.
        let under = [self.meta.as_ref(), self.detail.as_ref()].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" · ");
        let name = h_flex().items_center().gap_2().child(self.label.clone()).when(!self.badge.is_empty(), |name| {
            name.child(div().flex_none().px_1p5().rounded(px(5.0)).bg(tag).text_xs().text_color(muted).child(self.badge.clone()))
        });
        v_flex().min_w_0().child(name).when(!under.is_empty(), |line| line.child(div().text_xs().text_color(muted).truncate().child(under)))
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}

/// The narrowest a drop-down's list opens: room for a line's detail.
const MENU_WIDTH: f32 = 340.0;

/// A drop-down whose lines can change while it is shown (models get downloaded, microphones plugged in).
pub(super) struct Menu {
    entries: Vec<Entry>,
    state: Entity<SelectState<Vec<Entry>>>,
    _picked: Subscription,
}

impl Menu {
    /// A drop-down of `entries` showing `chosen`; `on_pick` gets the value picked.
    pub fn new<V: 'static>(
        entries: Vec<Entry>,
        chosen: &str,
        window: &mut Window,
        cx: &mut Context<V>,
        on_pick: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let at = position(&entries, chosen);
        let state = cx.new(|cx| SelectState::new(entries.clone(), at, window, cx));
        let picked = cx.subscribe_in(&state, window, move |view, _, event: &SelectEvent<Vec<Entry>>, window, cx| {
            let SelectEvent::Confirm(Some(value)) = event else { return };
            on_pick(view, value, window, cx);
        });
        Self { entries, state, _picked: picked }
    }

    /// Lists `entries` with `chosen` picked, or nothing picked when it isn't one of them.
    pub fn show(&mut self, entries: Vec<Entry>, chosen: &str, window: &mut Window, cx: &mut App) {
        if entries != self.entries {
            self.entries = entries.clone();
            self.state.update(cx, |state, cx| state.set_items(entries, window, cx));
        }
        let wanted = position(&self.entries, chosen);
        if self.state.read(cx).selected_index(cx) != wanted {
            self.state.update(cx, |state, cx| state.set_selected_index(wanted, window, cx));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The drop-down, `width` px wide.
    pub fn render(&self, width: f32, placeholder: &'static str) -> Div {
        div().w(px(width)).child(Select::new(&self.state).placeholder(placeholder).menu_width(px(width.max(MENU_WIDTH))))
    }
}

fn position(entries: &[Entry], chosen: &str) -> Option<IndexPath> {
    entries.iter().position(|entry| entry.value.as_ref() == chosen).map(IndexPath::new)
}

/// A one-line box to type a text in, meant once Enter is pressed or the box is left.
pub(super) struct Line {
    state: Entity<InputState>,
    _edited: Subscription,
}

impl Line {
    /// A box holding `value`; `on_done` gets the text, trimmed, when the edit ends.
    pub fn new<V: 'static>(
        value: &str,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<V>,
        on_done: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let value = value.to_string();
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
        let edited = cx.subscribe_in(&state, window, move |view, state, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = state.read(cx).value();
                on_done(view, text.trim(), window, cx);
            }
        });
        Self { state, _edited: edited }
    }

    /// Shows `value`, when the settings changed somewhere else; a box being typed in is left alone.
    pub fn sync(&self, value: &str, window: &mut Window, cx: &mut App) {
        let state = self.state.read(cx);
        if !state.focus_handle(cx).is_focused(window) && state.value().as_ref() != value {
            let value = value.to_string();
            self.state.update(cx, |state, cx| state.set_value(value, window, cx));
        }
    }

    /// The box, `width` px wide.
    pub fn render(&self, width: f32) -> Div {
        div().w(px(width)).child(Input::new(&self.state))
    }
}

/// What an AI feature asks of a provider: speech to text, text to speech, a speech-to-speech
/// server it talks with (no model to pick), or a chat model working on text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Capability {
    Stt,
    Tts,
    S2s,
    Text,
}

/// How a feature's own engine (the "" choice) is named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Own {
    pub label: &'static str,
    pub detail: &'static str,
}

pub(super) const ON_THIS_COMPUTER: Own =
    Own { label: "On this computer", detail: "The model downloaded below; nothing leaves the computer" };

const OPENAI_VOICES: &[&str] = &["alloy", "ash", "ballad", "coral", "echo", "fable", "nova", "onyx", "sage", "shimmer"];

/// The models worth suggesting for a provider started from `preset` (as Settings → AI providers
/// names them); none for a custom server, which lists its own.
fn preset_models(preset: &str, capability: Capability) -> &'static [&'static str] {
    match (preset, capability) {
        ("openai", Capability::Stt) => &["gpt-4o-mini-transcribe", "gpt-4o-transcribe", "whisper-1"],
        ("openai", Capability::Tts) => &["gpt-4o-mini-tts", "tts-1", "tts-1-hd"],
        ("openai", Capability::Text) => &["gpt-4.1-mini", "gpt-4o-mini", "gpt-4.1"],
        ("groq", Capability::Stt) => &["whisper-large-v3-turbo", "whisper-large-v3"],
        ("groq", Capability::Text) => &["llama-3.3-70b-versatile", "llama-3.1-8b-instant"],
        ("mistral", Capability::Stt) => &["voxtral-mini-latest"],
        ("mistral", Capability::Text) => &["mistral-small-latest", "mistral-medium-latest"],
        _ => &[],
    }
}

/// Text to speech's voices, for a provider started from `preset`.
fn preset_voices(preset: &str) -> &'static [&'static str] {
    if preset == "openai" { OPENAI_VOICES } else { &[] }
}

/// A provider of an online service the app knows, rather than a custom server.
fn is_known(preset: &str) -> bool {
    matches!(preset, "openai" | "groq" | "mistral")
}

/// A stored provider that reads, with the preset it started from.
struct Listed {
    provider: Provider,
    preset: String,
}

/// The providers the settings list, skipping any the core couldn't use.
fn listed(providers: &[Value]) -> Vec<Listed> {
    let preset = |stored: &Value| stored.get("preset").and_then(Value::as_str).unwrap_or("custom").to_string();
    providers.iter().filter_map(|stored| Some(Listed { provider: Provider::deserialize(stored).ok()?, preset: preset(stored) })).collect()
}

fn find(providers: &[Value], id: &str) -> Option<Listed> {
    listed(providers).into_iter().find(|listed| listed.provider.id == id)
}

/// The engines to choose from: the feature's own first, then the providers, and the chosen one
/// even if it was removed.
pub(super) fn engine_entries(providers: &[Value], chosen: &str, own: Own) -> Vec<Entry> {
    let listed = listed(providers);
    let known = chosen.is_empty() || listed.iter().any(|listed| listed.provider.id == chosen);
    let mut entries = vec![Entry::new("", own.label).detail(own.detail)];
    entries.extend(listed.into_iter().map(|Listed { provider, preset }| {
        Entry::new(provider.id, provider.name).detail(provider.base_url).badge(if is_known(&preset) { "" } else { "Custom" })
    }));
    if !known {
        entries.push(Entry::new(chosen.to_string(), "Removed provider").detail("Choose another, or add it again in AI providers"));
    }
    entries
}

/// Models worth suggesting: the preset's, then those the provider listed.
pub(super) fn suggestions(preset: &str, capability: Capability, listed: &[String]) -> Vec<String> {
    let mut models: Vec<String> = Vec::new();
    for model in preset_models(preset, capability).iter().copied().chain(listed.iter().map(String::as_str)) {
        if !models.iter().any(|known| known == model) {
            models.push(model.to_string());
        }
    }
    models
}

/// What picking the engine `id` saves: the engine, and for a provider with models to pick, its
/// first suggested model (and voice, for text to speech), or none.
pub(super) fn engine_patch(providers: &[Value], id: &str, capability: Capability) -> Vec<(&'static str, String)> {
    let mut patch = vec![("engine", id.to_string())];
    if let (Some(listed), true) = (find(providers, id), capability != Capability::S2s) {
        let first = |list: &[&str]| list.first().copied().unwrap_or_default().to_string();
        patch.push(("remoteModel", first(preset_models(&listed.preset, capability))));
        if capability == Capability::Tts {
            patch.push(("remoteVoice", first(preset_voices(&listed.preset))));
        }
    }
    patch
}

/// What the engine picker says under its name: where to add a provider, where the speech is sent,
/// or that the chosen provider is gone; "" when there is nothing to say.
pub(super) fn engine_hint(providers: &[Value], engine: &str) -> String {
    if engine.is_empty() {
        return if listed(providers).is_empty() {
            "To use an online service or your own server instead, add it in Settings → AI providers.".into()
        } else {
            String::new()
        };
    }
    match find(providers, engine) {
        Some(listed) => format!("Sent to {}", listed.provider.base_url),
        None => "This provider was removed: choose another engine.".into(),
    }
}

/// Whether `widget` runs on this computer: its "engine" option picks no provider.
pub(super) fn is_local(widget: &str, cx: &App) -> bool {
    cx.global::<Ain>().settings.text(widget, "engine").unwrap_or("").is_empty()
}

fn entries_of(texts: &[String]) -> Vec<Entry> {
    texts.iter().map(|text| Entry::new(text.clone(), text.clone())).collect()
}

/// A widget's engine picker: its own engine or a provider, then the provider's model (and voice),
/// typed or picked among the preset's and those the provider reports. Saved in the widget's
/// options "engine", "remoteModel" and "remoteVoice".
pub(super) struct Engine {
    widget: &'static str,
    capability: Capability,
    own: Own,
    engines: Menu,
    model: Line,
    voice: Line,
    /// The models suggested for the chosen provider.
    models: Menu,
    voices: Menu,
    /// The models the provider reported.
    reported: Vec<String>,
    /// The provider whose models were asked for.
    asked: String,
    _settings: Subscription,
}

impl Engine {
    pub fn new(widget: &'static str, capability: Capability, own: Own, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let save = move |cx: &mut App, key: &'static str, value: &str| {
            if cx.global::<Ain>().settings.text(widget, key).unwrap_or("") != value {
                let value = value.to_string();
                app::save(cx, |settings| settings.set_option(widget, key, value.into()));
            }
        };
        let engines = Menu::new(Vec::new(), "", window, cx, move |engine: &mut Self, id, _, cx| {
            let patch = engine_patch(&cx.global::<Ain>().settings.providers, id, engine.capability);
            app::save(cx, |settings| {
                for (key, value) in patch {
                    settings.set_option(widget, key, value.into());
                }
            });
        });
        let model_hint = match capability {
            Capability::Stt => "whisper-1",
            Capability::Text => "gpt-4.1-mini",
            Capability::Tts | Capability::S2s => "tts-1",
        };
        let mut engine = Self {
            widget,
            capability,
            own,
            engines,
            model: Line::new("", model_hint, window, cx, move |_, text, _, cx| save(cx, "remoteModel", text)),
            voice: Line::new("", "The provider's default", window, cx, move |_, text, _, cx| save(cx, "remoteVoice", text)),
            // What is picked goes to the box beside; the menu then offers again, even what is chosen already.
            models: Menu::new(Vec::new(), "", window, cx, move |engine: &mut Self, model, window, cx| {
                save(cx, "remoteModel", model);
                engine.sync(window, cx);
            }),
            voices: Menu::new(Vec::new(), "", window, cx, move |engine: &mut Self, voice, window, cx| {
                save(cx, "remoteVoice", voice);
                engine.sync(window, cx);
            }),
            reported: Vec::new(),
            asked: String::new(),
            _settings: cx.observe_global_in::<Ain>(window, |engine, window, cx| {
                engine.sync(window, cx);
                cx.notify();
            }),
        };
        engine.sync(window, cx);
        engine
    }

    fn option(&self, key: &str, cx: &App) -> String {
        cx.global::<Ain>().settings.text(self.widget, key).unwrap_or("").trim().to_string()
    }

    /// Shows the settings as they are now: the providers to choose from, the one chosen, its model and voice.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let providers = cx.global::<Ain>().settings.providers.clone();
        let (engine, model, voice) = (self.option("engine", cx), self.option("remoteModel", cx), self.option("remoteVoice", cx));
        self.engines.show(engine_entries(&providers, &engine, self.own), &engine, window, cx);
        self.model.sync(&model, window, cx);
        self.voice.sync(&voice, window, cx);
        let chosen = find(&providers, &engine).filter(|_| self.capability != Capability::S2s);
        let (models, voices) = match &chosen {
            Some(listed) => (suggestions(&listed.preset, self.capability, &self.reported), preset_voices(&listed.preset)),
            None => (Vec::new(), &[][..]),
        };
        // What is chosen shows in the box beside: these only offer, with nothing picked.
        self.models.show(entries_of(&models), "", window, cx);
        self.voices.show(voices.iter().map(|&voice| Entry::new(voice, voice)).collect(), "", window, cx);
        if let Some(listed) = chosen {
            self.ask(listed.provider, window, cx);
        }
    }

    /// Asks `provider` for its models, once: they are offered alongside the preset's when they arrive.
    fn ask(&mut self, provider: Provider, window: &mut Window, cx: &mut Context<Self>) {
        if self.asked == provider.id {
            return;
        }
        self.asked.clone_from(&provider.id);
        self.reported.clear();
        let id = provider.id.clone();
        let asked = cx.background_spawn(async move { providers::models(&provider) });
        cx.spawn_in(window, async move |engine, cx| {
            // A provider that can't list its models still takes one typed.
            let Ok(reported) = asked.await else { return };
            _ = engine.update_in(cx, |engine, window, cx| {
                // Unless another provider was chosen meanwhile.
                if engine.asked == id {
                    engine.reported = reported;
                    engine.sync(window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Engine {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let providers = &cx.global::<Ain>().settings.providers;
        let engine = self.option("engine", cx);
        let remote = !engine.is_empty();
        // A text typed, with what is suggested for it beside it when there is something to suggest.
        let typed = |line: &Line, menu: &Menu| {
            h_flex()
                .items_center()
                .gap_2()
                .child(line.render(210.0))
                .when(!menu.is_empty(), |typed| typed.child(menu.render(140.0, "Suggestions")))
        };
        let mut rows = vec![field("Engine", engine_hint(providers, &engine), self.engines.render(300.0, "Engine"), cx)];
        if remote && self.capability != Capability::S2s {
            rows.push(field("Provider model", "", typed(&self.model, &self.models), cx));
        }
        if remote && self.capability == Capability::Tts {
            rows.push(field("Provider voice", "", typed(&self.voice, &self.voices), cx));
        }
        section("Runs on", rows, cx)
    }
}

/// What a model's files row asks of the feature that owns the model.
pub(super) trait ModelFiles: Send + Sync + 'static {
    /// Starts downloading the chosen model.
    fn download(&self) -> Res<()>;
    /// Stops a download in progress, or deletes the downloaded model.
    fn remove(&self) -> Res<()>;
    fn open_folder(&self) -> Res<()>;
}

impl ModelFiles for Dictation {
    fn download(&self) -> Res<()> {
        self.download_model()
    }

    fn remove(&self) -> Res<()> {
        self.delete_model()
    }

    fn open_folder(&self) -> Res<()> {
        self.open_model_dir()
    }
}

impl ModelFiles for Tts {
    fn download(&self) -> Res<()> {
        self.download_model()
    }

    fn remove(&self) -> Res<()> {
        self.delete_model()
    }

    fn open_folder(&self) -> Res<()> {
        self.open_model_dir()
    }
}

/// What a model's files row's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FilesAction {
    Download,
    Stop,
    Remove,
}

/// What Settings says about the chosen model, and what its button does there.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct FilesSetup {
    pub detail: String,
    pub action: FilesAction,
    pub label: String,
    /// How far a download is (0–1); none when nothing downloads.
    pub progress: Option<f32>,
}

pub(super) fn model_setup(status: &Status) -> FilesSetup {
    let setup = |detail: String, action, label: String| FilesSetup { detail, action, label, progress: None };
    match status {
        Status::Missing { size: bytes } => setup("Not downloaded".into(), FilesAction::Download, format!("Download · {}", size(*bytes))),
        Status::Downloading { received, total } => FilesSetup {
            progress: Some(progress_of(*received, *total)),
            ..setup(downloading(*received, *total), FilesAction::Stop, "Stop".into())
        },
        Status::Ready => setup("Downloaded".into(), FilesAction::Remove, "Remove".into()),
        Status::Error { message } => setup(format!("Download failed: {message}"), FilesAction::Download, "Retry".into()),
    }
}

/// A feature's models as Settings lists them: what each is, its size, and whether it's downloaded.
/// `names` are `(id, name)`, `sizes` `(id, bytes)` as the backend's catalogue gives them.
pub(super) fn model_entries(
    names: &[(&'static str, &'static str)],
    about: fn(&str) -> &'static str,
    sizes: &[(&'static str, u64)],
    installed: &[&str],
) -> Vec<Entry> {
    let entry = |&(id, name): &(&'static str, &'static str)| {
        let bytes = sizes.iter().find(|(model, _)| *model == id).map(|(_, bytes)| size(*bytes)).unwrap_or_default();
        Entry::new(id, name).detail(about(id)).meta(bytes).badge(if installed.contains(&id) { "Downloaded" } else { "" })
    };
    names.iter().map(entry).collect()
}

/// A feature's model on this computer, as its panel shows it: the model picker, and the chosen
/// model's files with the buttons to show, download, stop or remove them.
pub(super) struct Models {
    /// What the picker's row is called: "Speech model", "Voice model".
    title: &'static str,
    names: &'static [(&'static str, &'static str)],
    about: fn(&str) -> &'static str,
    sizes: Vec<(&'static str, u64)>,
    files: Arc<dyn ModelFiles>,
    menu: Menu,
    info: ModelInfo,
    meter: Speedometer,
    /// The download's speed, as the files row says it.
    speed: String,
}

impl Models {
    /// `on_pick` gets the id of the model picked: the panel saves it.
    #[allow(clippy::too_many_arguments, reason = "everything that tells one feature's models from another's")]
    pub fn new<V: 'static>(
        title: &'static str,
        names: &'static [(&'static str, &'static str)],
        about: fn(&str) -> &'static str,
        sizes: Vec<(&'static str, u64)>,
        files: Arc<dyn ModelFiles>,
        info: ModelInfo,
        window: &mut Window,
        cx: &mut Context<V>,
        on_pick: impl Fn(&mut V, &str, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let menu = Menu::new(model_entries(names, about, &sizes, &info.installed), info.model, window, cx, on_pick);
        Self { title, names, about, sizes, files, menu, info, meter: Speedometer::default(), speed: String::new() }
    }

    /// Takes what the backend says of the chosen model; `sync` then shows it in the picker.
    pub fn take(&mut self, info: ModelInfo) {
        let received = if let Status::Downloading { received, .. } = info.status { Some(received) } else { None };
        self.speed = self.meter.read(received, now_ms());
        self.info = info;
    }

    pub fn sync(&mut self, window: &mut Window, cx: &mut App) {
        self.menu.show(model_entries(self.names, self.about, &self.sizes, &self.info.installed), self.info.model, window, cx);
    }

    /// The model the backend runs: the one chosen, once a download of another is over.
    pub fn chosen(&self) -> &'static str {
        self.info.model
    }

    pub fn ready(&self) -> bool {
        self.info.status == Status::Ready
    }

    /// The picker's row, then the files' row.
    pub fn rows(&self, cx: &App) -> Vec<AnyElement> {
        let setup = model_setup(&self.info.status);
        let failed = matches!(self.info.status, Status::Error { .. });
        let files = self.files.clone();
        let folder = Button::new("model-folder").label("Show folder").small().on_click(move |_, _, cx| {
            let files = files.clone();
            in_background(cx, "couldn't open the model folder", move || files.open_folder());
        });
        let (files, action) = (self.files.clone(), setup.action);
        let act = Button::new("model-action").label(setup.label.clone()).small();
        let act = match action {
            FilesAction::Download => act.primary(),
            FilesAction::Stop => act,
            FilesAction::Remove => act.danger(),
        };
        let act = act.on_click(move |_, _, cx| {
            let files = files.clone();
            match action {
                FilesAction::Download => in_background(cx, "couldn't download the model", move || files.download()),
                FilesAction::Stop | FilesAction::Remove => in_background(cx, "couldn't stop or remove the model", move || files.remove()),
            }
        });
        let state = div()
            .text_xs()
            .text_color(if failed { cx.theme().danger } else { cx.theme().muted_foreground })
            .child(format!("{}{}", setup.detail, self.speed));
        let text = caption("Model files", "", cx)
            .child(state)
            .child(note(self.info.dir.clone(), cx).truncate())
            .children(setup.progress.map(|progress| progress_bar("model-progress", progress)));
        let files = h_flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px_4()
            .py_3()
            .child(text)
            .child(h_flex().flex_none().gap_2().child(folder).child(act))
            .into_any_element();
        vec![field(self.title, "", self.menu.render(320.0, self.title), cx), files]
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn openai() -> Value {
        json!({ "id": "openai", "name": "OpenAI", "preset": "openai", "baseUrl": "https://api.openai.com/v1", "auth": { "kind": "env", "name": "OPENAI_API_KEY" } })
    }

    fn lab() -> Value {
        json!({ "id": "lab", "name": "Lab", "preset": "custom", "baseUrl": "http://lab:8000/v1", "auth": { "kind": "none" } })
    }

    fn said(entries: &[Entry]) -> Vec<(&str, &str, &str)> {
        entries.iter().map(|entry| (entry.value.as_ref(), entry.label.as_ref(), entry.badge.as_ref())).collect()
    }

    #[test]
    fn lists_this_computer_first_then_each_provider_and_a_removed_one_while_it_is_chosen() {
        let entries = engine_entries(&[openai(), lab(), json!({ "name": "no id" })], "", ON_THIS_COMPUTER);
        assert_eq!(said(&entries), [("", "On this computer", ""), ("openai", "OpenAI", ""), ("lab", "Lab", "Custom")]);
        assert_eq!(entries[1].detail, "https://api.openai.com/v1");
        let gone = engine_entries(&[], "gone", ON_THIS_COMPUTER);
        assert_eq!(said(&gone[1..]), [("gone", "Removed provider", "")]);
        assert_eq!(engine_entries(&[lab()], "lab", ON_THIS_COMPUTER).len(), 2, "a chosen provider that is listed shows once");
    }

    #[test]
    fn names_the_features_own_engine() {
        let own = Own { label: "My server", detail: "Set below" };
        assert_eq!(engine_entries(&[lab()], "", own)[0], Entry::new("", "My server").detail("Set below"));
    }

    #[test]
    fn a_provider_starts_on_its_first_suggested_model_and_voice() {
        let providers = [openai(), lab()];
        let patch = |id, capability| engine_patch(&providers, id, capability);
        assert_eq!(
            patch("openai", Capability::Tts),
            [("engine", "openai".to_string()), ("remoteModel", "gpt-4o-mini-tts".into()), ("remoteVoice", "alloy".into())]
        );
        assert_eq!(patch("openai", Capability::Stt), [("engine", "openai".to_string()), ("remoteModel", "gpt-4o-mini-transcribe".into())]);
        assert_eq!(
            patch("lab", Capability::Tts),
            [("engine", "lab".to_string()), ("remoteModel", String::new()), ("remoteVoice", String::new())]
        );
        assert_eq!(patch("", Capability::Tts), [("engine", String::new())], "back to this computer");
    }

    #[test]
    fn a_speech_to_speech_server_has_no_model_to_pick() {
        assert_eq!(engine_patch(&[lab()], "lab", Capability::S2s), [("engine", "lab".to_string())]);
        assert!(suggestions("openai", Capability::S2s, &[]).is_empty());
    }

    #[test]
    fn offers_the_presets_models_then_those_the_provider_lists() {
        let reported = ["tts-1".to_string(), "my-tts".to_string()];
        assert_eq!(suggestions("openai", Capability::Tts, &reported), ["gpt-4o-mini-tts", "tts-1", "tts-1-hd", "my-tts"]);
        assert!(suggestions("openai", Capability::Stt, &[]).contains(&"whisper-1".to_string()));
        assert_eq!(suggestions("custom", Capability::Stt, &reported), ["tts-1", "my-tts"]);
        assert!(suggestions("custom", Capability::Tts, &[]).is_empty());
        assert!(preset_voices("openai").contains(&"nova") && preset_voices("groq").is_empty());
    }

    #[test]
    fn says_where_to_add_a_provider_where_the_speech_goes_or_that_the_provider_is_gone() {
        assert!(engine_hint(&[], "").contains("AI providers"));
        assert_eq!(engine_hint(&[lab()], ""), "");
        assert_eq!(engine_hint(&[openai()], "openai"), "Sent to https://api.openai.com/v1");
        assert_eq!(engine_hint(&[lab()], "gone"), "This provider was removed: choose another engine.");
    }

    #[test]
    fn says_what_the_models_button_does_in_each_state() {
        let said = |status| {
            let setup = model_setup(&status);
            (setup.detail, setup.action, setup.label, setup.progress)
        };
        assert_eq!(
            said(Status::Missing { size: 375_000_000 }),
            ("Not downloaded".into(), FilesAction::Download, "Download · 375 MB".into(), None)
        );
        assert_eq!(
            said(Status::Downloading { received: 100_000_000, total: 400_000_000 }),
            ("Downloading… 100 MB of 400 MB".into(), FilesAction::Stop, "Stop".into(), Some(0.25))
        );
        assert_eq!(
            said(Status::Downloading { received: 0, total: 0 }),
            ("Downloading…".into(), FilesAction::Stop, "Stop".into(), Some(0.0))
        );
        assert_eq!(said(Status::Ready), ("Downloaded".into(), FilesAction::Remove, "Remove".into(), None));
        assert_eq!(
            said(Status::Error { message: "network: timed out".into() }),
            ("Download failed: network: timed out".into(), FilesAction::Download, "Retry".into(), None)
        );
    }

    #[test]
    fn lists_the_models_with_their_size_and_whether_they_are_downloaded() {
        let names = &[("small", "Small"), ("large", "Large")];
        let about = |id: &str| if id == "small" { "Light and quick" } else { "The most accurate" };
        let entries = model_entries(names, about, &[("small", 161_000_000), ("large", 1_037_000_000)], &["large"]);
        assert_eq!(
            entries,
            [
                Entry::new("small", "Small").detail("Light and quick").meta("161 MB"),
                Entry::new("large", "Large").detail("The most accurate").meta("1.0 GB").badge("Downloaded"),
            ]
        );
        assert_eq!(model_entries(names, about, &[], &[])[0].meta, "", "a size the backend doesn't give is left out");
    }

    #[test]
    fn finds_what_is_chosen_among_a_menus_lines() {
        let entries = [Entry::new("", "System default"), Entry::new("usb", "USB microphone")];
        assert_eq!(position(&entries, "usb"), Some(IndexPath::new(1)));
        assert_eq!(position(&entries, ""), Some(IndexPath::new(0)));
        assert_eq!(position(&entries, "gone"), None);
    }
}
