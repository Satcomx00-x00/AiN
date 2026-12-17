//! CPU, memory and network.

use ain_core::features::stats::Stats;
use gpui_kit::{Context, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};

use crate::{
    app::Ain,
    draw,
    options::{Field, Kind},
    panel::{PanelBody, PanelCx, meter},
    surfaces::overview::model::{memory, memory_part, percent, rate, stacked},
    theme::Palette,
    ui::{self, Look, color},
    widget::{Glance, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    glance: true,
    tab: true,
    overview: Some("machine"),
    options: &[Field::new(
        "show",
        "On the pill",
        Kind::Choice { default: "cpu", choices: &[("cpu", "CPU load"), ("memory", "Memory use")] },
    )],
    ..Meta::new("stats", "Stats", "CPU, memory and network.", r#"<path d="M2 12.5l3.5-4 3 2.5 5.5-7"/>"#, |cx| {
        mount(cx, |_| StatsView { last: None, cpu_history: Vec::new() })
    })
};

/// Samples the tab's graph spans.
const SLOTS: usize = 60;
/// Samples the pill's sparkline shows.
const GLANCE_SLOTS: usize = 12;
const GRAPH: (f32, f32) = (388.0, 26.0);

pub struct StatsView {
    last: Option<Stats>,
    /// CPU load of the last samples, oldest first.
    cpu_history: Vec<f32>,
}

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

pub fn format_bytes(bytes: f64) -> String {
    let (mut n, mut unit) = (bytes, 0);
    while n >= 1024.0 && unit < UNITS.len() - 1 {
        (n, unit) = (n / 1024.0, unit + 1);
    }
    if n < 10.0 && unit > 0 { format!("{n:.1} {}", UNITS[unit]) } else { format!("{} {}", n.round(), UNITS[unit]) }
}

/// The color a load takes: healthy, busy or hot.
pub fn level(palette: &Palette, load: f32) -> u32 {
    if load >= 0.85 {
        palette.hot
    } else if load >= 0.6 {
        palette.warn
    } else {
        palette.ok
    }
}

impl Widget for StatsView {
    fn glance(&self, _: u64, cx: &gpui_kit::App) -> Option<Glance> {
        let last = self.last?;
        if cx.global::<Ain>().settings.text(META.id, "show").unwrap_or("cpu") == "cpu" {
            let recent = self.cpu_history[self.cpu_history.len().saturating_sub(GLANCE_SLOTS)..].to_vec();
            return Some(Glance { spark: Some(recent), ..Glance::text(format!("{}%", last.cpu.round())) });
        }
        let used = if last.mem_total > 0 { last.mem_used as f32 / last.mem_total as f32 } else { 0.0 };
        Some(Glance { progress: Some(used), ..Glance::text(format!("{}%", (used * 100.0).round())) })
    }

    fn tick(&mut self, tick: Tick, cx: &mut Context<Self>) {
        let Some(sample) = cx.global::<Ain>().services.stats.latest() else { return };
        if self.last.is_some_and(|last| last.sampled_at == sample.sampled_at) {
            return;
        }
        self.last = Some(sample);
        self.cpu_history.push(sample.cpu);
        if self.cpu_history.len() > SLOTS {
            self.cpu_history.remove(0);
        }
        if tick.visible {
            cx.notify();
        }
    }

    /// Three slim rows: the load, the memory, the network. It reads the latest sample itself, so the
    /// panel is right when the widget is on no pill and is never ticked.
    fn panel(&mut self, panel: &mut PanelCx, cx: &mut Context<Self>) -> Option<PanelBody> {
        let look = panel.look;
        let Some(stats) = cx.global::<Ain>().services.stats.latest() else {
            return Some(PanelBody::plain("Reading the machine…", look));
        };
        let line = |label: &'static str, part: f32, value: String, id: &'static str| {
            let high = part > 0.85;
            div()
                .h(px(22.0))
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(div().w(px(32.0)).flex_none().text_size(px(12.0)).text_color(look.muted).child(label))
                .child(meter(id, part, if high { look.warn } else { look.fg }, look))
                .child(div().w(px(84.0)).flex_none().text_size(px(12.0)).text_right().child(SharedString::from(value)))
        };
        let network = div()
            .h(px(22.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().w(px(32.0)).flex_none().text_size(px(12.0)).text_color(look.muted).child("Net"))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_between()
                    .text_size(px(12.0))
                    .child(SharedString::from(format!("↓ {}", rate(stats.rx_per_sec))))
                    .child(SharedString::from(format!("↑ {}", rate(stats.tx_per_sec)))),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(line("CPU", stats.cpu / 100.0, format!("{} %", percent(stats.cpu / 100.0)), "cpu"))
            .child(line("RAM", memory_part(stats.mem_used, stats.mem_total), memory(stats.mem_used, stats.mem_total), "ram"))
            .child(network);
        Some(PanelBody { height: stacked(3, 22.0, 6.0), state: None, action: None, content: body.into_any_element() })
    }
}

/// Label | bar (or download) | value (or upload): every row shares the same three columns.
fn row(label: &'static str, look: &Look, middle: impl IntoElement, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(12.0))
        .child(ui::eyebrow(label, look).w(px(40.0)).flex_none())
        .child(div().flex_1().min_w_0().child(middle))
        .child(div().w(px(104.0)).flex_none().flex().justify_end().child(SharedString::from(value)))
}

impl Render for StatsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let palette = look.palette;
        let Some(stats) = self.last else {
            return div().text_size(px(12.0)).text_color(look.muted).child("Measuring…");
        };
        let memory = if stats.mem_total > 0 { stats.mem_used as f32 / stats.mem_total as f32 } else { 0.0 };
        let cpu = stats.cpu / 100.0;
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(row("CPU", &look, ui::bar(cpu, 6.0, color(level(&palette, cpu)), &look), format!("{}%", stats.cpu.round())))
            .child(row(
                "RAM",
                &look,
                ui::bar(memory, 6.0, color(level(&palette, memory)), &look),
                format!("{} / {}", format_bytes(stats.mem_used as f64), format_bytes(stats.mem_total as f64)),
            ))
            .child(row("NET", &look, format!("↓ {}/s", format_bytes(stats.rx_per_sec)), format!("↑ {}/s", format_bytes(stats.tx_per_sec))))
            .child(draw::sparkline(self.cpu_history.clone(), GRAPH.0, GRAPH.1, SLOTS, look.accent))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{palette, theme_by_id};

    #[test]
    fn formats_bytes_in_the_nearest_unit() {
        assert_eq!(format_bytes(0.0), "0 B");
        assert_eq!(format_bytes(1023.0), "1023 B");
        assert_eq!(format_bytes(1536.0), "1.5 KB");
        assert_eq!(format_bytes(16.0 * 1024.0 * 1024.0 * 1024.0), "16 GB");
        assert_eq!(format_bytes(5e15), "4547 TB");
    }

    #[test]
    fn a_load_is_healthy_busy_or_hot() {
        let palette = palette(theme_by_id("island"), "#000000", "#0a84ff");
        assert_eq!(level(&palette, 0.3), palette.ok);
        assert_eq!(level(&palette, 0.6), palette.warn);
        assert_eq!(level(&palette, 0.85), palette.hot);
    }
}
