//! The conversation as the page draws it, folded from the agent's `session/update`s. Pure.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::{ContentBlock, PlanEntryStatus, SessionUpdate, ToolCallStatus, ToolKind};

use super::model::{Entry, Slash, SlashKind, Step, ToolStatus};

/// What is known of a tool call, for its permission request, which may name it only by id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tool {
    pub title: String,
    pub name: Option<String>,
    pub kind: ToolKind,
}

impl Tool {
    /// Its name and title, the words the policy reads.
    pub fn label(&self) -> String {
        self.name.as_deref().map_or_else(|| self.title.clone(), |n| format!("{n} {}", self.title))
    }
}

#[derive(Debug, Default)]
pub struct Transcript {
    entries: Vec<Entry>,
    /// The commands the harness last listed: they outlive the conversation.
    commands: Vec<Slash>,
    /// Tool calls by id: where their entry is, and what they are.
    tools: HashMap<String, (usize, Tool)>,
}

impl Transcript {
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn tool(&self, id: &str) -> Option<&Tool> {
        self.tools.get(id).map(|(_, t)| t)
    }

    /// Forgets the conversation; the commands the harness listed stay, for the next one.
    pub fn clear(&mut self) {
        *self = Self { commands: std::mem::take(&mut self.commands), ..Self::default() };
    }

    /// Takes `entries` as the conversation, as it was kept. A tool call that was still going when it
    /// was kept is not going now.
    pub fn restore(&mut self, entries: Vec<Entry>) {
        self.clear();
        for mut entry in entries {
            if let Entry::Tool { id, title, status } = &mut entry {
                if matches!(status, ToolStatus::Pending | ToolStatus::Running) {
                    *status = ToolStatus::Failed;
                }
                let tool = Tool { title: title.clone(), ..Tool::default() };
                self.tools.insert(id.clone(), (self.entries.len(), tool));
            }
            self.entries.push(entry);
        }
    }

    /// Says something in the conversation that is not the agent's.
    pub fn note(&mut self, text: &str) {
        self.entries.push(Entry::Note { text: text.to_owned() });
    }

    /// A signature of what the conversation holds: how many entries, and how much text in all. It
    /// changes when an entry is added or one grows as the agent writes it.
    pub fn size(&self) -> (usize, usize) {
        let text = self
            .entries
            .iter()
            .map(|entry| match entry {
                Entry::User { text } | Entry::Agent { text } | Entry::Note { text } => text.len(),
                Entry::Tool { title, status, .. } => title.len() + *status as usize,
                Entry::Plan { steps } => steps.iter().map(|step| step.text.len() + usize::from(step.done)).sum(),
            })
            .sum();
        (self.entries.len(), text)
    }

    pub fn commands(&self) -> &[Slash] {
        &self.commands
    }

    /// Forgets the commands: another harness is about to list its own.
    pub fn forget_commands(&mut self) {
        self.commands.clear();
    }

    pub fn user(&mut self, text: &str) {
        self.entries.push(Entry::User { text: text.to_owned() });
    }

