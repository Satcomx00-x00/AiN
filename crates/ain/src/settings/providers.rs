//! Settings → AI providers: the online services and OpenAI-compatible servers every AI feature
//! may use instead of its model on this computer, each with its address and how it authenticates.
//!
//! The settings keep them as JSON, in the shape the core reads (`ain_core::providers::Provider`)
//! plus the `preset` each started from; they are edited here as JSON too, so nothing another
//! version wrote in them is lost.

use ain_core::providers::{self, Provider};
use gpui_kit::{
    AnyElement, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{
    Section,
    controls::{Choice, Edit, Picker, TextBox, badge, caption, card, note, page, row, segmented, subhead, tile, wide_row},
};
use crate::app::{self, Ain};

const LEAD: &str = "Online services, or your own OpenAI-compatible server, that the AI features can use instead of a model on this computer: pick one on the Dictation, Read aloud or Conversation page.";

/// A provider the app knows: its address, and where its key usually is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    /// The environment variable its key is usually in; `None` for an open server.
    pub env: Option<&'static str>,
}

/// Known providers, then a custom OpenAI-compatible server (a gateway, vLLM, LocalAI…).
pub const PRESETS: &[Preset] = &[
    Preset { id: "openai", name: "OpenAI", base_url: "https://api.openai.com/v1", env: Some("OPENAI_API_KEY") },
    Preset { id: "groq", name: "Groq", base_url: "https://api.groq.com/openai/v1", env: Some("GROQ_API_KEY") },
    Preset { id: "mistral", name: "Mistral", base_url: "https://api.mistral.ai/v1", env: Some("MISTRAL_API_KEY") },
    Preset { id: "custom", name: "Custom (OpenAI-compatible)", base_url: "http://localhost:8000/v1", env: None },
];

/// The preset with this id; anything else is a custom server.
pub fn preset_by_id(id: &str) -> &'static Preset {
    PRESETS.iter().find(|preset| preset.id == id).unwrap_or(&PRESETS[PRESETS.len() - 1])
}

/// Where `preset` points: the address the core reports (its `AIN_PROVIDER_*_URL` override, if set).
pub fn address_of(preset: &Preset, urls: &providers::PresetUrls) -> String {
    match preset.id {
        "openai" => urls.openai.clone(),
        "groq" => urls.groq.clone(),
        "mistral" => urls.mistral.clone(),
        _ => urls.custom.clone(),
    }
}

/// `provider`, at `address` rather than where its preset is built to point.
pub fn at_address(mut provider: Value, address: &str) -> Value {
    if let Some(provider) = provider.as_object_mut().filter(|_| !address.trim().is_empty()) {
        provider.insert("baseUrl".into(), address.trim().into());
    }
    provider
}

const AUTH_CHOICES: &[(&str, &str)] = &[("none", "None"), ("env", "Variable"), ("file", "File")];

/// A text of a stored provider; "" when it isn't there.
fn text<'a>(provider: &'a Value, key: &str) -> &'a str {
    provider.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// How a stored provider authenticates: "none", "env" or "file".
pub fn auth_kind(provider: &Value) -> &'static str {
    match provider.get("auth").map(|auth| text(auth, "kind")) {
        Some("env") => "env",
        Some("file") => "file",
        _ => "none",
    }
}

/// The authentication of `kind`, keeping what `was` there when it is of that kind already: what
/// was typed for another kind is lost.
pub fn auth_of(kind: &str, was: Option<&Value>) -> Value {
    match (kind, was) {
        (_, Some(was)) if text(was, "kind") == kind && kind != "none" => was.clone(),
        ("env", _) => json!({ "kind": "env", "name": "" }),
        ("file", _) => json!({ "kind": "file", "path": "" }),
        _ => json!({ "kind": "none" }),
    }
}

