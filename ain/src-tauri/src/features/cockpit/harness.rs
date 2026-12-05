//! The agent harnesses the cockpit can drive, each through its ACP command, and finding them on
//! this computer. AiN never installs one (ADR-0002 §1): it names the command that does.

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use serde::Serialize;
use specta::Type;

/// A harness AiN knows how to start in ACP mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// The command that installs it (or its ACP adapter) globally.
    pub install: &'static str,
    /// The session mode in which it asks before acting. A session that starts in another one
    /// (Claude Code opens in the user's default, which may be `auto`) is switched to it, else the
    /// harness acts without asking and the cockpit's policy never runs (ADR-0002 §4).
    pub ask_mode: Option<&'static str>,
    /// Set in its environment: OpenCode has no session modes and asks only when its config says
    /// so, which it takes inline from `OPENCODE_CONFIG_CONTENT`, over the user's own.
    pub env: &'static [(&'static str, &'static str)],
}

/// In the order the first run prefers them: Claude Code first (ADR-0002 §1).
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "claude",
        label: "Claude Code",
        program: "claude-agent-acp",
        args: &[],
        install: "npm install -g @agentclientprotocol/claude-agent-acp",
        ask_mode: Some("default"),
        env: &[],
    },
    Preset {
        id: "codex",
        label: "Codex",
        program: "codex-acp",
        args: &[],
        install: "npm install -g @agentclientprotocol/codex-acp",
        ask_mode: None,
        env: &[],
    },
    Preset {
        id: "opencode",
        label: "OpenCode",
        program: "opencode",
        args: &["acp"],
        install: "npm install -g opencode-ai",
        ask_mode: None,
        env: &[("OPENCODE_CONFIG_CONTENT", r#"{"permission":"ask"}"#)],
    },
    Preset {
        id: "gemini",
        label: "Gemini CLI",
        program: "gemini",
        args: &["--acp"],
        install: "npm install -g @google/gemini-cli",
        ask_mode: Some("default"),
        env: &[],
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// A preset as Settings lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Harness {
    pub id: String,
    pub label: String,
    pub installed: bool,
    pub install: String,
}

/// Every preset, and whether it is installed, given the `PATH` and, on Windows, `PATHEXT`.
pub fn detect(path: Option<&OsStr>, exts: &[&str]) -> Vec<Harness> {
    PRESETS
        .iter()
        .map(|p| Harness {
            id: p.id.into(),
            label: p.label.into(),
            installed: find(p.program, path, exts).is_some(),
            install: p.install.into(),
        })
        .collect()
}

/// The harness to use: the one chosen, else the first installed, else the first.
pub fn chosen(choice: Option<&str>, found: &[Harness]) -> &'static Preset {
    choice.and_then(preset).or_else(|| found.iter().find(|h| h.installed).and_then(|h| preset(&h.id))).unwrap_or(&PRESETS[0])
}

/// Where `program` is on `path`. With `exts` (Windows), only under a name Windows can start: npm
/// puts an extensionless `sh` script for Git Bash next to each `.cmd` shim, and that one can't be.
pub fn find(program: &str, path: Option<&OsStr>, exts: &[&str]) -> Option<PathBuf> {
    let names: Vec<String> =
        if exts.is_empty() { vec![program.to_owned()] } else { exts.iter().map(|e| format!("{program}{e}")).collect() };
    std::env::split_paths(path?).flat_map(|dir| names.iter().map(move |n| dir.join(n))).find(|p| runnable(p))
}

/// The extensions Windows runs without being named; none elsewhere.
pub fn executable_extensions() -> Vec<String> {
    if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(str::to_lowercase)
            .collect()
    } else {
        Vec::new()
    }
}

#[cfg(unix)]
fn runnable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bin(dir: &Path, name: &str) {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ain-cockpit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn finds_programs_on_the_path() {
        let (a, b) = (scratch("a"), scratch("b"));
        bin(&b, "opencode");
        let path = std::env::join_paths([&a, &b]).unwrap();
        assert_eq!(find("opencode", Some(&path), &[]), Some(b.join("opencode")));
        assert_eq!(find("codex-acp", Some(&path), &[]), None);
        assert_eq!(find("opencode", None, &[]), None);
    }

    #[test]
    fn tries_windows_extensions_and_skips_the_sh_script() {
        let dir = scratch("ext");
        bin(&dir, "codex-acp");
        bin(&dir, "codex-acp.cmd");
        let path = std::env::join_paths([&dir]).unwrap();
        assert_eq!(find("codex-acp", Some(&path), &[".exe", ".cmd"]), Some(dir.join("codex-acp.cmd")));
    }

    #[test]
    fn lists_every_preset_and_what_is_installed() {
        let dir = scratch("detect");
        bin(&dir, "codex-acp");
        let path = std::env::join_paths([&dir]).unwrap();
        let found = detect(Some(&path), &[]);
        assert_eq!(
            found.iter().map(|h| (h.id.as_str(), h.installed)).collect::<Vec<_>>(),
            [("claude", false), ("codex", true), ("opencode", false), ("gemini", false)]
        );
        assert!(found[0].install.contains("claude-agent-acp"));
    }

    #[test]
    fn makes_claude_code_and_opencode_ask() {
        assert_eq!(preset("claude").unwrap().ask_mode, Some("default"));
        let (name, config) = preset("opencode").unwrap().env[0];
        assert_eq!(name, "OPENCODE_CONFIG_CONTENT");
        assert_eq!(serde_json::from_str::<serde_json::Value>(config).unwrap(), serde_json::json!({ "permission": "ask" }));
    }

    #[test]
    fn picks_the_choice_else_the_first_installed_else_claude() {
        let h = |id: &str, installed| Harness { id: id.into(), label: String::new(), installed, install: String::new() };
        let found = [h("claude", false), h("codex", true)];
        assert_eq!(chosen(Some("opencode"), &found).id, "opencode");
        assert_eq!(chosen(None, &found).id, "codex");
        assert_eq!(chosen(Some("nope"), &found).id, "codex");
        assert_eq!(chosen(None, &[h("claude", false)]).id, "claude");
    }
}
