//! The island's colors: built-in themes named after the editor themes they follow, with the
//! user's own pill and accent colors on top.

/// A color as the settings store it: "#rrggbb", lowercase.
pub type Hex = &'static str;

/// A color theme for the island: its background, text, accent and the colors that carry meaning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub bg: Hex,
    pub fg: Hex,
    pub accent: Hex,
    /// Success, healthy load.
    pub ok: Hex,
    /// Warnings, medium load.
    pub warn: Hex,
    /// Errors, recording, high load.
    pub hot: Hex,
    /// A finished timer.
    pub done: Hex,
}

#[allow(clippy::too_many_arguments, reason = "one row per theme reads as a table")]
const fn t(id: &'static str, name: &'static str, bg: Hex, fg: Hex, accent: Hex, ok: Hex, warn: Hex, hot: Hex, done: Hex) -> Theme {
    Theme { id, name, bg, fg, accent, ok, warn, hot, done }
}

/// Built-in themes. The first is the default.
pub const THEMES: &[Theme] = &[
    t("island", "AiN", "#000000", "#f5f5f7", "#0a84ff", "#30d158", "#ffd60a", "#ff453a", "#ff9f0a"),
    t("monokai", "Monokai", "#272822", "#f8f8f2", "#66d9ef", "#a6e22e", "#e6db74", "#f92672", "#fd971f"),
    t("monokai-pro", "Monokai Pro", "#2d2a2e", "#fcfcfa", "#78dce8", "#a9dc76", "#ffd866", "#ff6188", "#fc9867"),
    t("tokyo-night", "Tokyo Night", "#1a1b26", "#c0caf5", "#7aa2f7", "#9ece6a", "#e0af68", "#f7768e", "#ff9e64"),
    t("tokyo-night-storm", "Tokyo Night Storm", "#24283b", "#c0caf5", "#7aa2f7", "#9ece6a", "#e0af68", "#f7768e", "#ff9e64"),
    t("tokyo-night-moon", "Tokyo Night Moon", "#222436", "#c8d3f5", "#82aaff", "#c3e88d", "#ffc777", "#ff757f", "#ff966c"),
    t("tokyo-night-day", "Tokyo Night Day", "#e1e2e7", "#3760bf", "#2e7de9", "#587539", "#8c6c3e", "#f52a65", "#b15c00"),
    t("dracula", "Dracula", "#282a36", "#f8f8f2", "#bd93f9", "#50fa7b", "#f1fa8c", "#ff5555", "#ffb86c"),
    t("nord", "Nord", "#2e3440", "#eceff4", "#88c0d0", "#a3be8c", "#ebcb8b", "#bf616a", "#d08770"),
    t("gruvbox-dark", "Gruvbox Dark", "#282828", "#ebdbb2", "#83a598", "#b8bb26", "#fabd2f", "#fb4934", "#fe8019"),
    t("gruvbox-light", "Gruvbox Light", "#fbf1c7", "#3c3836", "#076678", "#79740e", "#b57614", "#9d0006", "#af3a03"),
    t("solarized-dark", "Solarized Dark", "#002b36", "#93a1a1", "#268bd2", "#859900", "#b58900", "#dc322f", "#cb4b16"),
    t("solarized-light", "Solarized Light", "#fdf6e3", "#586e75", "#268bd2", "#859900", "#b58900", "#dc322f", "#cb4b16"),
    t("one-dark", "One Dark", "#282c34", "#abb2bf", "#61afef", "#98c379", "#e5c07b", "#e06c75", "#d19a66"),
    t("one-light", "One Light", "#fafafa", "#383a42", "#4078f2", "#50a14f", "#c18401", "#e45649", "#986801"),
    t("catppuccin-latte", "Catppuccin Latte", "#eff1f5", "#4c4f69", "#8839ef", "#40a02b", "#df8e1d", "#d20f39", "#fe640b"),
    t("catppuccin-frappe", "Catppuccin Frappé", "#303446", "#c6d0f5", "#ca9ee6", "#a6d189", "#e5c890", "#e78284", "#ef9f76"),
    t("catppuccin-macchiato", "Catppuccin Macchiato", "#24273a", "#cad3f5", "#c6a0f6", "#a6da95", "#eed49f", "#ed8796", "#f5a97f"),
    t("catppuccin-mocha", "Catppuccin Mocha", "#1e1e2e", "#cdd6f4", "#cba6f7", "#a6e3a1", "#f9e2af", "#f38ba8", "#fab387"),
    t("rose-pine", "Rosé Pine", "#191724", "#e0def4", "#c4a7e7", "#9ccfd8", "#f6c177", "#eb6f92", "#ebbcba"),
    t("rose-pine-moon", "Rosé Pine Moon", "#232136", "#e0def4", "#c4a7e7", "#9ccfd8", "#f6c177", "#eb6f92", "#ea9a97"),
    t("rose-pine-dawn", "Rosé Pine Dawn", "#faf4ed", "#575279", "#907aa9", "#56949f", "#ea9d34", "#b4637a", "#d7827e"),
    t("everforest-dark", "Everforest Dark", "#2d353b", "#d3c6aa", "#7fbbb3", "#a7c080", "#dbbc7f", "#e67e80", "#e69875"),
    t("everforest-light", "Everforest Light", "#fdf6e3", "#5c6a72", "#3a94c5", "#8da101", "#dfa000", "#f85552", "#f57d26"),
    t("kanagawa-wave", "Kanagawa Wave", "#1f1f28", "#dcd7ba", "#7e9cd8", "#98bb6c", "#e6c384", "#ff5d62", "#ffa066"),
    t("kanagawa-dragon", "Kanagawa Dragon", "#181616", "#c5c9c5", "#8ba4b0", "#87a987", "#c4b28a", "#c4746e", "#b6927b"),
    t("kanagawa-lotus", "Kanagawa Lotus", "#f2ecbc", "#545464", "#4d699b", "#6f894e", "#77713f", "#c84053", "#cc6d00"),
    t("ayu-dark", "Ayu Dark", "#0d1017", "#bfbdb6", "#e6b450", "#aad94c", "#ffb454", "#d95757", "#ff8f40"),
    t("ayu-mirage", "Ayu Mirage", "#1f2430", "#cccac2", "#ffcc66", "#d5ff80", "#ffd173", "#f28779", "#ffad66"),
    t("ayu-light", "Ayu Light", "#fcfcfc", "#5c6166", "#ffaa33", "#86b300", "#f2ae49", "#f07171", "#fa8d3e"),
    t("github-dark", "GitHub Dark", "#0d1117", "#e6edf3", "#2f81f7", "#3fb950", "#d29922", "#f85149", "#db6d28"),
    t("github-dark-dimmed", "GitHub Dark Dimmed", "#22272e", "#adbac7", "#539bf5", "#57ab5a", "#c69026", "#e5534b", "#cc6b2c"),
    t("github-light", "GitHub Light", "#ffffff", "#1f2328", "#0969da", "#1a7f37", "#9a6700", "#d1242f", "#bc4c00"),
    t("vscode-dark", "VS Code Dark+", "#1e1e1e", "#d4d4d4", "#007acc", "#4ec9b0", "#dcdcaa", "#f44747", "#ce9178"),
    t("darcula", "Darcula", "#2b2b2b", "#a9b7c6", "#6897bb", "#6a8759", "#bbb529", "#ff6b68", "#cc7832"),
    t("material-palenight", "Material Palenight", "#292d3e", "#a6accd", "#82aaff", "#c3e88d", "#ffcb6b", "#f07178", "#f78c6c"),
    t("material-darker", "Material Darker", "#212121", "#eeffff", "#80cbc4", "#c3e88d", "#ffcb6b", "#f07178", "#f78c6c"),
    t("night-owl", "Night Owl", "#011627", "#d6deeb", "#82aaff", "#addb67", "#ecc48d", "#ef5350", "#f78c6c"),
    t("cobalt2", "Cobalt2", "#193549", "#ffffff", "#ffc600", "#3ad900", "#ffee80", "#ff628c", "#ff9d00"),
    t("synthwave-84", "SynthWave '84", "#262335", "#ffffff", "#ff7edb", "#72f1b8", "#fede5d", "#fe4450", "#f97e72"),
    t("shades-of-purple", "Shades of Purple", "#2d2b55", "#ffffff", "#fad000", "#a5ff90", "#fad000", "#ec3a37", "#ff9d00"),
    t("horizon", "Horizon", "#1c1e26", "#e0e0e0", "#26bbd9", "#29d398", "#fac29a", "#e95678", "#f09483"),
    t("oceanic-next", "Oceanic Next", "#1b2b34", "#d8dee9", "#6699cc", "#99c794", "#fac863", "#ec5f67", "#f99157"),
    t("tomorrow-night", "Tomorrow Night", "#1d1f21", "#c5c8c6", "#81a2be", "#b5bd68", "#f0c674", "#cc6666", "#de935f"),
    t("nightfox", "Nightfox", "#192330", "#cdcecf", "#719cd6", "#81b29a", "#dbc074", "#c94f6d", "#f4a261"),
    t("poimandres", "Poimandres", "#1b1e28", "#a6accd", "#add7ff", "#5de4c7", "#fffac2", "#d0679d", "#f087bd"),
    t("andromeda", "Andromeda", "#23262e", "#d5ced9", "#00e8c6", "#96e072", "#ffe66d", "#ee5d43", "#f39c12"),
    t("panda", "Panda", "#292a2b", "#e6e6e6", "#19f9d8", "#19f9d8", "#ffb86c", "#ff2c6d", "#ffb86c"),
    t("iceberg", "Iceberg", "#161821", "#c6c8d1", "#84a0c6", "#b4be82", "#e2a478", "#e27878", "#e2a478"),
    t("zenburn", "Zenburn", "#3f3f3f", "#dcdccc", "#8cd0d3", "#7f9f7f", "#f0dfaf", "#cc9393", "#dfaf8f"),
    t("oxocarbon", "Oxocarbon", "#161616", "#f2f4f8", "#78a9ff", "#42be65", "#ffe97b", "#ee5396", "#ff7eb6"),
    t("vesper", "Vesper", "#101010", "#ffffff", "#ffc799", "#99ffe4", "#ffc799", "#ff8080", "#ffc799"),
    t("flexoki-dark", "Flexoki Dark", "#100f0f", "#cecdc3", "#4385be", "#879a39", "#d0a215", "#d14d41", "#da702c"),
    t("flexoki-light", "Flexoki Light", "#fffcf0", "#100f0f", "#205ea6", "#66800b", "#ad8301", "#af3029", "#bc5215"),
];