/// A new provider from `preset`, with an id none of `taken` has.
pub fn new_provider(preset: &Preset, taken: &[&str]) -> Value {
    let (mut id, mut name) = (preset.id.to_string(), preset.name.to_string());
    let mut n = 2;
    while taken.contains(&id.as_str()) {
        (id, name) = (format!("{}-{n}", preset.id), format!("{} {n}", preset.name));
        n += 1;
    }
    let auth = preset.env.map_or_else(|| json!({ "kind": "none" }), |name| json!({ "kind": "env", "name": name }));
    json!({ "id": id, "name": name, "preset": preset.id, "baseUrl": preset.base_url, "auth": auth })
}

/// An environment variable's name, as every shell accepts it.
fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && name.len() <= 128
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// What's wrong with a provider, for Settings to say; `None` when it can be used.
pub fn problem(provider: &Value) -> Option<&'static str> {
    let url = text(provider, "baseUrl");
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    if !rest.is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace)) {
        return Some("The address must start with https:// or http://");
    }
    let auth = provider.get("auth");
    match auth_kind(provider) {
        "env" if !is_env_name(auth.map_or("", |auth| text(auth, "name"))) => {
            Some("Name the environment variable holding the token, e.g. OPENAI_API_KEY")
        }
        "file" if auth.map_or("", |auth| text(auth, "path")).trim().is_empty() => Some("Choose the file holding the token"),
        _ => None,
    }
}

/// Whether a problem is about the address rather than the authentication.
fn about_address(problem: &str) -> bool {
    problem.starts_with("The address")
}

/// "Test connection": the provider's models, in a line.
pub fn test_result(models: &[String]) -> String {
    if models.is_empty() {
        return "Connected, but it lists no models".into();
    }
    let shown = models.iter().take(6).map(String::as_str).collect::<Vec<_>>().join(", ");
    let (plural, more) = (if models.len() == 1 { "" } else { "s" }, if models.len() > 6 { "…" } else { "" });
    format!("Connected · {} model{plural}: {shown}{more}", models.len())
}

/// `providers` with `edit` applied to the one called `id`.
pub fn edited(providers: &[Value], id: &str, edit: impl FnOnce(&mut Map<String, Value>)) -> Vec<Value> {
    let mut next = providers.to_vec();
    if let Some(provider) = next.iter_mut().find(|provider| text(provider, "id") == id).and_then(Value::as_object_mut) {
        edit(provider);
    }
    next
}

/// `providers` without the one called `id`.
pub fn without(providers: &[Value], id: &str) -> Vec<Value> {
    providers.iter().filter(|provider| text(provider, "id") != id).cloned().collect()
}

/// Changes the stored provider `id` and saves the settings.
fn change(cx: &mut App, id: &str, edit: impl FnOnce(&mut Map<String, Value>)) {
    app::save(cx, |settings| settings.providers = edited(&settings.providers, id, edit));
}

/// How a connection test stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Test {
    Busy,
    Passed(String),
    Failed(String),
}

/// One provider's boxes, kept while the provider is listed.
struct Card {
    id: String,
    name: TextBox,
    url: TextBox,
    env: TextBox,
    path: TextBox,
    test: Option<Test>,
}

pub struct Providers {
    /// What "Add" adds.
    preset: Picker,
    cards: Vec<Card>,
    _settings: Subscription,
}

