//! The MCP servers the cockpit hands every harness (ADR-0002 §2): AiN keeps one list, in Settings,
//! and passes it in `session/new.mcpServers`, on top of the harness's own. AiN doesn't speak MCP
//! itself. Tokens stay in the system's credential store and are read only to start a session.
//! Pure but for the lookup it's given.

use agent_client_protocol::v1::schema::{EnvVariable, HttpHeader, McpServer, McpServerHttp, McpServerStdio};
use serde::Deserialize;

/// One server, as Settings saves it (a JSON list in the `mcp` option).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    /// How the harness names it, and its tools (`mcp__calendar__…`): lowercase, digits and `-`.
    pub name: String,
    /// A command line for a local server, or an `http(s)://` URL for a remote one.
    pub target: String,
    /// `NAME=value`: environment variables for a command, headers for a URL.
    #[serde(default)]
    pub vars: Vec<String>,
    /// Names of variables whose values are in the credential store (`secret_key`).
    #[serde(default)]
    pub secrets: Vec<String>,
    #[serde(default = "on")]
    pub on: bool,
}

const fn on() -> bool {
    true
}

/// The servers saved in `raw`; none when it's empty.
pub fn read(raw: &str) -> Result<Vec<Spec>, String> {
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(raw).map_err(|e| format!("The MCP server list in Settings can't be read: {e}"))
}

/// Where a server's secret variable is kept, under the cockpit's name in the credential store.
pub fn secret_key(server: &str, var: &str) -> String {
    format!("mcp-{server}-{var}")
}

