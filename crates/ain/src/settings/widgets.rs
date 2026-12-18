//! Settings → Widgets: everything the island can show, and one page per widget with its shortcuts
//! and its options, drawn from the fields the widget declares, then the widget's own panel when it
//! has one.

use ain_core::secrets;
use gpui_kit::Div;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        switch::Switch,
        v_flex,
    },
    div,
    prelude::FluentBuilder,
};
use serde_json::Value;

use super::{
    HISTORY, Section,
    controls::{Choice, ColorPicker, Edit, Number, Picker, TextBox, badge, caption, card, group, note, page, row, tile, wide_row},
    pill::{side_of, zones_of},
    setup,
    shortcuts::{Shortcuts, commands_of},
};
use crate::{
    app::{self, Ain},
    config,
    options::{Field, Kind, listed, number_problem, typed_list},
    surfaces::overview,
    ui,
    widget::{CATALOGUE, Meta},
};

const CHEVRON: &str = r#"<path d="M6.5 4 10.5 8l-4 4"/>"#;

/// Where the layout shows a widget, by its places' names ("Left", "Right", "Tabs").
pub fn places_of(layout: &config::Layout, id: &str) -> Vec<&'static str> {
    zones_of(layout, id).into_iter().map(|zone| zone.name()).collect()
}

/// Where a widget shows, in words: its places on the pill, then the overview when it gives a panel
/// there and the panel isn't hidden.
pub fn shows_of(layout: &config::Layout, meta: &Meta, in_overview: bool) -> Vec<&'static str> {
    let mut places = places_of(layout, meta.id);
    if meta.overview.is_some() && in_overview {
        places.push("Overview");
    }
    places
}

/// A typed number as the field takes it, or what is wrong with it.
pub fn typed_number(kind: Kind, typed: &str) -> Result<f64, String> {
    let value = typed.trim().replace(',', ".").parse::<f64>().unwrap_or(f64::NAN);
    match number_problem(kind, value) {
        Some(problem) => Err(problem),
        None => Ok(value),
    }
}

/// A number as its box shows it: whole numbers without a fraction.
fn shown_number(value: f64) -> String {
    if value.fract() == 0.0 { format!("{value:.0}") } else { format!("{value}") }
}

fn text_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// Every widget, one per row: what it is and where it shows.
pub struct List {
    _settings: Subscription,
    _secrets: Subscription,
}

impl List {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            _settings: cx.observe_global::<Ain>(|_, cx| cx.notify()),
            _secrets: cx.observe_global::<setup::Secrets>(|_, cx| cx.notify()),
        }
    }
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (border, muted, hover) = (theme.border, theme.muted_foreground, theme.secondary.opacity(0.6));
        let layout = cx.global::<Ain>().settings.layout.clone();
        let rows = CATALOGUE.iter().enumerate().map(|(at, meta)| {
            let places = shows_of(&layout, meta, meta.overview.is_some_and(|panel| overview::panel_shown(cx, panel)));
            h_flex()
                .id(meta.id)
                .items_center()
                .gap_3()
                .px_4()
                .py_2p5()
                .cursor_pointer()
                .hover(move |row| row.bg(hover))
                .when(at > 0, |row| row.border_t_1().border_color(border))
                .on_click(move |_, _, cx| super::go(cx, &format!("widgets:{}", meta.id)))
                .child(tile(meta.icon, cx))
                .child(caption(meta.label, meta.description, cx))
                .children(setup::badge(meta, cx))
                .child(badge(if places.is_empty() { "Not placed".to_string() } else { places.join(" · ") }, cx))
                .child(ui::icon(CHEVRON).text_color(muted))
        });
        page(
            "Widgets",
            "Everything the island can show, on the pill, in the overview or on both. Open one to set it up; place it on the pill in Pill.",
            cx,
        )
        .child(card(cx).children(rows))
        .child(
            h_flex()
                .justify_end()
                .child(Button::new("edit-pill").label("Edit in Pill").small().on_click(|_, _, cx| super::go(cx, "layout"))),
        )
    }
}

/// What draws one option, with the state it keeps.
enum Control {
    Toggle,
    Slider(Number),
    /// A number typed in a box.
    Boxed(TextBox),
    Choice(Picker),
    Text(TextBox),
    Color(Entity<ColorPicker>),
    Folder(TextBox),
    /// Short texts, one per line.
    List(TextBox),
    /// Kept in the system's credential store; `saved` is `None` until the store said.
    Secret {
        typed: TextBox,
        saved: Option<bool>,
    },
}

