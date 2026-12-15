//! Settings → About: which AiN this is, where it comes from, and where its new versions are.

use gpui_kit::{
    AppContext, Context, FontWeight, IntoElement, ParentElement, Render, Styled, Window,
    component::{
        ActiveTheme, Disableable, Sizable,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div, px,
};

use ain_core::updater::{Report, State, UpdateChanged};

use super::controls::{badge, card, group, page, row};
use crate::{
    app::{self, Ain},
    config::Settings,
    ui, widget,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = "https://github.com/Satcomx00-x00/AiN";
const ISSUES: &str = "https://github.com/Satcomx00-x00/AiN/issues";

pub struct About {
    /// Set by a first click on Reset: the second one resets.
    armed: bool,
    /// Where the updater stands, followed live.
    updates: Report,
}

impl About {
    pub fn new(cx: &mut Context<Self>) -> Self {
        widget::follow::<UpdateChanged, _>(cx, |about, UpdateChanged(report), cx| {
            about.updates = report;
            cx.notify();
        });
        Self { armed: false, updates: cx.global::<Ain>().services.updates.report() }
    }

    /// Checks for a newer version now, off the main thread: it asks the release host.
    pub fn check(cx: &mut gpui_kit::App) {
        let updates = cx.global::<Ain>().services.updates.clone();
        cx.background_spawn(async move { _ = updates.check_now() }).detach();
    }

    /// Downloads and installs the update found, then restarts into it.
    pub(crate) fn install(cx: &mut gpui_kit::App) {
        let updates = cx.global::<Ain>().services.updates.clone();
        let installed = cx.background_spawn(async move { updates.install() });
        cx.spawn(async move |cx| match installed.await {
            Ok(()) => cx.update(app::restart),
            // The updater's state already says why, for the card to show.
            Err(e) => eprintln!("ain: update: {e}"),
        })
        .detach();
    }
}

/// What the Updates card offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Check,
    Install,
}

/// What the Updates card shows for a state.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    /// One sentence under the version.
    pub text: String,
    /// Short label for the badge.
    pub badge: Option<&'static str>,
    /// The one action offered.
    pub action: Option<Action>,
    /// Download progress, 0–1, when there is a bar to show.
    pub progress: Option<f32>,
    /// Something went wrong: the text shows in the error color.
    pub failed: bool,
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1024.0 * 1024.0))
}

pub fn describe(state: &State) -> View {
    let view =
        |text: String, badge: Option<&'static str>, action: Option<Action>| View { text, badge, action, progress: None, failed: false };
    match state {
        State::Disabled { reason } => view(reason.clone(), Some("Off"), None),
        State::Idle => view("Not checked yet.".into(), None, Some(Action::Check)),
        State::Checking => view("Checking for updates…".into(), Some("Checking"), None),
        State::UpToDate => view("You're on the latest version.".into(), Some("Up to date"), Some(Action::Check)),
        State::Available { version, .. } => {
            view(format!("Version {version} is ready to install."), Some("Update available"), Some(Action::Install))
        }
        State::Downloading { version, received, total } => {
            let ratio = total.filter(|total| *total > 0).map(|total| (*received as f32 / total as f32).min(1.0));
            let of = total.map_or(" MB".to_string(), |total| format!(" of {} MB", megabytes(total)));
            let percent = ratio.map_or(String::new(), |ratio| format!(" · {}%", (ratio * 100.0).floor()));
            View {
                progress: Some(ratio.unwrap_or(0.0)),
                ..view(format!("Downloading {version} — {}{of}{percent}", megabytes(*received)), Some("Downloading"), None)
            }
        }
        State::Installing { version } => {
            View { progress: Some(1.0), ..view(format!("Installing {version}. AiN will restart by itself."), Some("Installing"), None) }
        }
        State::Failed { message } => View { failed: true, ..view(message.clone(), Some("Failed"), Some(Action::Check)) },
    }
}

/// What the card's button reads while the updater is busy and offers nothing.
pub fn busy_label(state: &State) -> &'static str {
    match state {
        State::Checking => "Checking…",
        State::Downloading { .. } | State::Installing { .. } => "Installing…",
        _ => "Check now",
    }
}

/// Release notes as plain lines: Markdown headings and bullets without their markers, blank runs
/// collapsed. Each line says whether it was a heading.
pub fn note_lines(notes: &str) -> Vec<(String, bool)> {
    let mut lines: Vec<(String, bool)> = Vec::new();
    for line in notes.lines().map(str::trim) {
        if line.is_empty() {
            if lines.last().is_some_and(|(last, _)| !last.is_empty()) {
                lines.push((String::new(), false));
            }
            continue;
        }
        let heading = line.starts_with('#') && line.trim_start_matches('#').starts_with(' ');
        let text = if heading {
            line.trim_start_matches('#').trim_start().to_string()
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            format!("• {}", item.trim_start())
        } else {
            line.to_string()
        };
        lines.push((text, heading));
    }
    while lines.last().is_some_and(|(last, _)| last.is_empty()) {
        lines.pop();
    }
    lines
}

