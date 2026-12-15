//! What a harness has on this computer, read from its own files: the commands and skills the user
//! or a plugin installed, and the MCP servers it is set up with. The running harness is the
//! authority on what it can do and says so itself (`SessionUpdate::AvailableCommandsUpdate`, which
//! is why a new harness version's own commands need nothing here); the files are what there is to
//! offer before it has started, and what shows a skill installed a moment ago before it has
//! looked again. Nothing is kept: each call reads the folders anew, which are small, so a new
//! file shows at the next call and never needs the app to restart.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

use super::model::{Slash, SlashKind};

/// The most a file is read for, and the most of each kind kept: a folder of something else
/// (a log, a checkout) is not read through.
const LARGEST_FILE: u64 = 256 * 1024;
const MOST_ENTRIES: usize = 4000;
/// How deep a plugin folder is looked into for plugins.
const PLUGIN_DEPTH: usize = 7;

/// An MCP server a harness is set up with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    /// The command it runs, or the address it is reached at.
    pub detail: String,
    /// Reached over the network rather than started here.
    pub remote: bool,
}

/// What was found for one harness.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Discovery {
    pub harness: String,
    /// Commands and skills, by name.
    pub commands: Vec<Slash>,
    pub servers: Vec<Server>,
}

/// Where the harnesses keep their files, and the variables that move them.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`, else `~/.config`.
    pub config: PathBuf,
    pub vars: HashMap<String, String>,
}

impl Env {
    pub fn system() -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        let vars: HashMap<String, String> = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "XDG_CONFIG_HOME", "GEMINI_CLI_HOME"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()).map(|value| (name.to_owned(), value)))
            .collect();
        let config = vars.get("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
        Self { home, config, vars }
    }

    fn var_path(&self, name: &str) -> Option<PathBuf> {
        self.vars.get(name).map(PathBuf::from)
    }
}

/// How a file of commands is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    /// Markdown, with front matter saying what it is.
    Markdown,
    /// TOML, with a `description` and a `prompt`.
    Toml,
}

/// A folder of commands, one file each.
#[derive(Debug, Clone)]
struct Commands {
    dir: PathBuf,
    format: Format,
    /// What joins a folder's name to a command's inside it: `plugin:name`, `folder:name`.
    separator: &'static str,
    /// Goes before every name: a plugin's.
    prefix: Option<String>,
}

/// A file that lists MCP servers.
#[derive(Debug, Clone)]
enum Servers {
    /// JSON (or JSON with comments), the servers at these keys, and the kind of entry in it.
    Json { path: PathBuf, key: &'static [&'static str], opencode: bool, prefix: Option<String> },
    /// TOML, in the `[mcp_servers.name]` tables.
    Toml { path: PathBuf, table: &'static str },
}

/// Everything to read for one harness.
#[derive(Debug, Clone, Default)]
struct Plan {
    commands: Vec<Commands>,
    /// Folders of skills: one folder each, with a `SKILL.md`. With the prefix, if a plugin's.
    skills: Vec<(PathBuf, Option<String>)>,
    /// Folders in which plugins are (each with a `.claude-plugin/plugin.json`).
    plugins: Vec<PathBuf>,
    servers: Vec<Servers>,
}

