//! The command palette: one shortcut to start apps, open files, calculate, search the web, run a
//! command line, lock or shut down the computer, and run the app's own commands. A tool only: no
//! tab, no glance, just its command (drawn in `surfaces/palette`).

use ain_core::popup::Surface;
use gpui_kit::{Context, Empty, IntoElement, Render, Window};

use crate::{
    options::{Field, Kind},
    widget::{Command, Meta, Widget, mount},
};

const ICON: &str = r#"<rect x="2" y="2.75" width="12" height="10.5" rx="2.25"/><path d="M4.75 6.25 6.75 8l-2 1.75M8.5 9.75h2.75"/>"#;

/// The web search engines, as `surfaces::palette`'s `ENGINES` has them.
const ENGINES: &[(&str, &str)] = &[
    ("duckduckgo", "DuckDuckGo"),
    ("google", "Google"),
    ("bing", "Bing"),
    ("brave", "Brave Search"),
    ("qwant", "Qwant"),
    ("ecosia", "Ecosia"),
    ("startpage", "Startpage"),
];

pub const META: Meta = Meta {
    options: &[
        Field::new("files", "Search files", Kind::Toggle(true))
            .hint("By name, in your home folder a few levels deep; hidden and generated folders are left out."),
        Field::new("folders", "Also search in", Kind::List { placeholder: "A folder, e.g. ~/Projects" })
            .hint("Folders outside your home folder, searched the same way."),
        Field::new("engine", "Web search", Kind::Choice { default: "duckduckgo", choices: ENGINES }),
        Field::new("confirm", "Ask before signing out, restarting or shutting down", Kind::Toggle(true)),
    ],
    commands: &[Command {
        id: "open",
        label: "Command palette",
        description: "> runs a command line, ? searches the web, = calculates.",
        shortcut: Some("Super+Alt+Space"),
        surface: Surface::Popup,
    }],
    ..Meta::new("palette", "Command palette", "Apps, files, calculations and commands, from one shortcut.", ICON, |cx| {
        mount(cx, |_| Palette)
    })
};

/// Never placed: the layout has nowhere to put a widget without a tab or a glance.
pub struct Palette;

impl Widget for Palette {}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surfaces::palette;

    #[test]
    fn is_a_tool_on_a_shortcut_with_no_tab_or_glance() {
        assert_eq!((META.tab, META.glance), (false, false));
        let commands: Vec<String> = META.commands.iter().map(|command| format!("{}.{}", META.id, command.id)).collect();
        assert_eq!(commands, [palette::COMMAND]);
        let shortcut = META.commands[0].shortcut.unwrap_or_default();
        assert_eq!(shortcut, "Super+Alt+Space");
        assert!(shortcut.parse::<global_hotkey::hotkey::HotKey>().is_ok(), "one the system understands");
    }

    #[test]
    fn offers_every_search_engine_the_palette_knows() {
        let known: Vec<(&str, &str)> = palette::ENGINES.iter().map(|engine| (engine.id, engine.label)).collect();
        assert_eq!(ENGINES, known);
        let Kind::Choice { default, .. } = META.options[2].kind else { panic!("the engine is a choice") };
        assert_eq!(default, palette::engine(None).id);
    }
}