impl Render for About {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let pill = ui::color(cx.global::<Ain>().palette.bg);
        let link = |id: &'static str, label: &'static str, url: &'static str| {
            Button::new(id).label(label).small().on_click(move |_, _, cx| cx.open_url(url))
        };
        let app = h_flex()
            .items_start()
            .gap_4()
            .px_4()
            .py_4()
            .child(div().w(px(54.0)).h(px(18.0)).flex_none().rounded_b(px(9.0)).bg(pill).border_1().border_color(border))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(format!("AiN {VERSION}")))
                    .child(div().text_sm().text_color(muted).child("All I Needed: a dynamic-island style widget bar for the desktop."))
                    .child(h_flex().gap_2().pt_2().child(link("repository", "Repository ↗", REPOSITORY)).child(link(
                        "issues",
                        "Report a problem ↗",
                        ISSUES,
                    ))),
            );
        let reset = Button::new("reset-all").label(if self.armed { "Click again to confirm" } else { "Reset" }).small();
        let reset = if self.armed { reset.danger() } else { reset };
        let reset = reset.on_click(cx.listener(|about, _, _, cx| {
            if about.armed {
                app::save(cx, |settings| *settings = Settings::default());
                super::note(cx, "Every setting is back to its default");
            }
            about.armed = !about.armed;
            cx.notify();
        }));
        let view = describe(&self.updates.state);
        let accent = ui::color(cx.global::<Ain>().palette.accent);
        // While the updater is busy the button stays, saying what it is at, so the row keeps its shape.
        let action = match view.action {
            Some(Action::Install) => {
                Button::new("install").label("Install and restart").small().primary().on_click(|_, _, cx| Self::install(cx))
            }
            Some(Action::Check) => Button::new("check").label("Check now").small().on_click(|_, _, cx| Self::check(cx)),
            None => Button::new("check").label(busy_label(&self.updates.state)).small().disabled(true),
        };
        let releases = self.updates.releases.clone();
        let foot = if matches!(self.updates.state, State::Disabled { .. }) {
            "Download new versions by hand from the releases page."
        } else {
            "Checked at launch, then every 6 hours. Nothing installs without you."
        };
        let status = v_flex()
            .gap_2()
            .px_4()
            .py_3()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(div().font_weight(FontWeight::MEDIUM).child(format!("AiN {}", self.updates.current)))
                    .children(view.badge.map(|label| badge(label, cx)))
                    .child(div().flex_1())
                    .child(action),
            )
            .child(div().text_sm().text_color(if view.failed { theme.danger } else { muted }).child(view.text.clone()))
            .children(view.progress.map(|progress| {
                div()
                    .h(px(4.0))
                    .rounded(px(2.0))
                    .bg(border)
                    .overflow_hidden()
                    .child(div().h_full().w(gpui_kit::relative(progress)).bg(accent))
            }))
            .children(match &self.updates.state {
                State::Available { version, notes: Some(notes) } => Some(
                    v_flex()
                        .gap_0p5()
                        .pt_1()
                        .child(
                            div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(muted).child(format!("What's new in {version}")),
                        )
                        .children(note_lines(notes).into_iter().map(|(text, heading)| {
                            let line = div().text_sm().child(if text.is_empty() { " ".to_string() } else { text });
                            if heading { line.font_weight(FontWeight::SEMIBOLD) } else { line.text_color(muted) }
                        })),
                ),
                _ => None,
            })
            .child(h_flex().items_center().justify_between().gap_3().child(div().text_xs().text_color(muted).child(foot)).children(
                (!releases.is_empty()).then(|| {
                    Button::new("releases").label("All releases ↗").link().small().on_click(move |_, _, cx| cx.open_url(&releases))
                }),
            ));
        page("About", "AiN, All I Needed — a Dynamic Island for your desktop.", cx)
            .child(card(cx).child(app))
            .child(v_flex().gap_2().child(super::controls::subhead("Updates", cx)).child(card(cx).child(status)))
            .child(group(
                Some("Reset"),
                vec![row("Reset all settings", "Puts every setting back to its default. Saved secrets stay.", reset, cx)],
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_offers_one_thing() {
        assert_eq!(describe(&State::Idle).action, Some(Action::Check));
        assert_eq!(describe(&State::Checking).action, None);
        let available = describe(&State::Available { version: "0.12.0".into(), notes: None });
        assert_eq!((available.action, available.text.as_str()), (Some(Action::Install), "Version 0.12.0 is ready to install."));
        let failed = describe(&State::Failed { message: "offline".into() });
        assert!(failed.failed && failed.action == Some(Action::Check));
        assert_eq!(describe(&State::Disabled { reason: "Development build: updates are off.".into() }).badge, Some("Off"));
    }

    #[test]
    fn a_busy_updater_says_what_it_is_at_on_its_button() {
        assert_eq!(busy_label(&State::Checking), "Checking…");
        assert_eq!(busy_label(&State::Downloading { version: "0.12.0".into(), received: 0, total: None }), "Installing…");
        assert_eq!(busy_label(&State::Installing { version: "0.12.0".into() }), "Installing…");
        assert_eq!(busy_label(&State::Disabled { reason: "off".into() }), "Check now");
    }

    #[test]
    fn a_download_shows_how_far_it_is() {
        let half = describe(&State::Downloading { version: "0.12.0".into(), received: 4 * 1024 * 1024, total: Some(8 * 1024 * 1024) });
        assert_eq!(half.text, "Downloading 0.12.0 — 4.0 of 8.0 MB · 50%");
        assert_eq!(half.progress, Some(0.5));
        let unknown = describe(&State::Downloading { version: "0.12.0".into(), received: 1024 * 1024, total: None });
        assert_eq!((unknown.text.as_str(), unknown.progress), ("Downloading 0.12.0 — 1.0 MB", Some(0.0)));
    }

    #[test]
    fn release_notes_lose_their_markdown() {
        let notes = "### Features\n- A new widget\n* Faster startup\n\n\n### Bug fixes\n- The pill no longer flickers\n\n";
        let lines = note_lines(notes);
        let texts: Vec<&str> = lines.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(texts, ["Features", "• A new widget", "• Faster startup", "", "Bug fixes", "• The pill no longer flickers"]);
        assert!(lines[0].1 && !lines[1].1 && lines[4].1);
    }
}