    /// Folds one update in; false when it changed nothing the page draws.
    pub fn apply(&mut self, update: &SessionUpdate) -> bool {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                let ContentBlock::Text(text) = &chunk.content else {
                    return false;
                };
                match self.entries.last_mut() {
                    Some(Entry::Agent { text: so_far }) => so_far.push_str(&text.text),
                    _ => self.entries.push(Entry::Agent { text: text.text.clone() }),
                }
                true
            }
            SessionUpdate::ToolCall(call) => {
                let id = call.tool_call_id.to_string();
                let tool = Tool { title: call.title.clone(), name: call.name.clone(), kind: call.kind };
                let entry = Entry::Tool { id: id.clone(), title: call.title.clone(), status: status(call.status) };
                match self.tools.get_mut(&id) {
                    Some((at, known)) => {
                        self.entries[*at] = entry;
                        *known = tool;
                    }
                    None => {
                        self.tools.insert(id, (self.entries.len(), tool));
                        self.entries.push(entry);
                    }
                }
                true
            }
            SessionUpdate::ToolCallUpdate(update) => {
                let id = update.tool_call_id.to_string();
                let f = &update.fields;
                let (at, tool) = self.tools.entry(id.clone()).or_insert_with(|| {
                    self.entries.push(Entry::Tool { id: id.clone(), title: String::new(), status: ToolStatus::Pending });
                    (self.entries.len() - 1, Tool::default())
                });
                if let Some(title) = &f.title {
                    tool.title.clone_from(title);
                }
                if f.name.is_some() {
                    tool.name.clone_from(&f.name);
                }
                if let Some(kind) = f.kind {
                    tool.kind = kind;
                }
                if let Entry::Tool { title, status: s, .. } = &mut self.entries[*at] {
                    title.clone_from(&tool.title);
                    if let Some(next) = f.status {
                        *s = status(next);
                    }
                }
                true
            }
            SessionUpdate::Plan(plan) => {
                let steps =
                    plan.entries.iter().map(|e| Step { text: e.content.clone(), done: e.status == PlanEntryStatus::Completed }).collect();
                match self.entries.iter_mut().rev().find(|e| matches!(e, Entry::Plan { .. })) {
                    Some(Entry::Plan { steps: old }) => *old = steps,
                    _ => self.entries.push(Entry::Plan { steps }),
                }
                true
            }
            SessionUpdate::AvailableCommandsUpdate(listed) => {
                // The whole list, each time: what is missing from it is gone.
                let next: Vec<Slash> = listed.available_commands.iter().map(slash_of).collect();
                std::mem::replace(&mut self.commands, next) != self.commands
            }
            _ => false,
        }
    }

    /// Learns of a tool call from a permission request, which may be its first mention.
    pub fn learn(&mut self, update: &agent_client_protocol::v1::schema::ToolCallUpdate) -> Tool {
        self.apply(&SessionUpdate::ToolCallUpdate(update.clone()));
        self.tool(&update.tool_call_id.to_string()).cloned().unwrap_or_default()
    }
}

/// How a command the harness lists reads: without the slash it may be given, and for an MCP
/// server's prompt by its name.
fn slash_of(command: &agent_client_protocol::v1::schema::AvailableCommand) -> Slash {
    let name = command.name.trim().trim_start_matches('/').to_owned();
    let kind = if name.starts_with("mcp__") { SlashKind::Mcp } else { SlashKind::Command };
    let hint = command.input.as_ref().map(|input| match input {
        agent_client_protocol::v1::schema::AvailableCommandInput::Unstructured(input) => input.hint.clone(),
        // An input of a kind this version doesn't know: the command still takes something.
        _ => "…".to_owned(),
    });
    Slash { name, description: command.description.trim().to_owned(), hint: hint.filter(|hint| !hint.is_empty()), kind, advertised: true }
}

