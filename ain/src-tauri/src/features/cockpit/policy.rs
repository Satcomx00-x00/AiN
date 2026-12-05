//! Which tool calls run on their own and which wait for a yes, and what kind of yes (ADR-0002 §4).
//! Pure: no state, no I/O.

use agent_client_protocol::v1::schema::ToolKind;

use super::model::Confirm;

/// Tool names that send, delete or pay, matched as words in a tool's name or title, whatever the
/// case; with the shell's delete commands, since a terminal call's title is its command line.
/// Settings can replace them.
pub const KEYWORDS: &[&str] = &[
    "send", "delete", "remove", "trash", "pay", "purchase", "transfer", "publish", "post", "share", "drop", "destroy", "rm", "rmdir",
    "del", "erase", "unlink",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Allow,
    Ask(Confirm),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    /// Lets reading, searching, thinking and fetching run without asking.
    pub auto_read: bool,
    /// Lowercase words that make a tool call click-only.
    pub keywords: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self { auto_read: true, keywords: KEYWORDS.iter().map(|k| (*k).to_owned()).collect() }
    }
}

impl Policy {
    pub fn new(auto_read: bool, keywords: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let keywords = keywords.into_iter().map(|k| k.as_ref().trim().to_lowercase()).filter(|k| !k.is_empty()).collect();
        Self { auto_read, keywords }
    }

    /// What a tool call of `kind`, called `name` (its tool name and title), needs before it runs.
    pub fn gate(&self, kind: ToolKind, name: &str) -> Gate {
        if self.destructive(name) {
            return Gate::Ask(Confirm::Click);
        }
        match kind {
            ToolKind::Read | ToolKind::Search | ToolKind::Think | ToolKind::Fetch if self.auto_read => Gate::Allow,
            ToolKind::Read | ToolKind::Search | ToolKind::Think | ToolKind::Fetch => Gate::Ask(Confirm::VoiceOrClick),
            ToolKind::Edit | ToolKind::Move | ToolKind::Execute | ToolKind::SwitchMode => Gate::Ask(Confirm::VoiceOrClick),
            _ => Gate::Ask(Confirm::Click),
        }
    }

    fn destructive(&self, name: &str) -> bool {
        words(name).any(|w| self.keywords.contains(&w))
    }
}

/// The lowercase words of a tool name or title: `gmail_send_message`, `sendEmail` and
/// "Send an email" all hold "send".
fn words(name: &str) -> impl Iterator<Item = String> + '_ {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if !c.is_alphanumeric() {
            out.extend((!word.is_empty()).then(|| std::mem::take(&mut word)));
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower {
            out.push(std::mem::take(&mut word));
        }
        prev_lower = c.is_lowercase();
        word.extend(c.to_lowercase());
    }
    out.extend((!word.is_empty()).then_some(word));
    out.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_run_alone_unless_told_otherwise() {
        let policy = Policy::default();
        for kind in [ToolKind::Read, ToolKind::Search, ToolKind::Think, ToolKind::Fetch] {
            assert_eq!(policy.gate(kind, "list_events"), Gate::Allow);
        }
        assert_eq!(Policy::new(false, KEYWORDS).gate(ToolKind::Read, "list_events"), Gate::Ask(Confirm::VoiceOrClick));
    }

    #[test]
    fn changes_take_a_spoken_yes() {
        let policy = Policy::default();
        for kind in [ToolKind::Edit, ToolKind::Move, ToolKind::Execute, ToolKind::SwitchMode] {
            assert_eq!(policy.gate(kind, "create_event"), Gate::Ask(Confirm::VoiceOrClick));
        }
    }

    #[test]
    fn deletes_unknown_tools_and_keywords_take_a_click() {
        let policy = Policy::default();
        assert_eq!(policy.gate(ToolKind::Delete, "events"), Gate::Ask(Confirm::Click));
        assert_eq!(policy.gate(ToolKind::Other, "create_event"), Gate::Ask(Confirm::Click));
        for name in ["gmail_send_message", "sendEmail", "Send an email", "mcp__drive__trash_file", "rm hello.txt", "Remove-Item a.txt"] {
            assert_eq!(policy.gate(ToolKind::Edit, name), Gate::Ask(Confirm::Click), "{name}");
            assert_eq!(policy.gate(ToolKind::Read, name), Gate::Ask(Confirm::Click), "{name}");
        }
    }

    #[test]
    fn keywords_match_whole_words_only() {
        let policy = Policy::default();
        assert_eq!(policy.gate(ToolKind::Edit, "resend_settings_sender"), Gate::Ask(Confirm::VoiceOrClick));
        assert_eq!(policy.gate(ToolKind::Read, "postgres_query"), Gate::Allow);
    }

    #[test]
    fn settings_replace_the_keywords() {
        let policy = Policy::new(true, [" Archive ", ""]);
        assert_eq!(policy.keywords, ["archive"]);
        assert_eq!(policy.gate(ToolKind::Edit, "archive_thread"), Gate::Ask(Confirm::Click));
        assert_eq!(policy.gate(ToolKind::Edit, "send_message"), Gate::Ask(Confirm::VoiceOrClick));
    }

    #[test]
    fn splits_names_into_words() {
        assert_eq!(words("gmail_sendMessage v2").collect::<Vec<_>>(), ["gmail", "send", "message", "v2"]);
        assert_eq!(words("").count(), 0);
    }
}