fn plan(harness: &str, env: &Env) -> Plan {
    let home = &env.home;
    // The folder of skills the agents share, whichever harness reads it.
    let shared = (home.join(".agents").join("skills"), None);
    let mut plan = Plan::default();
    match harness {
        "claude" => {
            let base = env.var_path("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
            plan.commands.push(Commands { dir: base.join("commands"), format: Format::Markdown, separator: ":", prefix: None });
            plan.skills.push((base.join("skills"), None));
            plan.plugins.push(base.join("plugins"));
            // The user's servers are in `.claude.json`, beside the folder (or in it, when moved).
            let own = if env.vars.contains_key("CLAUDE_CONFIG_DIR") { base.join(".claude.json") } else { home.join(".claude.json") };
            plan.servers.push(Servers::Json { path: own, key: &["mcpServers"], opencode: false, prefix: None });
        }
        "codex" => {
            let base = env.var_path("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
            plan.commands.push(Commands { dir: base.join("prompts"), format: Format::Markdown, separator: ":", prefix: None });
            plan.skills.push((base.join("skills"), None));
            plan.servers.push(Servers::Toml { path: base.join("config.toml"), table: "mcp_servers" });
        }
        "opencode" => {
            let base = env.config.join("opencode");
            for folder in ["command", "commands"] {
                plan.commands.push(Commands { dir: base.join(folder), format: Format::Markdown, separator: "/", prefix: None });
            }
            for folder in ["skill", "skills"] {
                plan.skills.push((base.join(folder), None));
            }
            // It reads the skills Claude Code's way too.
            plan.skills.push((home.join(".claude").join("skills"), None));
            for file in ["opencode.json", "opencode.jsonc", "config.json"] {
                plan.servers.push(Servers::Json { path: base.join(file), key: &["mcp"], opencode: true, prefix: None });
            }
        }
        "gemini" => {
            let base = env.var_path("GEMINI_CLI_HOME").unwrap_or_else(|| home.clone()).join(".gemini");
            plan.commands.push(Commands { dir: base.join("commands"), format: Format::Toml, separator: ":", prefix: None });
            plan.skills.push((base.join("skills"), None));
            plan.servers.push(Servers::Json { path: base.join("settings.json"), key: &["mcpServers"], opencode: false, prefix: None });
        }
        // One this version doesn't know: the shared folder is all there is to read.
        _ => {}
    }
    plan.skills.push(shared);
    plan
}

/// Reads what `harness` has on this computer.
pub fn discover(harness: &str, env: &Env) -> Discovery {
    let mut plan = plan(harness, env);
    // A plugin is a folder that carries its own commands, skills and servers, named after it.
    for folder in std::mem::take(&mut plan.plugins) {
        // The plugins the user installed and left on; with no record of which, every one in the folder.
        let roots = enabled_plugin_roots(&folder).unwrap_or_else(|| plugin_roots(&folder, 0));
        for root in roots {
            let name = plugin_name(&root);
            plan.commands.push(Commands {
                dir: root.join("commands"),
                format: Format::Markdown,
                separator: ":",
                prefix: Some(name.clone()),
            });
            plan.skills.push((root.join("skills"), Some(name.clone())));
            plan.servers.push(Servers::Json { path: root.join(".mcp.json"), key: &[], opencode: false, prefix: Some(name.clone()) });
        }
    }
    let mut commands = Vec::new();
    for source in &plan.commands {
        commands.extend(read_commands(source));
    }
    for (dir, prefix) in &plan.skills {
        commands.extend(read_skills(dir, prefix.as_deref()));
    }
    let mut servers = Vec::new();
    for source in &plan.servers {
        servers.extend(read_servers(source));
    }
    commands.truncate(MOST_ENTRIES);
    Discovery {
        harness: harness.to_owned(),
        commands: unique(commands, |c| c.name.to_lowercase()),
        servers: unique(servers, |s| s.name.clone()),
    }
}

/// The first of each name, in order of name: what is nearer the user comes first in the plan.
fn unique<T>(items: Vec<T>, key: impl Fn(&T) -> String) -> Vec<T> {
    let mut seen = std::collections::HashSet::new();
    let mut kept: Vec<(String, T)> =
        items.into_iter().map(|item| (key(&item), item)).filter(|(name, _)| seen.insert(name.clone())).collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    kept.into_iter().map(|(_, item)| item).collect()
}

/// The text of a file, when it is a file of a size worth reading.
fn text_of(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    (meta.is_file() && meta.len() <= LARGEST_FILE).then(|| fs::read_to_string(path).ok()).flatten()
}

/// The folders under `folder` that are plugins, looked for a few levels down.
fn plugin_roots(folder: &Path, depth: usize) -> Vec<PathBuf> {
    if depth > PLUGIN_DEPTH {
        return Vec::new();
    }
    if folder.join(".claude-plugin").join("plugin.json").is_file() {
        return vec![folder.to_path_buf()];
    }
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !matches!(entry.file_name().to_str(), Some("node_modules" | ".git" | "skills" | "commands")))
        .flat_map(|entry| plugin_roots(&entry.path(), depth + 1))
        .collect()
}

/// The folders of the plugins Claude Code has installed and turned on, from its own records: the
/// plugins' cache keeps every version it ever fetched, and a plugin turned off is still there.
/// `None` when there is no record, as before its first plugin.
fn enabled_plugin_roots(plugins: &Path) -> Option<Vec<PathBuf>> {
    let record: serde_json::Value = serde_json::from_str(&text_of(&plugins.join("installed_plugins.json"))?).ok()?;
    let installed = record.get("plugins")?.as_object()?;
    let settings = plugins
        .parent()
        .and_then(|base| text_of(&base.join("settings.json")))
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&plain_json(&text)).ok());
    let enabled = settings.as_ref().and_then(|settings| settings.get("enabledPlugins")).and_then(serde_json::Value::as_object);
    Some(
        installed
            .iter()
            .filter(|(key, _)| enabled.is_some_and(|enabled| enabled.get(key.as_str()).and_then(serde_json::Value::as_bool) == Some(true)))
            .flat_map(|(_, installs)| installs.as_array().into_iter().flatten())
            .filter_map(|install| install.get("installPath").and_then(serde_json::Value::as_str).map(PathBuf::from))
            .filter(|root| root.is_dir())
            .collect(),
    )
}

