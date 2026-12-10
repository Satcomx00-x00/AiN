//! The collapsed pill: which widgets speak at each end, dressed as Settings → Pill has them, and
//! how each pill style draws what they say. Settings draws the same pill as a preview.

use std::sync::Arc;

use gpui_kit::{AnyElement, Div, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, img, prelude::FluentBuilder, px};

use crate::{
    config::{PillLook, Settings},
    draw,
    geometry::{DEFAULT_HARDWARE, Hardware, Size, pill_of},
    theme::Palette,
    ui::{self, color, faded, mix},
    widget::{self, Glance, Mark, Meta, Tone},
    widgets,
};

/// A glance and the widget saying it.
pub type Spoken = (&'static str, Glance);

/// What a widget says on the pill as dressed: its icon first, or its icon alone, dimmed, while it
/// has nothing to say.
pub fn dressed(meta: &Meta, said: Option<Glance>, look: &PillLook) -> Option<Glance> {
    let listed = |ids: &[String]| ids.iter().any(|id| id == meta.id);
    match said {
        None => listed(&look.idle).then(|| Glance { icon: Some(meta.icon), tone: Some(Tone::Muted), ..Glance::default() }),
        Some(said) if listed(&look.icons) => Some(Glance { icon: Some(meta.icon), ..said }),
        said => said,
    }
}

/// Up to `look.per_side` widgets of a priority list that have something to show, side by side.
pub fn pick_all(spot: impl IntoIterator<Item = (&'static Meta, Option<Glance>)>, look: &PillLook) -> Vec<Spoken> {
    spot.into_iter()
        .filter_map(|(meta, said)| Some((meta.id, dressed(meta, said, look)?)))
        .take(usize::try_from(look.per_side).unwrap_or(1).max(1))
        .collect()
}

/// How the pill is drawn right now.
pub struct Look {
    pub fg: Hsla,
    pub muted: Hsla,
    pub accent: Hsla,
    pub done: Hsla,
    pub hot: Hsla,
    pub track: Hsla,
    /// The pill size's content scale, and the text scale that follows it less steeply.
    pub scale: f32,
    pub text: f32,
}

impl Look {
    /// The palette's colors at the pill's `scale`, tinted by what is in focus (`ambient`).
    pub fn new(palette: Palette, ambient: Option<u32>, scale: f32) -> Self {
        Self {
            fg: color(palette.fg),
            muted: mix(palette.fg, palette.bg, 0.55),
            accent: color(ambient.unwrap_or(palette.accent)),
            done: color(palette.done),
            hot: color(palette.hot),
            track: faded(palette.fg, 0.10),
            scale,
            text: 0.4 + 0.6 * scale,
        }
    }
}

fn mark(kind: Mark, look: &Look) -> AnyElement {
    let dot = |fill: Hsla| div().size(px(7.0 * look.text)).rounded_full().flex_none().bg(fill).into_any_element();
    match kind {
        Mark::Mic => dot(look.done),
        Mark::Camera => dot(color(0x30d158)),
        Mark::Rec => dot(look.hot),
        Mark::Eq => div()
            .flex()
            .flex_none()
            .items_end()
            .gap(px(1.5 * look.text))
            .h(px(11.0 * look.text))
            .children(
                [0.55, 1.0, 0.7]
                    .map(|height| div().w(px(2.5 * look.text)).h(px(11.0 * look.text * height)).rounded(px(1.0)).bg(look.accent)),
            )
            .into_any_element(),
    }
}

/// One glance on the collapsed pill: optional art, icon, mark, ring, sparkline or level bar, then text.
pub fn glance(shown: Option<&Glance>, look: &Look) -> Div {
    let mini = 16.0 * look.text;
    let tone = shown.and_then(|glance| glance.tone);
    let (text, fill) = match tone {
        Some(Tone::Alert) => (look.done, look.done),
        Some(Tone::Muted) => (look.muted, look.muted),
        None => (look.fg, look.accent),
    };
    div().flex().flex_none().items_center().gap(px(6.0 * look.scale)).text_color(text).whitespace_nowrap().when_some(
        shown,
        |row, glance| {
            row.children(glance.art.as_ref().map(|art| img(Arc::clone(&art.0)).size(px(mini)).rounded(px(4.0 * look.scale)).flex_none()))
                .children(glance.icon.map(|markup| ui::icon(markup).size(px(mini)).text_color(text)))
                .children(glance.mark.map(|kind| mark(kind, look)))
                .children(glance.progress.map(|progress| draw::ring(progress, mini - 2.0, 2.5 * look.text, look.track, fill)))
                .children(glance.spark.clone().map(|values| draw::sparkline(values, mini * 1.5, mini * 0.75, 12, look.accent)))
                .children(glance.level.map(|level| {
                    let bar = if tone == Some(Tone::Muted) { look.muted } else { look.fg };
                    div()
                        .w(px(64.0 * look.scale))
                        .h(px(4.0 * look.scale))
                        .rounded(px(2.0 * look.scale))
                        .flex_none()
                        .bg(look.track)
                        .overflow_hidden()
                        .child(div().h_full().w(gpui_kit::relative(level.clamp(0.0, 1.0))).bg(bar))
                }))
                .when(!glance.text.is_empty(), |row| row.child(glance.text.clone()))
        },
    )
}

/// One end of the pill: its glances side by side, clipped when the pill is too narrow for them all.
fn end(all: &[Spoken], look: &Look) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0 * look.scale))
        .min_w_0()
        .overflow_hidden()
        .children(all.iter().map(|(_, said)| glance(Some(said), look)))
}