struct OptionRow {
    field: &'static Field,
    control: Control,
}

/// A widget's options, each drawn by the control its field asks for.
pub struct Options {
    meta: &'static Meta,
    rows: Vec<OptionRow>,
    /// Beside the pill's preview: without the secrets, the way back to the defaults, or what only
    /// matters on a pill the widget isn't on.
    brief: bool,
    _settings: Subscription,
}

/// Whether the brief options list `field` for a widget that is, or isn't, on the pill.
pub fn in_brief(field: &Field, on_pill: bool) -> bool {
    !field.in_panel && !matches!(field.kind, Kind::Secret { .. }) && (!field.pill || on_pill)
}

impl Options {
    pub fn new(meta: &'static Meta, brief: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let rows = meta
            .options
            .iter()
            .filter(|field| if brief { in_brief(field, true) } else { !field.in_panel })
            .map(|field| OptionRow { field, control: Self::control(meta.id, field, window, cx) })
            .collect();
        let settings = cx.observe_global_in::<Ain>(window, |options, window, cx| {
            options.sync(window, cx);
            cx.notify();
        });
        let options = Self { meta, rows, brief, _settings: settings };
        options.ask_secrets(cx);
        options
    }

    fn control(id: &'static str, field: &'static Field, window: &mut Window, cx: &mut Context<Self>) -> Control {
        let key = field.key;
        let value = field.value(cx.global::<Ain>().settings.option(id, key));
        let set = move |cx: &mut App, value: Value| app::save(cx, |settings| settings.set_option(id, key, value));
        match field.kind {
            Kind::Toggle(_) => Control::Toggle,
            Kind::Number { boxed: true, .. } => {
                let shown = shown_number(value.as_f64().unwrap_or_default());
                Control::Boxed(TextBox::line(&shown, "", false, window, cx, move |_, edit, text, _, cx| {
                    // Saved once it fits; until then the row says what is wrong.
                    match (edit, typed_number(field.kind, text)) {
                        (Edit::Done, Ok(number)) => set(cx, number.into()),
                        _ => cx.notify(),
                    }
                }))
            }
            Kind::Number { min, max, step, .. } => {
                let at = value.as_f64().unwrap_or_default() as f32;
                Control::Slider(Number::new(min as f32, max as f32, step as f32, at, cx, move |value, cx| {
                    // The slider counts in f32: back onto the field's own steps.
                    let steps = ((f64::from(value) - min) / step).round();
                    set(cx, (min + steps * step).clamp(min, max).into());
                }))
            }
            Kind::Choice { choices, .. } => {
                let choices = choices.iter().map(|&(value, label)| Choice::new(value, label)).collect();
                Control::Choice(Picker::new(choices, text_of(&value), false, window, cx, move |value, cx| set(cx, value.into())))
            }
            Kind::Text { placeholder, multiline, .. } => {
                let on_edit = move |_: &mut Self, edit, text: &str, _: &mut Window, cx: &mut Context<Self>| {
                    if edit == Edit::Done {
                        set(cx, text.trim().into());
                    }
                };
                Control::Text(if multiline {
                    TextBox::area(text_of(&value), placeholder, window, cx, on_edit)
                } else {
                    TextBox::line(text_of(&value), placeholder, false, window, cx, on_edit)
                })
            }
            Kind::Color(fallback) => Control::Color(
                cx.new(|cx| ColorPicker::new(text_of(&value), fallback, "Default", window, cx, move |color, cx| set(cx, color.into()))),
            ),
            Kind::Folder { placeholder } => {
                Control::Folder(TextBox::line(text_of(&value), placeholder, false, window, cx, move |_, edit, text, _, cx| {
                    if edit == Edit::Done {
                        set(cx, text.trim().into());
                    }
                }))
            }
            Kind::List { placeholder } => {
                let lines = listed(cx.global::<Ain>().settings.option(id, key)).join("\n");
                Control::List(TextBox::area(&lines, placeholder, window, cx, move |_, edit, text, _, cx| {
                    let list = typed_list(text);
                    // Left as it was, nothing is saved: a list an earlier version saved as text stays as it is.
                    if edit == Edit::Done && list != listed(cx.global::<Ain>().settings.option(id, key)) {
                        set(cx, list.into());
                    }
                }))
            }
            Kind::Secret { placeholder } => {
                Control::Secret { typed: TextBox::line("", placeholder, true, window, cx, |_, _, _, _, cx| cx.notify()), saved: None }
            }
        }
    }