/// A plugin's name: the one its manifest gives, else its folder's.
fn plugin_name(root: &Path) -> String {
    text_of(&root.join(".claude-plugin").join("plugin.json"))
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|manifest| manifest.get("name").and_then(|name| name.as_str()).map(str::to_owned))
        .or_else(|| root.file_name().and_then(OsStr::to_str).map(str::to_owned))
        .unwrap_or_default()
}

/// The front matter of a Markdown file: its `key: value` lines between two `---`, and what follows.
pub fn front_matter(text: &str) -> (Vec<(String, String)>, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text.strip_prefix("---") else { return (Vec::new(), text) };
    let rest = rest.trim_start_matches([' ', '\t']);
    let Some(rest) = rest.strip_prefix("\r\n").or_else(|| rest.strip_prefix('\n')) else { return (Vec::new(), text) };
    // The closing line is a `---` alone on its own.
    let mut offset = 0;
    let mut block = Vec::new();
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            return (pairs(&block), &rest[offset + line.len()..]);
        }
        block.push(line.trim_end_matches(['\r', '\n']));
        offset += line.len();
    }
    (Vec::new(), text)
}

/// `key: value` pairs of front matter. A value goes on over the indented lines after it, which a
/// `>` or `|` says outright and a quoted or plain value does just as well in YAML.
fn pairs(lines: &[&str]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        let Some((key, value)) = line.split_once(':') else { continue };
        if key.starts_with([' ', '\t', '#', '-']) || key.trim().is_empty() {
            continue;
        }
        let mut parts = vec![value.trim()];
        while at < lines.len() && (lines[at].starts_with([' ', '\t']) || lines[at].trim().is_empty()) {
            parts.push(lines[at].trim());
            at += 1;
        }
        let value = if matches!(parts[0], ">" | "|" | ">-" | "|-" | ">+" | "|+") { &parts[1..] } else { &parts[..] };
        let joined = value.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(" ");
        out.push((key.trim().to_lowercase(), unquoted(&joined)));
    }
    out
}

/// A value without the quotes around it; in double quotes, with the escapes YAML has in them read.
fn unquoted(value: &str) -> String {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('n' | 't') => out.push(' '),
                Some('u') => {
                    let code: String = chars.by_ref().take(4).collect();
                    out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                }
                Some(other) => out.push(other),
                None => {}
            }
        }
        return out;
    }
    value.strip_prefix('\'').and_then(|rest| rest.strip_suffix('\'')).unwrap_or(value).replace("''", "'")
}

fn field<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(name, _)| name == key).map(|(_, value)| value.as_str()).filter(|value| !value.is_empty())
}

/// One line to say what a thing does: at most this long, on one line.
fn one_line(text: &str) -> String {
    const LONGEST: usize = 200;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= LONGEST { line } else { format!("{}…", line.chars().take(LONGEST - 1).collect::<String>().trim_end()) }
}

/// The first line of a file's body that says something, for a command that doesn't say what it does.
fn first_line(body: &str) -> String {
    body.lines().map(|line| line.trim().trim_start_matches('#').trim()).find(|line| !line.is_empty()).map(one_line).unwrap_or_default()
}