/// Every glance shown, the right end first: by default it holds what changes (music, the timer…).
fn spots<'a>(left: &'a [Spoken], right: &'a [Spoken]) -> Vec<&'a Glance> {
    right.iter().chain(left).map(|(_, glance)| glance).collect()
}

/// A glance for styles with room for one: an alert, then a live activity, then the right end's first, then the left's.
pub fn lead<'a>(left: &'a [Spoken], right: &'a [Spoken]) -> Option<&'a Glance> {
    let all = spots(left, right);
    all.iter().find(|glance| glance.tone == Some(Tone::Alert)).or_else(|| all.iter().find(|glance| glance.wide)).or(all.first()).copied()
}

/// A glance using the mic or camera: shown over anything else, as phones do.
pub fn privacy<'a>(left: &'a [Spoken], right: &'a [Spoken]) -> Option<&'a Glance> {
    spots(left, right).into_iter().find(|glance| matches!(glance.mark, Some(Mark::Mic | Mark::Camera)))
}

/// Progress (0–1) from the most important glance that has some: a ring, else a level bar.
pub fn progress_of(left: &[Spoken], right: &[Spoken]) -> Option<f32> {
    let first = lead(left, right);
    first.into_iter().chain(spots(left, right)).find_map(|glance| glance.progress.or(glance.level)).map(|progress| progress.clamp(0.0, 1.0))
}

/// The one mark a glance comes down to on the Stub, or `None` when it has none (plain text, like
/// the clock): the mic or camera dot, the recording dot, a ring for progress or a level, the music
/// bars. Something asking for attention without a mark shows as a dot.
pub fn mark_of(glance: &Glance) -> Option<Glance> {
    let bare = Glance { tone: glance.tone, ..Glance::default() };
    if let Some(mark) = glance.mark.filter(|mark| *mark != Mark::Eq) {
        return Some(Glance { mark: Some(mark), ..bare });
    }
    if let Some(progress) = glance.progress.or(glance.level) {
        return Some(Glance { progress: Some(progress), ..bare });
    }
    if glance.mark == Some(Mark::Eq) {
        return Some(Glance { mark: Some(Mark::Eq), ..bare });
    }
    (glance.tone == Some(Tone::Alert)).then_some(Glance { mark: Some(Mark::Rec), ..bare })
}