fn status(s: ToolCallStatus) -> ToolStatus {
    match s {
        ToolCallStatus::InProgress => ToolStatus::Running,
        ToolCallStatus::Completed => ToolStatus::Done,
        ToolCallStatus::Failed => ToolStatus::Failed,
        _ => ToolStatus::Pending,
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema::{
        ContentChunk, Plan, PlanEntry, PlanEntryPriority, TextContent, ToolCall, ToolCallUpdate, ToolCallUpdateFields,
    };

    use super::*;

    fn chunk(text: &str) -> SessionUpdate {
        SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::Text(TextContent::new(text))))
    }

    #[test]
    fn joins_the_agents_chunks_until_something_else_comes() {
        let mut t = Transcript::default();
        t.user("add lunch tomorrow");
        assert!(t.apply(&chunk("Sure, ")));
        assert!(t.apply(&chunk("adding it.")));
        t.apply(&SessionUpdate::ToolCall(ToolCall::new("c1", "Create event").kind(ToolKind::Edit)));
        t.apply(&chunk("Done."));
        assert_eq!(
            t.entries(),
            [
                Entry::User { text: "add lunch tomorrow".into() },
                Entry::Agent { text: "Sure, adding it.".into() },
                Entry::Tool { id: "c1".into(), title: "Create event".into(), status: ToolStatus::Pending },
                Entry::Agent { text: "Done.".into() },
            ]
        );
    }

    #[test]
    fn updates_a_tool_call_in_place() {
        let mut t = Transcript::default();
        t.apply(&SessionUpdate::ToolCall(ToolCall::new("c1", "Create event").kind(ToolKind::Edit).name("create_event".to_owned())));
        t.apply(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new("c1", ToolCallUpdateFields::new().status(ToolCallStatus::Completed))));
        assert_eq!(t.entries(), [Entry::Tool { id: "c1".into(), title: "Create event".into(), status: ToolStatus::Done }]);
        let tool = t.tool("c1").unwrap();
        assert_eq!((tool.kind, tool.label()), (ToolKind::Edit, "create_event Create event".to_owned()));
    }

    #[test]
    fn learns_tools_first_named_by_a_permission_request() {
        let mut t = Transcript::default();
        let tool = t.learn(&ToolCallUpdate::new("c9", ToolCallUpdateFields::new().title("Send email".to_owned()).kind(ToolKind::Other)));
        assert_eq!((tool.title.as_str(), tool.kind), ("Send email", ToolKind::Other));
        assert_eq!(t.entries().len(), 1);
    }

    #[test]
    fn keeps_one_plan_up_to_date() {
        let mut t = Transcript::default();
        let plan = |done| {
            let status = if done { PlanEntryStatus::Completed } else { PlanEntryStatus::Pending };
            SessionUpdate::Plan(Plan::new(vec![PlanEntry::new("Find a slot", PlanEntryPriority::High, status)]))
        };
        t.apply(&plan(false));
        t.apply(&plan(true));
        assert_eq!(t.entries(), [Entry::Plan { steps: vec![Step { text: "Find a slot".into(), done: true }] }]);
    }

    #[test]
    fn ignores_what_it_does_not_draw() {
        let mut t = Transcript::default();
        assert!(!t.apply(&SessionUpdate::AgentThoughtChunk(ContentChunk::new(ContentBlock::Text(TextContent::new("hmm"))))));
        t.clear();
        assert!(t.entries().is_empty());
    }

    fn listed(names: &[&str]) -> SessionUpdate {
        use agent_client_protocol::v1::schema::{AvailableCommand, AvailableCommandsUpdate};
        SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(
            names.iter().map(|name| AvailableCommand::new(*name, format!("does {name}"))).collect::<Vec<_>>(),
        ))
    }

    #[test]
    fn keeps_the_commands_the_harness_lists_whole_each_time_and_past_the_conversation() {
        let mut t = Transcript::default();
        assert!(t.apply(&listed(&["/review", "init"])));
        assert_eq!(
            t.commands().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["review", "init"],
            "the slash is not part of the name"
        );
        assert!(t.commands().iter().all(|c| c.advertised));
        assert!(!t.apply(&listed(&["/review", "init"])), "the same list is nothing new");
        // A skill installed: the list has it, and one that went is gone.
        assert!(t.apply(&listed(&["review", "my-skill"])));
        assert_eq!(t.commands().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["review", "my-skill"]);
        t.user("hi");
        t.clear();
        assert!(t.entries().is_empty() && t.commands().len() == 2, "a new conversation starts with the commands known");
        t.forget_commands();
        assert!(t.commands().is_empty());
    }

    #[test]
    fn says_what_a_command_takes_and_which_come_from_an_mcp_server() {
        use agent_client_protocol::v1::schema::{
            AvailableCommand, AvailableCommandInput, AvailableCommandsUpdate, UnstructuredCommandInput,
        };
        let with_hint = AvailableCommand::new("compact", "Shrinks the conversation")
            .input(AvailableCommandInput::Unstructured(UnstructuredCommandInput::new("[what to keep]")));
        let mut t = Transcript::default();
        t.apply(&SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(vec![
            with_hint,
            AvailableCommand::new("mcp__github__create_issue", "Opens an issue"),
        ])));
        let (compact, mcp) = (&t.commands()[0], &t.commands()[1]);
        assert_eq!((compact.hint.as_deref(), compact.kind), (Some("[what to keep]"), SlashKind::Command));
        assert_eq!((mcp.hint.as_deref(), mcp.kind), (None, SlashKind::Mcp));
    }

    #[test]
    fn takes_a_kept_conversation_back_with_its_tool_calls_knowable_and_none_still_going() {
        let mut t = Transcript::default();
        t.restore(vec![
            Entry::User { text: "go".into() },
            Entry::Tool { id: "a".into(), title: "ls".into(), status: ToolStatus::Done },
            Entry::Tool { id: "b".into(), title: "build".into(), status: ToolStatus::Running },
            Entry::Agent { text: "ok".into() },
        ]);
        assert_eq!(t.entries().len(), 4);
        assert!(matches!(&t.entries()[2], Entry::Tool { status: ToolStatus::Failed, .. }), "it was cut off with the app");
        assert_eq!(t.tool("a").map(|tool| tool.title.as_str()), Some("ls"));
        // What the agent says next goes on after it, and a tool call it reports again is updated in place.
        t.apply(&chunk(" more"));
        assert!(matches!(t.entries().last(), Some(Entry::Agent { text }) if text == "ok more"));
        t.note("started over");
        assert!(matches!(t.entries().last(), Some(Entry::Note { .. })));
        assert_ne!(t.size(), Transcript::default().size());
    }
}