fn read_commands(source: &Commands) -> Vec<Slash> {
    let extension = match source.format {
        Format::Markdown => "md",
        Format::Toml => "toml",
    };
    let mut files = Vec::new();
    walk(&source.dir, &source.dir, extension, &mut files, 0);
    files
        .into_iter()
        .filter_map(|(path, relative)| {
            let text = text_of(&path)?;
            let (description, hint) = match source.format {
                Format::Markdown => {
                    let (meta, body) = front_matter(&text);
                    let description = field(&meta, "description").map(one_line).unwrap_or_else(|| first_line(body));
                    (description, field(&meta, "argument-hint").or_else(|| field(&meta, "argument_hint")).map(str::to_owned))
                }
                Format::Toml => {
                    let table: toml::Table = text.parse().ok()?;
                    let description = table.get("description").and_then(toml::Value::as_str).map(one_line);
                    let prompt = table.get("prompt").and_then(toml::Value::as_str).map(first_line);
                    (description.or(prompt).unwrap_or_default(), None)
                }
            };
            let name = relative.join(source.separator);
            let name = match &source.prefix {
                Some(prefix) => format!("{prefix}:{name}"),
                None => name,
            };
            Some(Slash { name, description, hint, kind: SlashKind::Command, advertised: false })
        })
        .collect()
}

/// The files of `extension` under `dir`, with the names of the folders and the file between `root` and each.
fn walk(root: &Path, dir: &Path, extension: &str, out: &mut Vec<(PathBuf, Vec<String>)>, depth: usize) {
    if depth > 6 || out.len() >= MOST_ENTRIES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            walk(root, &path, extension, out, depth + 1);
        } else if path.extension().and_then(OsStr::to_str).is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
            && let Ok(relative) = path.strip_prefix(root)
        {
            let mut parts: Vec<String> = relative.iter().filter_map(OsStr::to_str).map(str::to_owned).collect();
            if let Some(last) = parts.last_mut() {
                *last = last.trim_end_matches(&format!(".{extension}")[..]).to_owned();
                // Whatever case the extension was in.
                if let Some(stem) = path.file_stem().and_then(OsStr::to_str) {
                    *last = stem.to_owned();
                }
            }
            out.push((path, parts));
        }
    }
}

fn read_skills(dir: &Path, prefix: Option<&str>) -> Vec<Slash> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut folders: Vec<_> = entries.flatten().filter(|entry| entry.path().join("SKILL.md").is_file()).collect();
    folders.sort_by_key(|entry| entry.file_name());
    folders
        .into_iter()
        .filter_map(|entry| {
            let text = text_of(&entry.path().join("SKILL.md"))?;
            let (meta, body) = front_matter(&text);
            let folder = entry.file_name().to_str()?.to_owned();
            let name = field(&meta, "name").map(str::to_owned).unwrap_or(folder);
            let name = match prefix {
                Some(prefix) => format!("{prefix}:{name}"),
                None => name,
            };
            let description = field(&meta, "description").map(one_line).unwrap_or_else(|| first_line(body));
            Some(Slash {
                name,
                description,
                hint: field(&meta, "argument-hint").map(str::to_owned),
                kind: SlashKind::Skill,
                advertised: false,
            })
        })
        .collect()
}

/// JSON as people write it in a config file: with comments and a comma left before a closing bracket.
pub fn plain_json(text: &str) -> String {
    let (mut out, mut chars) = (String::with_capacity(text.len()), text.chars().peekable());
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                while chars.peek().is_some_and(|next| *next != '\n') {
                    chars.next();
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for next in chars.by_ref() {
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
            }
            _ => out.push(c),
        }
    }
    // A comma that nothing follows but a closing bracket.
    let bytes: Vec<char> = out.chars().collect();
    let mut cleaned = String::with_capacity(out.len());
    let mut in_string = false;
    for (at, c) in bytes.iter().enumerate() {
        if in_string {
            cleaned.push(*c);
            if *c == '\\' {
                continue;
            }
            if *c == '"' && bytes.get(at.wrapping_sub(1)) != Some(&'\\') {
                in_string = false;
            }
            continue;
        }
        if *c == '"' {
            in_string = true;
        }
        if *c == ',' && bytes[at + 1..].iter().find(|next| !next.is_whitespace()).is_some_and(|next| matches!(next, '}' | ']')) {
            continue;
        }
        cleaned.push(*c);
    }
    cleaned
}