/// The theme with this id, or the default one.
pub fn theme_by_id(id: &str) -> &'static Theme {
    THEMES.iter().find(|theme| theme.id == id).unwrap_or(&THEMES[0])
}

/// "#rrggbb" as 0xRRGGBB; `None` for anything else.
pub fn parse_hex(hex: &str) -> Option<u32> {
    let digits = hex.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(digits, 16).ok()).flatten()
}

/// "#rrggbb" from what someone typed ("0A84FF", "#0a84ff", "#08f"), or `None`.
pub fn typed_hex(typed: &str) -> Option<String> {
    let raw = typed.trim().trim_start_matches('#').to_ascii_lowercase();
    let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
    match raw.len() {
        6 if hex(&raw) => Some(format!("#{raw}")),
        3 if hex(&raw) => Some(format!("#{}", raw.chars().flat_map(|c| [c, c]).collect::<String>())),
        _ => None,
    }
}

/// Hue 0–360, saturation and value 0–1, as a color picker shows them.
pub type Hsv = [f64; 3];

/// A color ("#rrggbb") as a picker shows it; black for anything else.
pub fn hex_to_hsv(hex: &str) -> Hsv {
    let rgb = parse_hex(hex).unwrap_or(0);
    let [r, g, b] = [16, 8, 0].map(|shift| f64::from((rgb >> shift) & 0xff) / 255.0);
    let max = r.max(g).max(b);
    let spread = max - r.min(g).min(b);
    let sixth = if spread == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / spread) % 6.0
    } else if max == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    [(sixth * 60.0 + 360.0) % 360.0, if max == 0.0 { 0.0 } else { spread / max }, max]
}