    /// Shows the settings as they are now, when they changed somewhere else.
    fn sync(&self, window: &mut Window, cx: &mut App) {
        for OptionRow { field, control } in &self.rows {
            let stored = cx.global::<Ain>().settings.option(self.meta.id, field.key);
            let value = field.value(stored);
            match control {
                Control::Toggle | Control::Secret { .. } => {}
                Control::List(text) => {
                    let lines = listed(stored).join("\n");
                    text.sync(&lines, window, cx);
                }
                Control::Slider(slider) => slider.sync(value.as_f64().unwrap_or_default() as f32, window, cx),
                Control::Boxed(text) => text.sync(&shown_number(value.as_f64().unwrap_or_default()), window, cx),
                Control::Choice(picker) => picker.sync(text_of(&value), window, cx),
                Control::Color(picker) => {
                    let fallback = if let Kind::Color(fallback) = field.kind { fallback } else { "" };
                    picker.update(cx, |picker, cx| picker.sync(text_of(&value), fallback, window, cx));
                }
                Control::Text(text) | Control::Folder(text) => text.sync(text_of(&value), window, cx),
            }
        }
    }

    /// Asks the credential store which secrets are saved. It can wait on the system: off the main thread.
    fn ask_secrets(&self, cx: &mut Context<Self>) {
        let keys: Vec<String> =
            self.rows.iter().filter(|row| matches!(row.control, Control::Secret { .. })).map(|row| row.field.key.to_string()).collect();
        if keys.is_empty() {
            return;
        }
        let id = self.meta.id;
        let asked = cx.background_spawn({
            let keys = keys.clone();
            async move { secrets::saved_keys(id, &keys) }
        });
        cx.spawn(async move |options, cx| {
            // Unreadable, the store can't say a secret is missing: nothing is claimed either way.
            let saved = match asked.await {
                Ok(saved) => saved,
                Err(e) => return cx.update(|cx| super::problem(cx, "Couldn't read the credential store", e, "SECRET_READ")),
            };
            let _ = options.update(cx, |page, cx| {
                for (key, saved) in keys.iter().zip(saved) {
                    page.set_saved(key, saved, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes what the credential store said of a secret; the widget's "Needs setup" marks follow.
    fn set_saved(&mut self, key: &str, is_saved: bool, cx: &mut App) {
        for row in &mut self.rows {
            if let (true, Control::Secret { saved, .. }) = (row.field.key == key, &mut row.control) {
                *saved = Some(is_saved);
                setup::set_saved(cx, self.meta.id, row.field.key, is_saved);
            }
        }
    }

    /// Saves a secret in the credential store (an empty one removes it), never in the settings.
    fn save_secret(&mut self, key: &'static str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let (id, core) = (self.meta.id, cx.global::<Ain>().services.core.clone());
        let is_saved = !value.is_empty();
        let label = self.rows.iter().find(|row| row.field.key == key).map_or(key, |row| row.field.label);
        let written = cx.background_spawn(async move { secrets::set(&core, id, key, &value) });
        for row in &self.rows {
            if let (true, Control::Secret { typed, .. }) = (row.field.key == key, &row.control) {
                typed.set("", window, cx);
            }
        }
        cx.spawn(async move |page, cx| match written.await {
            Ok(()) => {
                let _ = page.update(cx, |page, cx| {
                    page.set_saved(key, is_saved, cx);
                    cx.notify();
                });
            }
            Err(e) => {
                let what = if is_saved { format!("Couldn't save {label}") } else { format!("Couldn't remove {label}") };
                cx.update(|cx| super::problem(cx, what, e, "SECRET_SAVE"));
            }
        })
        .detach();
    }

    /// Opens the system's folder picker, and saves the folder chosen there.
    fn choose_folder(&self, key: &'static str, cx: &mut Context<Self>) {
        let id = self.meta.id;
        let current = cx.global::<Ain>().settings.text(id, key).unwrap_or_default().trim().to_string();
        let picked = cx.background_spawn(async move {
            let dialog = rfd::FileDialog::new();
            if current.is_empty() { dialog } else { dialog.set_directory(current) }.pick_folder()
        });
        cx.spawn(async move |_, cx| {
            if let Some(folder) = picked.await {
                let folder = folder.to_string_lossy().into_owned();
                cx.update(|cx| app::save(cx, |settings| settings.set_option(id, key, folder.into())));
            }
        })
        .detach();
    }

    fn option(&self, row: &OptionRow, cx: &mut Context<Self>) -> AnyElement {
        let (id, field) = (self.meta.id, row.field);
        let key = field.key;
        let value = field.value(cx.global::<Ain>().settings.option(id, key));
        let danger = cx.theme().danger;
        match &row.control {
            Control::Toggle => {
                let switch = Switch::new(key)
                    .checked(value.as_bool().unwrap_or_default())
                    .on_click(move |on: &bool, _, cx| app::save(cx, |settings| settings.set_option(id, key, (*on).into())));
                row_of(field, switch, cx)
            }
            Control::Slider(slider) => {
                let unit = if let Kind::Number { unit, .. } = field.kind { unit } else { "" };
                row_of(field, slider.render(unit, cx), cx)
            }
            Control::Boxed(text) => {
                let unit = if let Kind::Number { unit, .. } = field.kind { unit } else { "" };
                let problem = typed_number(field.kind, &text.text(cx)).err();
                let control = h_flex()
                    .items_center()
                    .gap_2()
                    .child(text.render(110.0))
                    .when(!unit.is_empty(), |control| control.child(note(unit, cx)));
                match problem {
                    Some(problem) => h_flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .px_4()
                        .py_3()
                        .child(caption(field.label, field.hint, cx).child(div().text_xs().text_color(danger).child(problem)))
                        .child(control)
                        .into_any_element(),
                    None => row_of(field, control, cx),
                }
            }
            Control::Choice(picker) => row_of(field, picker.render(200.0), cx),
            Control::Text(text) => {
                // An emptied required field is saved empty, and says so: the widget needs it before it can work.
                let flagged =
                    |control: Div| control.when(field.required && text_of(&value).is_empty(), |control| control.child(required(danger)));
                match field.kind {
                    Kind::Text { multiline: true, .. } => {
                        wide_row(field.label, field.hint, flagged(v_flex().gap_1().child(text.render_wide())), cx)
                    }
                    _ => row_of(field, flagged(v_flex().items_end().gap_1().child(text.render(240.0))), cx),
                }
            }
            Control::Color(picker) => wide_row(field.label, field.hint, picker.clone(), cx),

            Control::List(text) => wide_row(field.label, field.hint, text.render_wide(), cx),
            Control::Folder(text) => {
                let choose = Button::new(SharedString::from(format!("choose-{key}")))
                    .label("Choose…")
                    .small()
                    .on_click(cx.listener(move |page, _, _, cx| page.choose_folder(key, cx)));
                row_of(field, h_flex().items_center().gap_2().child(text.render(220.0)).child(choose), cx)
            }
            Control::Secret { typed, saved } => {
                let typed_now = typed.text(cx).trim().to_string();
                let save = Button::new(SharedString::from(format!("save-{key}")))
                    .label("Save")
                    .small()
                    .primary()
                    .disabled(typed_now.is_empty())
                    .on_click(cx.listener(move |page, _, window, cx| page.save_secret(key, typed_now.clone(), window, cx)));
                let remove = (*saved == Some(true)).then(|| {
                    Button::new(SharedString::from(format!("remove-{key}")))
                        .label("Remove")
                        .small()
                        .danger()
                        .on_click(cx.listener(move |page, _, window, cx| page.save_secret(key, String::new(), window, cx)))
                });
                let state = match saved {
                    Some(true) => "Saved in the system's credential store.",
                    Some(false) => "None saved.",
                    None => "",
                };
                // The hint is long: the box goes under it, on the whole width.
                let control = v_flex()
                    .gap_1()
                    .child(h_flex().items_center().gap_2().child(typed.render_masked().flex_1()).child(save).children(remove))
                    .when(!state.is_empty(), |control| control.child(note(state, cx)))
                    .when(field.required && *saved == Some(false), |control| control.child(required(danger)));
                wide_row(field.label, field.hint, control, cx)
            }
        }
    }
}

/// What a required option says while it is left empty.
fn required(danger: gpui_kit::Hsla) -> Div {
    div().text_xs().text_color(danger).child("Required.")
}

/// An option's row: its label and hint, with its control.
fn row_of(field: &Field, control: impl IntoElement, cx: &App) -> AnyElement {
    row(field.label, field.hint, control, cx)
}

impl Render for Options {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let meta = self.meta;
        let muted = cx.theme().muted_foreground;
        let settings = &cx.global::<Ain>().settings;
        if self.brief {
            let on_pill = side_of(&settings.layout, meta.id).is_some();
            let shown: Vec<&OptionRow> = self.rows.iter().filter(|row| in_brief(row.field, on_pill)).collect();
            let rows: Vec<AnyElement> = shown.into_iter().map(|row| self.option(row, cx)).collect();
            return if rows.is_empty() { div() } else { group(None, rows, cx) };
        }
        let has_stored = settings.options.get(meta.id).is_some_and(|stored| !stored.is_empty());
        let has_secret = self.rows.iter().any(|row| matches!(row.control, Control::Secret { .. }));
        let resettable = self.rows.iter().any(|row| !matches!(row.control, Control::Secret { .. }));

        let mut options: Vec<AnyElement> = self.rows.iter().map(|row| self.option(row, cx)).collect();
        if options.is_empty() {
            options.push(div().px_4().py_3().text_sm().text_color(muted).child("No options.").into_any_element());
        }
        if resettable {
            options.push(
                h_flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_2()
                    .child(note(if has_secret { "Secrets stay saved: remove them above." } else { "" }, cx))
                    .child(Button::new("reset-options").label("Reset to defaults").link().small().disabled(!has_stored).on_click(
                        move |_, _, cx| {
                            app::save(cx, |settings| _ = settings.options.remove(meta.id));
                            super::note(cx, "Back to the defaults");
                        },
                    ))
                    .into_any_element(),
            );
        }
        group(Some("Options"), options, cx)
    }
}

/// Where a widget's page leads back to: the history sits under Notifications in the menu, every
/// other widget in the list of them all.
pub fn parent_of(id: &str) -> Section {
    if id == HISTORY { Section::Notifications } else { Section::Widgets }
}

/// One widget's page: its shortcuts at the top, then its options, then its own panel.
pub struct Page {
    meta: &'static Meta,
    /// Its commands' shortcuts, when it has commands.
    shortcuts: Option<Entity<Shortcuts>>,
    options: Entity<Options>,
    /// What the widget sets up itself (its engine, its models…), built once for the page.
    panel: Option<AnyView>,
    _setup: [Subscription; 2],
}

impl Page {
    pub fn new(meta: &'static Meta, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            // Its "Needs setup" mark follows its options and its secrets.
            _setup: [cx.observe_global::<Ain>(|_, cx| cx.notify()), cx.observe_global::<setup::Secrets>(|_, cx| cx.notify())],
            meta,
            shortcuts: (!commands_of(Some(meta.id)).is_empty()).then(|| cx.new(|cx| Shortcuts::of(meta.id, cx))),
            options: cx.new(|cx| Options::new(meta, false, window, cx)),
            panel: meta.settings_panel.map(|build| build(window, cx)),
        }
    }
}

impl Page {
    /// Where the widget shows: its places on the pill, and a switch for its panel in the overview.
    /// Nothing for a widget that has neither (a tool that only has a shortcut).
    fn surfaces(&self, cx: &mut Context<Self>) -> Option<Div> {
        let meta = self.meta;
        let mut rows: Vec<AnyElement> = Vec::new();
        if meta.glance || meta.tab {
            let places = places_of(&cx.global::<Ain>().settings.layout, meta.id);
            let places = if places.is_empty() { "Not placed".to_string() } else { places.join(" · ") };
            let edit = Button::new("edit-pill").label("Edit in Pill").small().on_click(|_, _, cx| super::go(cx, "layout"));
            rows.push(row(
                "Pill",
                "Its glance beside the island, and its tab when the island is open.",
                h_flex().items_center().gap_2().child(badge(places, cx)).child(edit),
                cx,
            ));
        }
        if let Some(panel) = meta.overview {
            let shown = overview::panel_shown(cx, panel);
            let switch =
                Switch::new("show-in-overview").checked(shown).on_click(move |on: &bool, _, cx| overview::set_panel_shown(cx, panel, *on));
            rows.push(row("In the overview", "A panel in the overview's columns. Hide it here or from the overview's bar.", switch, cx));
        }
        (!rows.is_empty()).then(|| group(Some("Where it shows"), rows, cx))
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let meta = self.meta;
        let muted = cx.theme().muted_foreground;
        let parent = parent_of(meta.id);
        let crumbs = h_flex()
            .items_center()
            .gap_1p5()
            .text_xs()
            .text_color(muted)
            .child(
                div()
                    .id("crumb")
                    .cursor_pointer()
                    .hover(|crumb| crumb.underline())
                    .on_click(move |_, _, cx| super::go(cx, parent.id()))
                    .child(parent.label()),
            )
            .child("›");
        let head = h_flex().items_center().gap_3().child(tile(meta.icon, cx)).child(
            v_flex()
                .gap_0p5()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2p5()
                        .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child(meta.label))
                        .children(setup::badge(meta, cx)),
                )
                .child(div().text_sm().text_color(muted).child(meta.description)),
        );
        v_flex()
            .gap_5()
            .child(v_flex().gap_2().child(crumbs).child(head))
            .children(self.shortcuts.clone().map(|shortcuts| card(cx).px_4().py_3().child(shortcuts)))
            .children(self.surfaces(cx))
            .child(self.options.clone())
            .children(self.panel.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_layout;

    #[test]
    fn says_where_the_layout_shows_a_widget() {
        let layout = default_layout();
        assert_eq!(places_of(&layout, "clock"), ["Left", "Tabs"]);
        assert_eq!(places_of(&layout, "clipboard"), ["Tabs"]);
        assert_eq!(places_of(&layout, "media"), ["Right", "Tabs"]);
        assert!(places_of(&config::Layout::default(), "clock").is_empty());
    }

    #[test]
    fn says_the_overview_among_the_places_a_widget_shows() {
        let layout = default_layout();
        let clock = crate::widget::by_id("clock").unwrap();
        assert_eq!(shows_of(&layout, clock, true), ["Left", "Tabs", "Overview"]);
        assert_eq!(shows_of(&layout, clock, false), ["Left", "Tabs"], "its panel hidden: not there");
        let zones = crate::widget::by_id("zones").unwrap();
        assert!(shows_of(&layout, zones, true).is_empty(), "a widget with no panel never says Overview");
    }

    #[test]
    fn a_widgets_page_leads_back_to_the_list_and_the_historys_to_notifications() {
        assert_eq!(parent_of("clock"), Section::Widgets);
        assert_eq!(parent_of(HISTORY), Section::Notifications);
    }

    #[test]
    fn the_brief_options_leave_out_secrets_panel_fields_and_what_only_matters_on_the_pill() {
        let plain = Field::new("format", "Time format", Kind::Toggle(true));
        let pill = Field::new("show", "On the pill", Kind::Toggle(true)).pill();
        let secret = Field::new("token", "Token", Kind::Secret { placeholder: "" });
        let own = Field::new("model", "Model", Kind::Toggle(true)).in_panel();
        assert_eq!([&plain, &pill, &secret, &own].map(|field| in_brief(field, true)), [true, true, false, false]);
        assert_eq!([&plain, &pill, &secret, &own].map(|field| in_brief(field, false)), [true, false, false, false]);
    }

    #[test]
    fn reads_a_typed_number_or_says_what_is_wrong() {
        let port = Kind::Number { default: 8000.0, min: 1.0, max: 65535.0, step: 1.0, unit: "", boxed: true };
        assert_eq!(typed_number(port, " 8080 "), Ok(8080.0));
        assert_eq!(typed_number(port, "0"), Err("Between 1 and 65535.".into()));
        assert_eq!(typed_number(port, "80.5"), Err("In steps of 1.".into()));
        assert_eq!(typed_number(port, "eighty"), Err("Type a number.".into()));
        assert_eq!(typed_number(port, ""), Err("Type a number.".into()));
        let speed = Kind::Number { default: 1.0, min: 0.5, max: 2.0, step: 0.25, unit: "×", boxed: true };
        assert_eq!(typed_number(speed, "1,25"), Ok(1.25), "a decimal comma reads too");
    }

    #[test]
    fn shows_whole_numbers_without_a_fraction() {
        assert_eq!(shown_number(8080.0), "8080");
        assert_eq!(shown_number(1.25), "1.25");
    }

    #[test]
    fn every_widgets_options_have_distinct_keys() {
        for meta in CATALOGUE {
            for (at, field) in meta.options.iter().enumerate() {
                assert!(meta.options[..at].iter().all(|other| other.key != field.key), "{}.{} twice", meta.id, field.key);
            }
        }
    }
}