fn read_servers(source: &Servers) -> Vec<Server> {
    match source {
        Servers::Json { path, key, opencode, prefix } => {
            let Some(text) = text_of(path) else { return Vec::new() };
            let Ok(root) = serde_json::from_str::<serde_json::Value>(&plain_json(&text)) else { return Vec::new() };
            let mut at = &root;
            for step in *key {
                let Some(next) = at.get(*step) else { return Vec::new() };
                at = next;
            }
            // A plugin's `.mcp.json` may wrap its servers in `mcpServers`, or be the map itself.
            let at = if key.is_empty() { at.get("mcpServers").unwrap_or(at) } else { at };
            let Some(map) = at.as_object() else { return Vec::new() };
            map.iter()
                .filter(|(_, entry)| entry.is_object())
                .map(|(name, entry)| {
                    let (detail, remote) = server_detail(entry, *opencode);
                    let name = match prefix {
                        Some(prefix) => format!("plugin:{prefix}:{name}"),
                        None => name.clone(),
                    };
                    Server { name, detail, remote }
                })
                .collect()
        }
        Servers::Toml { path, table } => {
            let Some(text) = text_of(path) else { return Vec::new() };
            let Ok(root) = text.parse::<toml::Table>() else { return Vec::new() };
            let Some(servers) = root.get(*table).and_then(toml::Value::as_table) else { return Vec::new() };
            servers
                .iter()
                .filter_map(|(name, entry)| {
                    let entry = entry.as_table()?;
                    let url = entry.get("url").and_then(toml::Value::as_str);
                    let command = entry.get("command").and_then(toml::Value::as_str).unwrap_or_default();
                    let args: Vec<&str> =
                        entry.get("args").and_then(toml::Value::as_array).into_iter().flatten().filter_map(toml::Value::as_str).collect();
                    let detail = url.map_or_else(|| join_command(command, &args), str::to_owned);
                    Some(Server { name: name.clone(), detail, remote: url.is_some() })
                })
                .collect()
        }
    }
}

fn join_command(command: &str, args: &[&str]) -> String {
    std::iter::once(command).chain(args.iter().copied()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// How an entry of a JSON list of servers is reached: a command, or an address.
fn server_detail(entry: &serde_json::Value, opencode: bool) -> (String, bool) {
    let text = |key: &str| entry.get(key).and_then(serde_json::Value::as_str);
    if let Some(url) = text("url").or_else(|| text("httpUrl")).or_else(|| text("serverUrl")) {
        return (url.to_owned(), true);
    }
    // OpenCode gives the whole command as a list; the others a program and its arguments.
    if opencode || entry.get("command").is_some_and(serde_json::Value::is_array) {
        let parts: Vec<&str> = entry
            .get("command")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(serde_json::Value::as_str)
            .collect();
        return (parts.join(" "), false);
    }
    let args: Vec<&str> =
        entry.get("args").and_then(serde_json::Value::as_array).into_iter().flatten().filter_map(serde_json::Value::as_str).collect();
    (join_command(text("command").unwrap_or_default(), &args), false)
}

/// What the typed text asks for: the commands that fit it, the best first. The typed text is the
/// start of a command's name, a word of it, or letters of it in order; one that fits better comes
/// before one that fits worse, and a harness's own before a file's among the same.
pub fn matching<'a>(typed: &str, commands: &'a [Slash]) -> Vec<&'a Slash> {
    let wanted = typed.trim_start_matches('/').trim().to_lowercase();
    let mut fits: Vec<(u8, &Slash)> = commands
        .iter()
        .filter_map(|command| {
            let name = command.name.to_lowercase();
            let rank = if wanted.is_empty() || name == wanted {
                0
            } else if name.starts_with(&wanted) {
                1
            } else if name.split([':', '/', '-', '_']).any(|word| word.starts_with(&wanted)) {
                2
            } else if name.contains(&wanted) {
                3
            } else if in_order(&wanted, &name) {
                4
            } else if command.description.to_lowercase().contains(&wanted) {
                5
            } else {
                return None;
            };
            Some((rank, command))
        })
        .collect();
    // With nothing typed there is no best fit: by name. Otherwise a shorter name fits the typed text more closely.
    let by_length = !wanted.is_empty();
    fits.sort_by_key(|(rank, command)| {
        (*rank, !command.advertised, if by_length { command.name.len() } else { 0 }, command.name.to_lowercase())
    });
    fits.into_iter().map(|(_, command)| command).collect()
}