impl Providers {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let presets = PRESETS.iter().map(|preset| Choice::new(preset.id, preset.name)).collect();
        let settings = cx.observe_global_in::<Ain>(window, |providers, window, cx| {
            providers.sync(window, cx);
            cx.notify();
        });
        let mut providers =
            Self { preset: Picker::new(presets, PRESETS[0].id, false, window, cx, |_, _| {}), cards: Vec::new(), _settings: settings };
        providers.sync(window, cx);
        providers
    }

    /// Brings the cards in step with the stored providers: one each, showing what is stored.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stored = cx.global::<Ain>().settings.providers.clone();
        let ids: Vec<&str> = stored.iter().map(|provider| text(provider, "id")).collect();
        if ids != self.cards.iter().map(|card| card.id.as_str()).collect::<Vec<_>>() {
            let mut old = std::mem::take(&mut self.cards);
            self.cards = stored
                .iter()
                .map(|provider| {
                    // A card that stays keeps its boxes, and what its test said.
                    let kept = old.iter().position(|card| card.id == text(provider, "id")).map(|at| old.swap_remove(at));
                    kept.unwrap_or_else(|| Self::card(provider, window, cx))
                })
                .collect();
        }
        for (card, provider) in self.cards.iter().zip(&stored) {
            let auth = provider.get("auth");
            card.name.sync(text(provider, "name"), window, cx);
            card.url.sync(text(provider, "baseUrl"), window, cx);
            if auth_kind(provider) == "env" {
                card.env.sync(auth.map_or("", |auth| text(auth, "name")), window, cx);
            }
            if auth_kind(provider) == "file" {
                card.path.sync(auth.map_or("", |auth| text(auth, "path")), window, cx);
            }
        }
    }

    fn card(provider: &Value, window: &mut Window, cx: &mut Context<Self>) -> Card {
        let id = text(provider, "id").to_string();
        let preset = preset_by_id(text(provider, "preset"));
        let auth = provider.get("auth");
        // Each box saves its text when the edit ends.
        let saving = |id: &str, save: fn(&mut Map<String, Value>, &str)| {
            let id = id.to_string();
            move |_: &mut Self, edit: Edit, typed: &str, _: &mut Window, cx: &mut Context<Self>| {
                if edit == Edit::Done {
                    change(cx, &id, |provider| save(provider, typed.trim()));
                }
            }
        };
        let name = TextBox::line(text(provider, "name"), preset.name, false, window, cx, {
            let id = id.clone();
            move |providers: &mut Self, edit, typed, window, cx| {
                if edit != Edit::Done {
                    return;
                }
                // A provider keeps a name: left empty, the box shows the saved one again.
                match typed.trim() {
                    "" => providers.sync(window, cx),
                    name => change(cx, &id, |provider| _ = provider.insert("name".into(), name.into())),
                }
            }
        });
        let url = TextBox::line(
            text(provider, "baseUrl"),
            &address_of(preset, &providers::preset_urls()),
            false,
            window,
            cx,
            saving(&id, |provider, url| _ = provider.insert("baseUrl".into(), url.into())),
        );
        let env = TextBox::line(
            auth.filter(|_| auth_kind(provider) == "env").map_or("", |auth| text(auth, "name")),
            "OPENAI_API_KEY",
            false,
            window,
            cx,
            saving(&id, |provider, name| _ = provider.insert("auth".into(), json!({ "kind": "env", "name": name }))),
        );
        let path = TextBox::line(
            auth.filter(|_| auth_kind(provider) == "file").map_or("", |auth| text(auth, "path")),
            "/run/secrets/ai-token",
            false,
            window,
            cx,
            saving(&id, |provider, path| _ = provider.insert("auth".into(), json!({ "kind": "file", "path": path }))),
        );
        Card { id, name, url, env, path, test: None }
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let preset = preset_by_id(self.preset.value(cx).as_deref().unwrap_or_default());
        app::save(cx, |settings| {
            let taken: Vec<&str> = settings.providers.iter().map(|provider| text(provider, "id")).collect();
            let provider = at_address(new_provider(preset, &taken), &address_of(preset, &providers::preset_urls()));
            settings.providers.push(provider);
        });
    }

    fn set_test(&mut self, id: &str, test: Test, cx: &mut Context<Self>) {
        if let Some(card) = self.cards.iter_mut().find(|card| card.id == id) {
            card.test = Some(test);
            cx.notify();
        }
    }

    /// Asks the provider for its models, over the network: off the main thread.
    fn test(&mut self, id: String, cx: &mut Context<Self>) {
        let stored = cx.global::<Ain>().settings.providers.iter().find(|provider| text(provider, "id") == id).cloned();
        let Some(provider) = stored.and_then(|stored| Provider::deserialize(stored).ok()) else {
            return self.set_test(&id, Test::Failed("This provider's settings don't read".into()), cx);
        };
        self.set_test(&id, Test::Busy, cx);
        let asked = cx.background_spawn(async move { providers::models(&provider) });
        cx.spawn(async move |providers, cx| {
            let test = match asked.await {
                Ok(models) => Test::Passed(test_result(&models)),
                Err(e) => Test::Failed(e.to_string()),
            };
            let _ = providers.update(cx, |providers, cx| providers.set_test(&id, test, cx));
        })
        .detach();
    }

    /// Opens the system's file picker, and saves the file chosen there as the token's.
    fn browse(&self, id: String, cx: &mut Context<Self>) {
        let picked = cx.background_spawn(async { rfd::FileDialog::new().pick_file() });
        cx.spawn(async move |_, cx| {
            if let Some(file) = picked.await {
                let path = file.to_string_lossy().into_owned();
                cx.update(|cx| change(cx, &id, |provider| _ = provider.insert("auth".into(), json!({ "kind": "file", "path": path }))));
            }
        })
        .detach();
    }

    fn draw(&self, at: usize, provider: &Value, cx: &mut Context<Self>) -> AnyElement {
        let Some(card_state) = self.cards.get(at) else { return div().into_any_element() };
        let theme = cx.theme();
        let (border, muted, danger, success) = (theme.border, theme.muted_foreground, theme.danger, theme.success);
        let id = card_state.id.clone();
        let kind = auth_kind(provider);
        let problem = problem(provider);
        let flagged = |about_url: bool, hint: &'static str| match problem {
            Some(problem) if about_address(problem) == about_url => (problem, true),
            _ => (hint, false),
        };
        let field = |label: &'static str, (hint, wrong): (&'static str, bool), control: AnyElement, cx: &App| {
            v_flex()
                .gap_2()
                .px_4()
                .py_3()
                .border_t_1()
                .border_color(border)
                .child(caption(label, "", cx).child(div().text_xs().text_color(if wrong { danger } else { muted }).child(hint)))
                .child(control)
        };

        let auth = segmented("auth", AUTH_CHOICES, kind, cx, {
            let id = id.clone();
            move |_, kind, _, cx| {
                change(cx, &id, |provider| {
                    let auth = auth_of(kind, provider.get("auth"));
                    provider.insert("auth".into(), auth);
                })
            }
        });
        let button = |name: &str, label: &'static str| Button::new(SharedString::from(format!("{name}-{id}"))).label(label).small();
        let test =
            button("test", "Test connection").disabled(problem.is_some() || card_state.test == Some(Test::Busy)).on_click(cx.listener({
                let id = id.clone();
                move |providers, _, _, cx| providers.test(id.clone(), cx)
            }));
        let remove = button("remove", "Remove").danger().on_click({
            let id = id.clone();
            move |_, _, cx| app::save(cx, |settings| settings.providers = without(&settings.providers, &id))
        });
        let browse = button("browse", "Browse…").on_click(cx.listener({
            let id = id.clone();
            move |providers, _, _, cx| providers.browse(id.clone(), cx)
        }));
        let (result, result_color) = match &card_state.test {
            None => (String::new(), muted),
            Some(Test::Busy) => ("Connecting…".to_string(), muted),
            Some(Test::Passed(text)) => (text.clone(), success),
            Some(Test::Failed(text)) => (text.clone(), danger),
        };

        card(cx)
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .child(tile(Section::Providers.icon(), cx))
                    .child(caption(text(provider, "name").to_string(), id.clone(), cx))
                    .child(badge(preset_by_id(text(provider, "preset")).name, cx)),
            )
            .child(field("Name", ("How the AI features list it", false), card_state.name.render_wide().into_any_element(), cx))
            .child(field(
                "Address",
                flagged(true, "The API's root, before /audio/… and /models"),
                card_state.url.render_wide().into_any_element(),
                cx,
            ))
            .child(div().border_t_1().border_color(border).child(row(
                "Authentication",
                "None for an open server, else a bearer token",
                auth,
                cx,
            )))
            .when(kind == "env", |card| {
                card.child(field(
                    "Variable",
                    flagged(false, "Its value is sent as a bearer token (an API key or a JWT), read again on every request"),
                    card_state.env.render_wide().into_any_element(),
                    cx,
                ))
            })
            .when(kind == "file", |card| {
                card.child(field(
                    "File",
                    flagged(false, "Its content is sent as a bearer token (an API key or a JWT), read again on every request"),
                    h_flex().items_center().gap_2().child(card_state.path.render_wide().flex_1()).child(browse).into_any_element(),
                    cx,
                ))
            })
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(border)
                    .child(caption("Connection", "", cx).child(div().text_xs().text_color(result_color).child(result)))
                    .child(h_flex().flex_none().gap_2().child(test).child(remove)),
            )
            .into_any_element()
    }
}