/// The Sliver: a thin strip without text. A line shows progress in the tint of what is in focus,
/// or stays full while music plays; the strip turns orange when something asks for attention, and
/// dots at its end show the mic or camera in use.
fn sliver(left: &[Spoken], right: &[Spoken], alert: bool, height: f32, look: &Look, bg: Hsla) -> impl IntoElement {
    let marks: Vec<Mark> = spots(left, right).into_iter().filter_map(|glance| glance.mark).collect();
    let progress = progress_of(left, right);
    let playing = progress.is_none() && marks.contains(&Mark::Eq);
    let dot = (height * 0.5).max(3.0);
    let (track, fill) = if alert { (bg.opacity(0.25), bg) } else { (look.track, look.accent) };
    div()
        .size_full()
        .flex()
        .items_center()
        .gap(px(4.0 * look.scale))
        .px(px(height * 1.2))
        .when(alert, |strip| strip.bg(look.done))
        .when(progress.is_some() || playing, |strip| {
            strip.child(
                div().flex_1().h(px((height * 0.4).max(2.0))).rounded_full().bg(track).overflow_hidden().child(
                    div().h_full().w(gpui_kit::relative(if playing { 1.0 } else { progress.unwrap_or(0.0) })).rounded_full().bg(fill),
                ),
            )
        })
        .child(
            div()
                .ml_auto()
                .flex()
                .gap(px(3.0 * look.scale))
                .children(marks.contains(&Mark::Camera).then(|| div().size(px(dot)).rounded_full().bg(color(0x30d158))))
                .children(marks.contains(&Mark::Mic).then(|| div().size(px(dot)).rounded_full().bg(look.done))),
        )
}

/// What the folded row shows, for `row` to draw in the chosen style.
pub struct Folded<'a> {
    pub left: &'a [Spoken],
    pub right: &'a [Spoken],
    /// A glance asks for attention.
    pub alert: bool,
    /// The island is open: styles without text make way for the tabs.
    pub open: bool,
    /// The row's height, and the style's own folded height.
    pub height: f32,
    pub folded: f32,
    /// Room kept at the left end for the unseen-notifications dot.
    pub dot_room: Option<f32>,
    /// The pill's background.
    pub bg: Hsla,
}

/// The island's folded row, as the pill style `style` draws it.
pub fn row(style: &str, shown: &Folded<'_>, look: &Look) -> Div {
    let (left, right) = (shown.left, shown.right);
    let row = div()
        .flex_none()
        .h(px(shown.height))
        .flex()
        .items_center()
        .px(px(shown.height / 2.0))
        .gap(px(8.0 * look.scale))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(13.0 * look.text));
    match style {
        "solo" => row.justify_center().child(glance(lead(left, right), look)),
        // Open, the tabs say it all: the mark and the strip make way.
        "stub" | "sliver" if shown.open => row,
        "stub" => {
            let marked = privacy(left, right).or_else(|| lead(left, right)).and_then(mark_of);
            row.justify_center().px(px(0.0)).child(glance(marked.as_ref(), look))
        }
        "sliver" => row.px(px(0.0)).child(sliver(left, right, shown.alert, shown.folded, look, shown.bg)),
        _ => row.justify_between().when_some(shown.dot_room, |row, room| row.pl(px(room))).child(end(left, look)).child(end(right, look)),
    }
}

/// What a widget shows on the preview pill: something it could well say.
pub fn sample(meta: &Meta, settings: &Settings) -> Glance {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64);
    let said = |text: &'static str, mark: Mark| Glance { mark: Some(mark), ..Glance::text(text) };
    match meta.id {
        "clock" => widgets::clock::glance_at(now, settings),
        "cockpit" => said("Working…", Mark::Eq),
        "dictation" => Glance { level: Some(0.6), ..said("0:04", Mark::Rec) },
        "media" => said("Midnight City", Mark::Eq),
        "persona" => Glance { level: Some(0.5), ..said("Listening", Mark::Mic) },
        "privacy" => said("Teams", Mark::Mic),
        "spelling" => said("Correcting…", Mark::Eq),
        "stats" if settings.text("stats", "show") == Some("memory") => Glance { progress: Some(0.51), ..Glance::text("51%") },
        "stats" => {
            Glance { spark: Some(vec![12.0, 30.0, 18.0, 40.0, 24.0, 35.0, 20.0, 28.0, 22.0, 30.0, 26.0, 24.0]), ..Glance::text("24%") }
        }
        "timer" => {
            let minutes = settings.number("timer", "minutes", 5.0).clamp(1.0, 180.0);
            Glance { progress: Some(0.25), ..Glance::text(widgets::timer::fmt((minutes * 45_000.0) as u64)) }
        }
        "transcript" => Glance { level: Some(0.4), ..said("1:20", Mark::Rec) },
        "tts" => said("Reading aloud", Mark::Eq),
        "volume" => Glance { level: Some(0.4), ..Glance::text(widgets::volume::percent(0.4)) },
        _ => Glance::text(meta.label),
    }
}