/// Whether the letters of `small` are in `big`, in order, not next to one another.
fn in_order(small: &str, big: &str) -> bool {
    let mut rest = big.chars();
    small.chars().all(|letter| rest.any(|c| c == letter))
}

/// The commands to offer: those the running harness listed, and those its files say it has that it
/// didn't list. A file's command that the harness listed takes the harness's word for what it is
/// called and takes what only the files know, its kind, from the file.
pub fn merge(listed: &[Slash], found: &[Slash]) -> Vec<Slash> {
    let mut out: Vec<Slash> = listed
        .iter()
        .map(|command| {
            let known = found.iter().find(|other| other.name.eq_ignore_ascii_case(&command.name));
            Slash {
                kind: known.map_or(command.kind, |other| if command.kind == SlashKind::Mcp { SlashKind::Mcp } else { other.kind }),
                description: if command.description.is_empty() {
                    known.map(|other| other.description.clone()).unwrap_or_default()
                } else {
                    command.description.clone()
                },
                hint: command.hint.clone().or_else(|| known.and_then(|other| other.hint.clone())),
                ..command.clone()
            }
        })
        .collect();
    for command in found {
        if !out.iter().any(|other| other.name.eq_ignore_ascii_case(&command.name)) {
            out.push(command.clone());
        }
    }
    out.sort_by_key(|command| command.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of files for a test, removed with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ain-discover-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, relative: &str, text: &str) -> &Self {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
            self
        }

        fn env(&self) -> Env {
            Env { home: self.0.clone(), config: self.0.join(".config"), vars: HashMap::new() }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(discovery: &Discovery) -> Vec<(&str, SlashKind)> {
        discovery.commands.iter().map(|command| (command.name.as_str(), command.kind)).collect()
    }

    #[test]
    fn reads_front_matter_in_its_usual_forms() {
        let (meta, body) = front_matter("---\ndescription: \"Reviews a PR\"\nargument-hint: [pr number]\nname: x\n---\n# Body\nText");
        assert_eq!(field(&meta, "description"), Some("Reviews a PR"));
        assert_eq!(field(&meta, "argument-hint"), Some("[pr number]"));
        assert_eq!(body, "# Body\nText");
        let (meta, _) = front_matter("---\r\ndescription: >\r\n  Folded over\r\n  two lines\r\nother: 1\r\n---\r\nbody");
        assert_eq!(field(&meta, "description"), Some("Folded over two lines"));
        // A quoted value that goes on over the lines after it, with YAML's escapes in it.
        let (meta, _) = front_matter(
            "---\nname: x\ndescription: \"Plans it (+ notes,\n  more) \\u2194 and \\\"quotes\\\"\"\nuser-invocable: true\n---\n",
        );
        assert_eq!(field(&meta, "description"), Some("Plans it (+ notes, more) \u{2194} and \"quotes\""));
        assert_eq!(field(&meta, "user-invocable"), Some("true"));
        // No front matter, or one never closed: the whole file is the body.
        assert_eq!(front_matter("just text").1, "just text");
        assert!(front_matter("---\nunclosed: yes\n").0.is_empty());
    }

    #[test]
    fn finds_claude_codes_commands_skills_and_plugins_as_they_are_installed() {
        let home = Folder::new("claude");
        home.file(".claude/commands/deploy.md", "---\ndescription: Ships it\nargument-hint: [env]\n---\nbody")
            .file(".claude/commands/git/sync.md", "Pulls and pushes\n\nmore")
            .file(".claude/skills/pdf/SKILL.md", "---\nname: pdf\ndescription: Works with PDFs\n---\n")
            .file(".claude/skills/not-a-skill/README.md", "nothing")
            .file(".claude/plugins/cache/market/tools/1.0.0/.claude-plugin/plugin.json", r#"{"name": "tools"}"#)
            .file(".claude/plugins/cache/market/tools/1.0.0/commands/lint.md", "---\ndescription: Lints\n---\n")
            .file(".claude/plugins/cache/market/tools/1.0.0/skills/fmt/SKILL.md", "---\ndescription: Formats\n---\n");
        let found = discover("claude", &home.env());
        assert_eq!(
            names(&found),
            [
                ("deploy", SlashKind::Command),
                ("git:sync", SlashKind::Command),
                ("pdf", SlashKind::Skill),
                ("tools:fmt", SlashKind::Skill),
                ("tools:lint", SlashKind::Command)
            ]
        );
        let deploy = &found.commands[0];
        assert_eq!((deploy.description.as_str(), deploy.hint.as_deref(), deploy.advertised), ("Ships it", Some("[env]"), false));
        assert_eq!(found.commands[1].description, "Pulls and pushes", "the first line of a command that doesn't say what it does");
        // A skill installed after the first look is there at the next, with nothing restarted.
        home.file(".claude/skills/new-one/SKILL.md", "---\ndescription: Brand new\n---\n");
        assert!(discover("claude", &home.env()).commands.iter().any(|c| c.name == "new-one"));
    }

    #[test]
    fn reads_only_the_plugins_claude_code_has_installed_and_turned_on() {
        let home = Folder::new("plugins");
        let root = |name: &str| home.0.join(format!(".claude/plugins/cache/market/{name}/1.0.0"));
        for name in ["on", "off", "stale"] {
            home.file(
                &format!(".claude/plugins/cache/market/{name}/1.0.0/.claude-plugin/plugin.json"),
                &format!(r#"{{"name": "{name}"}}"#),
            )
            .file(&format!(".claude/plugins/cache/market/{name}/1.0.0/commands/{name}-cmd.md"), "---\ndescription: x\n---\n")
            .file(
                &format!(".claude/plugins/cache/market/{name}/1.0.0/.mcp.json"),
                &format!(r#"{{"mcpServers": {{"srv": {{"command": "{name}-mcp"}}}}}}"#),
            );
        }
        let installed = format!(
            r#"{{"version": 2, "plugins": {{"on@market": [{{"installPath": {:?}}}], "off@market": [{{"installPath": {:?}}}]}}}}"#,
            root("on").to_string_lossy(),
            root("off").to_string_lossy()
        );
        home.file(".claude/plugins/installed_plugins.json", &installed)
            .file(".claude/settings.json", r#"{"enabledPlugins": {"on@market": true, "off@market": false}}"#);
        let found = discover("claude", &home.env());
        assert_eq!(names(&found), [("on:on-cmd", SlashKind::Command)], "not the one turned off, nor the one never installed");
        assert_eq!(found.servers, [Server { name: "plugin:on:srv".into(), detail: "on-mcp".into(), remote: false }]);
    }

    #[test]
    fn finds_codex_prompts_and_servers_and_opencode_commands_and_servers() {
        let home = Folder::new("others");
        home.file(".codex/prompts/review.md", "---\ndescription: Reviews\n---\n")
            .file(
                ".codex/config.toml",
                "model = \"x\"\n[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs-mcp\"]\n[mcp_servers.web]\nurl = \"https://example.test/mcp\"\n",
            )
            .file(".config/opencode/command/test/unit.md", "---\ndescription: Runs unit tests\n---\n")
            .file(
                ".config/opencode/opencode.jsonc",
                "{\n // servers\n \"mcp\": {\n  \"fs\": {\"type\": \"local\", \"command\": [\"npx\", \"fs-mcp\"],},\n  \"api\": {\"type\": \"remote\", \"url\": \"https://api.test/mcp\"},\n },\n}",
            );
        let codex = discover("codex", &home.env());
        assert_eq!(names(&codex), [("review", SlashKind::Command)]);
        assert_eq!(
            codex.servers,
            [
                Server { name: "docs".into(), detail: "npx -y docs-mcp".into(), remote: false },
                Server { name: "web".into(), detail: "https://example.test/mcp".into(), remote: true }
            ]
        );
        let opencode = discover("opencode", &home.env());
        assert_eq!(names(&opencode), [("test/unit", SlashKind::Command)]);
        assert_eq!(
            opencode.servers,
            [
                Server { name: "api".into(), detail: "https://api.test/mcp".into(), remote: true },
                Server { name: "fs".into(), detail: "npx fs-mcp".into(), remote: false }
            ]
        );
    }

    #[test]
    fn reads_gemini_commands_and_the_skills_every_agent_shares() {
        let home = Folder::new("gemini");
        home.file(".gemini/commands/git/commit.toml", "description = \"Commits\"\nprompt = \"Write a commit\"\n")
            .file(".agents/skills/shared/SKILL.md", "---\ndescription: Everyone's\n---\n")
            .file(".gemini/settings.json", r#"{"mcpServers": {"a": {"command": "a-mcp", "args": ["--x"]}}}"#);
        let found = discover("gemini", &home.env());
        assert_eq!(names(&found), [("git:commit", SlashKind::Command), ("shared", SlashKind::Skill)]);
        assert_eq!(found.servers[0].detail, "a-mcp --x");
        // A harness this version doesn't know gets the shared skills, and nothing else.
        assert_eq!(names(&discover("newcomer", &home.env())), [("shared", SlashKind::Skill)]);
    }

    #[test]
    fn follows_the_variables_that_move_a_harness_folder_and_survives_what_is_not_there() {
        let home = Folder::new("moved");
        home.file("elsewhere/commands/here.md", "---\ndescription: Found\n---\n");
        let mut env = home.env();
        assert!(discover("claude", &env).commands.is_empty(), "no folder, nothing found, no error");
        env.vars.insert("CLAUDE_CONFIG_DIR".into(), home.0.join("elsewhere").to_string_lossy().into_owned());
        assert_eq!(names(&discover("claude", &env)), [("here", SlashKind::Command)]);
    }

    #[test]
    fn puts_what_fits_the_typed_text_best_first() {
        let command = |name: &str, advertised| Slash {
            name: name.into(),
            description: format!("{name} does it"),
            hint: None,
            kind: SlashKind::Command,
            advertised,
        };
        let all = [
            command("review", true),
            command("security-review", true),
            command("init", true),
            command("pr-comments", false),
            command("rv", false),
        ];
        let fit = |typed: &str| matching(typed, &all).iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
        assert_eq!(
            fit("/"),
            ["init", "review", "security-review", "pr-comments", "rv"],
            "nothing typed: all by name, the listed ones first"
        );
        assert_eq!(fit("/rev"), ["review", "security-review"], "the start of the name, then a word of it");
        assert_eq!(fit("/com"), ["pr-comments"]);
        assert_eq!(fit("/rvw"), ["review", "security-review"], "letters of the name, in order");
        assert!(fit("/zzz").is_empty());
    }

    #[test]
    fn offers_what_the_harness_lists_and_what_only_its_files_know() {
        let listed = vec![
            Slash { name: "review".into(), description: String::new(), hint: None, kind: SlashKind::Command, advertised: true },
            Slash { name: "mcp__git__log".into(), description: "Log".into(), hint: None, kind: SlashKind::Mcp, advertised: true },
        ];
        let found = vec![
            Slash {
                name: "REVIEW".into(),
                description: "Reviews code".into(),
                hint: Some("[pr]".into()),
                kind: SlashKind::Skill,
                advertised: false,
            },
            Slash { name: "old-skill".into(), description: "Only a file".into(), hint: None, kind: SlashKind::Skill, advertised: false },
        ];
        let all = merge(&listed, &found);
        assert_eq!(
            all.iter().map(|c| (c.name.as_str(), c.kind, c.advertised)).collect::<Vec<_>>(),
            [("mcp__git__log", SlashKind::Mcp, true), ("old-skill", SlashKind::Skill, false), ("review", SlashKind::Skill, true),]
        );
        let review = all.iter().find(|c| c.name == "review").unwrap();
        assert_eq!(
            (review.description.as_str(), review.hint.as_deref()),
            ("Reviews code", Some("[pr]")),
            "what the harness left out, from the file"
        );
    }

    #[test]
    #[ignore = "reads this computer's harness folders"]
    fn smoke_reads_this_machine() {
        for harness in ["claude", "codex", "opencode", "gemini"] {
            let found = discover(harness, &Env::system());
            let skills = found.commands.iter().filter(|command| command.kind == SlashKind::Skill).count();
            eprintln!("{harness}: {} commands, {skills} skills, {} servers", found.commands.len() - skills, found.servers.len());
        }
    }
}