/// A server's name: what a harness accepts in tool names, and short.
pub fn valid_name(name: &str) -> bool {
    (1..=24).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// An environment variable's or a header's name.
pub fn valid_var(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Reads a secret, `Ok(None)` when none is saved.
pub type Lookup<'a> = &'a dyn Fn(&str) -> Result<Option<String>, String>;

/// The servers switched on, ready for `session/new`, with their secrets read through `lookup`.
pub fn servers(specs: &[Spec], lookup: Lookup<'_>) -> Result<Vec<McpServer>, String> {
    specs.iter().filter(|s| s.on).map(|s| resolve(s, lookup)).collect()
}

/// Why the harness can't take `servers`: an HTTP one when it only speaks to local ones.
pub fn unsupported(servers: &[McpServer], http: bool) -> Option<String> {
    servers.iter().find_map(|s| match s {
        McpServer::Http(h) if !http => Some(format!(
            "This harness can't reach MCP servers by URL: switch off “{}” in Settings → Cockpit, or pick another harness",
            h.name
        )),
        _ => None,
    })
}

fn resolve(spec: &Spec, lookup: Lookup<'_>) -> Result<McpServer, String> {
    let name = &spec.name;
    if !valid_name(name) {
        return Err(format!("MCP server “{name}”: a name is lowercase letters, digits and -"));
    }
    let mut vars = Vec::new();
    for line in &spec.vars {
        let (var, value) = line.split_once('=').ok_or_else(|| format!("MCP server “{name}”: “{line}” isn't NAME=value"))?;
        vars.push((checked(name, var.trim())?, value.trim().to_owned()));
    }
    for var in &spec.secrets {
        let var = checked(name, var.trim())?;
        let value = lookup(&secret_key(name, &var))
            .map_err(|e| format!("MCP server “{name}”: {e}"))?
            .ok_or_else(|| format!("MCP server “{name}” needs its {var}: set it in Settings → Cockpit"))?;
        vars.push((var, value));
    }
    let target = spec.target.trim();
    if target.starts_with("http://") || target.starts_with("https://") {
        let headers = vars.into_iter().map(|(n, v)| HttpHeader::new(n, v)).collect();
        return Ok(McpServer::Http(McpServerHttp::new(name.clone(), target).headers(headers)));
    }
    let mut words = words(target).map_err(|e| format!("MCP server “{name}”: {e}"))?.into_iter();
    let command = words.next().ok_or_else(|| format!("MCP server “{name}” needs a command or a URL"))?;
    let env = vars.into_iter().map(|(n, v)| EnvVariable::new(n, v)).collect();
    Ok(McpServer::Stdio(McpServerStdio::new(name.clone(), command).args(words.collect()).env(env)))
}

fn checked(server: &str, var: &str) -> Result<String, String> {
    if valid_var(var) { Ok(var.to_owned()) } else { Err(format!("MCP server “{server}”: “{var}” isn't a variable name")) }
}

/// A command line's words: split on spaces, except inside double quotes, which are dropped.
/// Backslashes are kept as they are, for Windows paths.
fn words(line: &str) -> Result<Vec<String>, String> {
    let (mut out, mut word, mut quoted, mut started) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => (quoted, started) = (!quoted, true),
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if quoted {
        return Err("a quote isn't closed".into());
    }
    if started {
        out.push(word);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str, target: &str) -> Spec {
        Spec { name: name.into(), target: target.into(), vars: Vec::new(), secrets: Vec::new(), on: true }
    }

    fn no_secrets(_: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    #[test]
    fn reads_the_saved_list() {
        assert_eq!(read(" ").unwrap(), []);
        let raw = r#"[{"name":"calendar","target":"npx -y cal","vars":["TZ=Europe/Paris"],"secrets":["TOKEN"]},{"name":"x","target":"y","on":false}]"#;
        let specs = read(raw).unwrap();
        assert_eq!(specs[0].vars, ["TZ=Europe/Paris"]);
        assert!(specs[0].on && !specs[1].on);
        assert!(read("{").unwrap_err().contains("can't be read"));
    }

    #[test]
    fn a_command_runs_with_its_environment_and_its_secrets() {
        let calendar = Spec {
            vars: vec!["TZ = Europe/Paris".into()],
            secrets: vec!["TOKEN".into()],
            ..spec("calendar", "npx -y @cocal/google-calendar-mcp")
        };
        let lookup = |key: &str| Ok((key == "mcp-calendar-TOKEN").then(|| "s3cret".to_owned()));
        let servers = servers(&[calendar, Spec { on: false, ..spec("off", "x") }], &lookup).unwrap();
        let expected = McpServerStdio::new("calendar", "npx")
            .args(vec!["-y".into(), "@cocal/google-calendar-mcp".into()])
            .env(vec![EnvVariable::new("TZ", "Europe/Paris"), EnvVariable::new("TOKEN", "s3cret")]);
        assert_eq!(servers, [McpServer::Stdio(expected)]);
    }

    #[test]
    fn a_url_gets_its_variables_as_headers() {
        let remote = Spec { secrets: vec!["Authorization".into()], ..spec("notes", " https://mcp.example.com/sse ") };
        let lookup = |_: &str| Ok(Some("Bearer t".to_owned()));
        let servers = servers(&[remote], &lookup).unwrap();
        let expected =
            McpServerHttp::new("notes", "https://mcp.example.com/sse").headers(vec![HttpHeader::new("Authorization", "Bearer t")]);
        assert_eq!(servers, [McpServer::Http(expected.clone())]);
        assert_eq!(unsupported(&servers, true), None);
        assert!(unsupported(&servers, false).unwrap().contains("“notes”"));
        assert_eq!(unsupported(&[McpServer::Stdio(McpServerStdio::new("a", "b"))], false), None);
    }

    #[test]
    fn says_what_is_missing_or_wrong() {
        let err = |s: Spec| servers(&[s], &no_secrets).unwrap_err();
        assert!(err(Spec { secrets: vec!["TOKEN".into()], ..spec("cal", "x") }).contains("needs its TOKEN"));
        assert!(err(spec("Cal", "x")).contains("lowercase"));
        assert!(err(spec("cal", " ")).contains("needs a command"));
        assert!(err(spec("cal", "\"x")).contains("quote"));
        assert!(err(Spec { vars: vec!["TZ".into()], ..spec("cal", "x") }).contains("NAME=value"));
        assert!(err(Spec { vars: vec!["A B=1".into()], ..spec("cal", "x") }).contains("variable name"));
        assert!(err(Spec { secrets: vec!["".into()], ..spec("cal", "x") }).contains("variable name"));
        let failing = |_: &str| Err("locked".to_owned());
        assert_eq!(servers(&[Spec { secrets: vec!["T".into()], ..spec("cal", "x") }], &failing).unwrap_err(), "MCP server “cal”: locked");
    }

    #[test]
    fn splits_a_command_line_on_spaces_outside_quotes() {
        assert_eq!(words(r#"cmd /c npx  -y "C:\My Files\mcp.js" """#).unwrap(), ["cmd", "/c", "npx", "-y", r"C:\My Files\mcp.js", ""]);
        assert_eq!(words("  ").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn names_secrets_and_checks_names() {
        assert_eq!(secret_key("calendar", "TOKEN"), "mcp-calendar-TOKEN");
        assert!(valid_name("google-calendar") && !valid_name("") && !valid_name("a_b") && !valid_name(&"a".repeat(25)));
        assert!(valid_var("X-Api-Key") && valid_var("GOOGLE_TOKEN") && !valid_var("A B") && !valid_var(""));
    }
}