/// What an end of the preview pill shows: the first widgets of its list, each saying its sample.
pub fn samples(spot: &[String], settings: &Settings) -> Vec<Spoken> {
    let speaking = spot.iter().filter_map(|id| widget::by_id(id)).filter(|meta| meta.glance);
    pick_all(speaking.map(|meta| (meta, Some(sample(meta, settings)))), &settings.pill)
}

/// The folded pill as `settings` have it (size, style, curve, colors, widgets per side, icons),
/// with each placed widget saying its sample: Settings → Pill's live preview. It is as wide and
/// tall as the real pill.
pub fn preview(settings: &Settings, palette: Palette) -> impl IntoElement {
    let general = &settings.general;
    let pill = pill_of(Hardware { width: general.pill_width as f32, ..DEFAULT_HARDWARE }, general.pill_size);
    let folded: Size = super::folded(&general.style, pill);
    let look = Look::new(palette, None, pill.scale);
    let (left, right) = (samples(&settings.layout.glance.left, settings), samples(&settings.layout.glance.right, settings));
    let shown = Folded {
        left: &left,
        right: &right,
        alert: false,
        open: false,
        height: folded.height,
        folded: folded.height,
        dot_room: None,
        bg: color(palette.bg),
    };
    div()
        .flex_none()
        .w(px(folded.width))
        .h(px(folded.height))
        .overflow_hidden()
        .bg(color(palette.bg))
        .text_color(look.fg)
        .rounded_b(px(folded.height / 2.0 * general.pill_curve as f32 / 100.0))
        .font_family(".SystemUIFont")
        .child(row(&general.style, &shown, &look).w_full())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOCK: &Meta = &widgets::clock::META;
    const TIMER: &Meta = &widgets::timer::META;
    const STATS: &Meta = &widgets::stats::META;

    fn look(per_side: u32, icons: &[&str], idle: &[&str]) -> PillLook {
        let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect();
        PillLook { per_side, icons: ids(icons), idle: ids(idle) }
    }

    fn said(text: &'static str) -> Spoken {
        ("demo", Glance::text(text))
    }

    #[test]
    fn a_widget_says_what_it_has_to_and_nothing_otherwise() {
        let plain = look(1, &[], &[]);
        assert_eq!(dressed(CLOCK, Some(Glance::text("9:41")), &plain), Some(Glance::text("9:41")));
        assert_eq!(dressed(CLOCK, None, &plain), None);
    }

    #[test]
    fn its_icon_comes_first_when_asked_and_alone_dimmed_while_idle() {
        let dress = look(1, &["clock"], &["timer"]);
        assert_eq!(dressed(CLOCK, Some(Glance::text("9:41")), &dress), Some(Glance { icon: Some(CLOCK.icon), ..Glance::text("9:41") }));
        assert_eq!(dressed(TIMER, None, &dress), Some(Glance { icon: Some(TIMER.icon), tone: Some(Tone::Muted), ..Glance::default() }));
        // Idle only dresses silence: with something to say, the timer says it as it is.
        assert_eq!(dressed(TIMER, Some(Glance::text("3:00")), &dress), Some(Glance::text("3:00")));
    }

    #[test]
    fn each_end_shows_as_many_as_asked_in_priority_order() {
        let spot = || [(TIMER, None), (CLOCK, Some(Glance::text("9:41"))), (STATS, Some(Glance::text("24%")))];
        let ids = |all: Vec<Spoken>| all.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(ids(pick_all(spot(), &look(1, &[], &[]))), ["clock"]);
        assert_eq!(ids(pick_all(spot(), &look(2, &[], &[]))), ["clock", "stats"]);
        assert_eq!(ids(pick_all(spot(), &look(4, &[], &[]))), ["clock", "stats"]);
        // An idle widget keeps its place in the order.
        assert_eq!(ids(pick_all(spot(), &look(2, &[], &["timer"]))), ["timer", "clock"]);
        assert_eq!(ids(pick_all(spot(), &look(0, &[], &[]))), ["clock"], "never fewer than one");
    }

    #[test]
    fn the_stub_shows_one_mark_per_glance() {
        let text = Glance::text("12:00");
        assert_eq!(mark_of(&text), None, "plain text has no mark");
        let timer = Glance { progress: Some(0.4), tone: Some(Tone::Muted), ..Glance::text("3:00") };
        assert_eq!(mark_of(&timer), Some(Glance { progress: Some(0.4), tone: Some(Tone::Muted), ..Glance::default() }));
        let music = Glance { mark: Some(Mark::Eq), level: Some(0.5), ..Glance::text("Song") };
        assert_eq!(mark_of(&music).and_then(|mark| mark.progress), Some(0.5), "a level beats the music bars");
        let mic = Glance { mark: Some(Mark::Mic), progress: Some(0.9), ..Glance::text("Zoom") };
        assert_eq!(mark_of(&mic).and_then(|mark| mark.mark), Some(Mark::Mic));
        let alarm = Glance { tone: Some(Tone::Alert), ..Glance::text("Done") };
        assert_eq!(mark_of(&alarm).and_then(|mark| mark.mark), Some(Mark::Rec));
    }

    #[test]
    fn the_mic_and_camera_come_first_and_progress_comes_from_what_leads() {
        let clock = [said("12:00")];
        let mic = [("privacy", Glance { mark: Some(Mark::Mic), ..Glance::text("Zoom") })];
        let timer = [("timer", Glance { progress: Some(0.25), ..Glance::text("3:00") })];
        let volume = [("volume", Glance { level: Some(1.4), ..Glance::default() })];
        assert_eq!(privacy(&mic, &timer).and_then(|glance| glance.mark), Some(Mark::Mic));
        assert_eq!(privacy(&clock, &timer), None);
        assert_eq!(progress_of(&clock, &timer), Some(0.25));
        assert_eq!(progress_of(&timer, &volume), Some(1.0), "the right end leads, clamped");
        assert_eq!(progress_of(&clock, &[]), None);
        // The second glance of an end counts too.
        let both = [said("12:00"), timer[0].clone()];
        assert_eq!(progress_of(&[], &both), Some(0.25));
    }

    #[test]
    fn the_most_pressing_glance_leads() {
        let quiet = [said("12:00")];
        let music = [("media", Glance { wide: true, ..Glance::text("Song") })];
        let alarm = [("timer", Glance { tone: Some(Tone::Alert), ..Glance::text("Done") })];
        assert_eq!(lead(&quiet, &music).map(|g| g.text.as_ref()), Some("Song"));
        assert_eq!(lead(&alarm, &music).map(|g| g.text.as_ref()), Some("Done"));
        assert_eq!(lead(&quiet, &[]).map(|g| g.text.as_ref()), Some("12:00"));
        assert_eq!(lead(&[], &[]), None);
    }

    #[test]
    fn the_preview_shows_the_first_widgets_of_each_end_with_their_samples() {
        let mut settings = Settings { pill: look(2, &["dictation"], &[]), ..Settings::default() };
        let right = samples(&settings.layout.glance.right, &settings);
        assert_eq!(right.iter().map(|(id, _)| *id).collect::<Vec<_>>(), ["dictation", "transcript"]);
        assert_eq!(right[0].1.icon, Some(widgets::dictation::META.icon));
        assert_eq!((right[1].1.text.as_ref(), right[1].1.icon), ("1:20", None));
        // A widget without a glance has no place on the pill; an unknown one says nothing.
        assert!(samples(&["clipboard".into(), "nope".into()], &settings).is_empty());
        settings.set_option("stats", "show", serde_json::json!("memory"));
        assert_eq!(sample(STATS, &settings).progress, Some(0.51));
        assert_eq!(sample(TIMER, &settings).text.as_ref(), "3:45");
    }
}
