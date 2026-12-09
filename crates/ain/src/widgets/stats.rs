//! CPU, memory and network.

use ain_core::features::stats::Stats;
use gpui_kit::{Context, FontWeight, Hsla, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px, relative};

use super::{color, faded, mix};
use crate::{
    app::Ain,
    draw,
    theme::Palette,
    widget::{Glance, Meta, Tick, Widget, mount},
};

pub const META: Meta = Meta {
    id: "stats",
    label: "Stats",
    description: "CPU, memory and network.",
    icon: r#"<path d="M2 12.5l3.5-4 3 2.5 5.5-7"/>"#,
    glance: true,
    tab: true,
    panel_height: None,
    mount: |cx| mount(cx, |_| StatsView { last: None, cpu_history: Vec::new() }),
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
}

/// Label | bar (or download) | value (or upload): every row shares the same three columns.
fn row(label: &'static str, muted: Hsla, middle: impl IntoElement, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .text_size(px(12.0))
        .child(div().w(px(40.0)).flex_none().text_size(px(10.5)).font_weight(FontWeight::SEMIBOLD).text_color(muted).child(label))
        .child(div().flex_1().min_w_0().child(middle))
        .child(div().w(px(104.0)).flex_none().flex().justify_end().child(SharedString::from(value)))
}

fn bar(load: f32, track: Hsla, fill: Hsla) -> impl IntoElement {
    div()
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(track)
        .overflow_hidden()
        .child(div().h_full().w(relative(load.clamp(0.0, 1.0))).rounded(px(3.0)).bg(fill))
}

impl Render for StatsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.global::<Ain>().palette;
        let (muted, track) = (mix(palette.fg, palette.bg, 0.55), faded(palette.fg, 0.10));
        let Some(stats) = self.last else {
            return div().text_size(px(12.0)).text_color(muted).child("Measuring…");
        };
        let memory = if stats.mem_total > 0 { stats.mem_used as f32 / stats.mem_total as f32 } else { 0.0 };
        let cpu = stats.cpu / 100.0;
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(row("CPU", muted, bar(cpu, track, color(level(&palette, cpu))), format!("{}%", stats.cpu.round())))
            .child(row(
                "RAM",
                muted,
                bar(memory, track, color(level(&palette, memory))),
                format!("{} / {}", format_bytes(stats.mem_used as f64), format_bytes(stats.mem_total as f64)),
            ))
            .child(row("NET", muted, format!("↓ {}/s", format_bytes(stats.rx_per_sec)), format!("↑ {}/s", format_bytes(stats.tx_per_sec))))
            .child(draw::sparkline(self.cpu_history.clone(), GRAPH.0, GRAPH.1, SLOTS, color(palette.accent)))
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