impl Render for Providers {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stored = cx.global::<Ain>().settings.providers.clone();
        let add = h_flex().items_center().gap_2().child(self.preset.render(250.0)).child(
            Button::new("add-provider").label("Add").primary().small().on_click(cx.listener(|providers, _, _, cx| providers.add(cx))),
        );
        let cards: Vec<AnyElement> = stored.iter().enumerate().map(|(at, provider)| self.draw(at, provider, cx)).collect();
        page("AI providers", LEAD, cx)
            .child(card(cx).child(wide_row("Add a provider", "A known service, or any server speaking the OpenAI API", add, cx)))
            .when(!cards.is_empty(), |page| page.child(subhead("Your providers", cx)))
            .when(cards.is_empty(), |page| page.child(note("No providers yet: the AI features run on this computer.", cx)))
            .children(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(base_url: &str, auth: Value) -> Value {
        json!({ "id": "lab", "name": "Lab", "preset": "custom", "baseUrl": base_url, "auth": auth })
    }

    #[test]
    fn a_new_provider_starts_from_its_preset() {
        let openai = new_provider(preset_by_id("openai"), &[]);
        assert_eq!(
            openai,
            json!({ "id": "openai", "name": "OpenAI", "preset": "openai", "baseUrl": "https://api.openai.com/v1", "auth": { "kind": "env", "name": "OPENAI_API_KEY" } })
        );
        assert_eq!(new_provider(preset_by_id("custom"), &[])["auth"], json!({ "kind": "none" }));
        assert_eq!(preset_by_id("gone").id, "custom");
    }

    #[test]
    fn a_new_provider_starts_at_the_address_the_core_reports() {
        let urls = providers::PresetUrls {
            openai: "http://gateway.lan/openai/v1".into(),
            groq: "https://api.groq.com/openai/v1".into(),
            mistral: "https://api.mistral.ai/v1".into(),
            custom: "http://lab:8000/v1".into(),
        };
        let openai = preset_by_id("openai");
        assert_eq!(address_of(openai, &urls), "http://gateway.lan/openai/v1");
        assert_eq!(address_of(preset_by_id("custom"), &urls), "http://lab:8000/v1");
        assert_eq!(address_of(preset_by_id("unknown"), &urls), "http://lab:8000/v1");
        assert_eq!(at_address(new_provider(openai, &[]), &address_of(openai, &urls))["baseUrl"], "http://gateway.lan/openai/v1");
        assert_eq!(at_address(new_provider(openai, &[]), " ")["baseUrl"], openai.base_url, "nothing reported keeps the built-in address");
    }

    #[test]
    fn a_new_provider_gets_an_id_nothing_else_has() {
        let second = new_provider(preset_by_id("openai"), &["openai"]);
        assert_eq!((second["id"].as_str(), second["name"].as_str()), (Some("openai-2"), Some("OpenAI 2")));
        let third = new_provider(preset_by_id("openai"), &["openai", "openai-2", "groq"]);
        assert_eq!((third["id"].as_str(), third["name"].as_str()), (Some("openai-3"), Some("OpenAI 3")));
    }

    #[test]
    fn what_is_added_is_what_the_core_reads() {
        for preset in PRESETS {
            let read = Provider::deserialize(new_provider(preset, &[])).unwrap();
            assert_eq!((read.id.as_str(), read.name.as_str(), read.base_url.as_str()), (preset.id, preset.name, preset.base_url));
            assert_eq!(read.auth != providers::Auth::None, preset.env.is_some());
            assert_eq!(problem(&new_provider(preset, &[])), None, "{}", preset.id);
        }
    }

    #[test]
    fn says_what_is_wrong_with_a_provider() {
        let none = json!({ "kind": "none" });
        assert_eq!(problem(&provider("http://10.0.0.2:8000/v1", none.clone())), None);
        for bad in ["", "ftp://x", "api.openai.com/v1", "https://", "https://a b"] {
            assert_eq!(problem(&provider(bad, none.clone())), Some("The address must start with https:// or http://"), "{bad}");
        }
        for bad in ["", "1KEY", "MY KEY", "key-name"] {
            let wrong = problem(&provider("https://x/v1", json!({ "kind": "env", "name": bad })));
            assert!(wrong.is_some_and(|problem| problem.starts_with("Name the environment variable")), "{bad}");
        }
        assert_eq!(problem(&provider("https://x/v1", json!({ "kind": "env", "name": "_KEY2" }))), None);
        assert_eq!(problem(&provider("https://x/v1", json!({ "kind": "file", "path": " " }))), Some("Choose the file holding the token"));
        assert_eq!(problem(&provider("https://x/v1", json!({ "kind": "file", "path": "/run/secrets/token" }))), None);
        // The address comes first: it is what the test connects to.
        assert!(problem(&provider("x", json!({ "kind": "env", "name": "" }))).is_some_and(about_address));
    }

    #[test]
    fn switching_authentication_keeps_only_its_own_kind() {
        let env = json!({ "kind": "env", "name": "MY_KEY" });
        assert_eq!(auth_of("env", Some(&env)), env);
        assert_eq!(auth_of("file", Some(&env)), json!({ "kind": "file", "path": "" }));
        assert_eq!(auth_of("none", Some(&env)), json!({ "kind": "none" }));
        assert_eq!(auth_of("env", None), json!({ "kind": "env", "name": "" }));
        assert_eq!(auth_kind(&provider("x", env)), "env");
        assert_eq!(auth_kind(&json!({ "id": "lab" })), "none");
        assert_eq!(auth_kind(&provider("x", json!({ "kind": "oauth" }))), "none");
    }

    #[test]
    fn edits_one_provider_and_leaves_the_others() {
        let stored =
            vec![provider("http://a/v1", json!({ "kind": "none" })), json!({ "id": "other", "name": "Other", "extra": 1 }), json!("odd")];
        let next = edited(&stored, "lab", |provider| _ = provider.insert("name".into(), "Renamed".into()));
        assert_eq!(next[0]["name"], "Renamed");
        assert_eq!(next[0]["baseUrl"], "http://a/v1", "what wasn't edited stays");
        assert_eq!(next[1..], stored[1..]);
        assert_eq!(edited(&stored, "gone", |provider| provider.clear()), stored);
        assert_eq!(without(&stored, "lab"), stored[1..]);
        assert_eq!(without(&stored, "gone"), stored);
    }

    #[test]
    fn sums_up_a_connection_test() {
        let models = |n: usize| (1..=n).map(|i| format!("m{i}")).collect::<Vec<_>>();
        assert_eq!(test_result(&[]), "Connected, but it lists no models");
        assert_eq!(test_result(&models(1)), "Connected · 1 model: m1");
        assert_eq!(test_result(&models(2)), "Connected · 2 models: m1, m2");
        assert_eq!(test_result(&models(8)), "Connected · 8 models: m1, m2, m3, m4, m5, m6…");
    }
}