/// What a picker shows, as the settings store it: "#rrggbb".
pub fn hsv_to_hex([hue, saturation, value]: Hsv) -> String {
    let channel = |n: f64| {
        let k = (n + hue / 60.0) % 6.0;
        let c = value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0);
        (c * 255.0).round().clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(5.0), channel(3.0), channel(1.0))
}

/// Whether dark text reads better than light text on this color (WCAG relative luminance).
pub fn is_light(rgb: u32) -> bool {
    let channel = |shift: u32| {
        let c = f64::from((rgb >> shift) & 0xff) / 255.0;
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0) > 0.18
}

/// The island's colors, as 0xRRGGBB: the theme, with the user's own pill and accent colors on top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: u32,
    pub fg: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub ok: u32,
    pub warn: u32,
    pub hot: u32,
    pub done: u32,
    /// Whether the pill is light, so what is drawn on it is dark.
    pub light: bool,
}

const DARK_TEXT: u32 = 0x1c1c1e;
const LIGHT_TEXT: u32 = 0xf5f5f7;

pub fn palette(theme: &Theme, pill_color: &str, accent_color: &str) -> Palette {
    let of = |hex: &str, fallback: u32| parse_hex(hex).unwrap_or(fallback);
    let bg = of(pill_color, 0x000000);
    let accent = of(accent_color, 0x0a84ff);
    let light = is_light(bg);
    // The theme's text color only fits backgrounds of the same lightness; otherwise use a neutral one.
    let fg = match (is_light(of(theme.bg, 0)) == light, light) {
        (true, _) => of(theme.fg, LIGHT_TEXT),
        (false, true) => DARK_TEXT,
        (false, false) => LIGHT_TEXT,
    };
    Palette {
        bg,
        fg,
        accent,
        on_accent: if is_light(accent) { DARK_TEXT } else { 0xffffff },
        ok: of(theme.ok, 0x30d158),
        warn: of(theme.warn, 0xffd60a),
        hot: of(theme.hot, 0xff453a),
        done: of(theme.done, 0xff9f0a),
        light,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_survives_the_trip_through_the_picker() {
        for color in ["#000000", "#ffffff", "#0a84ff", "#ff375f", "#7aa2f7", "#272822"] {
            assert_eq!(hsv_to_hex(hex_to_hsv(color)), color);
        }
        for theme in THEMES {
            for color in [theme.bg, theme.fg, theme.accent] {
                assert_eq!(hsv_to_hex(hex_to_hsv(color)), color, "{}", theme.id);
            }
        }
    }

    #[test]
    fn reads_hue_saturation_and_value() {
        assert_eq!(hex_to_hsv("#ff0000"), [0.0, 1.0, 1.0]);
        assert_eq!(hex_to_hsv("#00ff00"), [120.0, 1.0, 1.0]);
        assert_eq!(hex_to_hsv("#0000ff"), [240.0, 1.0, 1.0]);
        // A hue below red's wraps around rather than going negative.
        assert_eq!(hex_to_hsv("#ff0080")[0].round(), 330.0);
        // Grays have no hue, black no saturation either; so has what isn't a color.
        assert_eq!(hex_to_hsv("#808080"), [0.0, 0.0, 128.0 / 255.0]);
        assert_eq!(hex_to_hsv("#000000"), [0.0, 0.0, 0.0]);
        assert_eq!(hex_to_hsv("orange"), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn writes_what_the_picker_shows_as_the_settings_store_it() {
        assert_eq!(hsv_to_hex([0.0, 0.5, 0.75]), "#bf6060");
        assert_eq!(hsv_to_hex([120.0, 1.0, 1.0]), "#00ff00");
        assert_eq!(hsv_to_hex([359.0, 1.0, 1.0]), "#ff0004");
        assert_eq!(hsv_to_hex([200.0, 0.0, 1.0]), "#ffffff");
        assert_eq!(hsv_to_hex([200.0, 1.0, 0.0]), "#000000");
    }

    #[test]
    fn every_theme_has_a_unique_id_and_real_colors() {
        for (i, theme) in THEMES.iter().enumerate() {
            assert!(THEMES[..i].iter().all(|other| other.id != theme.id), "{} twice", theme.id);
            for color in [theme.bg, theme.fg, theme.accent, theme.ok, theme.warn, theme.hot, theme.done] {
                assert!(parse_hex(color).is_some(), "{}: {color}", theme.id);
            }
        }
        assert_eq!(theme_by_id("nord").name, "Nord");
        assert_eq!(theme_by_id("gone").id, "island");
    }

    #[test]
    fn reads_typed_colors() {
        assert_eq!(typed_hex(" 0A84FF "), Some("#0a84ff".into()));
        assert_eq!(typed_hex("#08f"), Some("#0088ff".into()));
        assert_eq!(typed_hex("#0a84f"), None);
        assert_eq!(typed_hex("blue"), None);
        assert_eq!(parse_hex("#0A84ff"), Some(0x0a84ff));
        assert_eq!(parse_hex("0a84ff"), None);
    }

    #[test]
    fn tells_light_backgrounds_from_dark_ones() {
        assert!(is_light(0xffffff) && is_light(0xfbf1c7));
        assert!(!is_light(0x000000) && !is_light(0x282a36));
    }

    #[test]
    fn text_follows_the_pills_own_color() {
        let dracula = theme_by_id("dracula");
        assert_eq!(palette(dracula, "#282a36", "#bd93f9").fg, 0xf8f8f2);
        // A light pill under a dark theme: the theme's light text wouldn't read.
        let on_white = palette(dracula, "#ffffff", "#ffd60a");
        assert_eq!((on_white.fg, on_white.light, on_white.on_accent), (DARK_TEXT, true, DARK_TEXT));
        assert_eq!(palette(theme_by_id("github-light"), "#000000", "#0a84ff").fg, LIGHT_TEXT);
        // Unreadable colors fall back to the defaults.
        assert_eq!(palette(dracula, "red", "?").bg, 0x000000);
    }
}
