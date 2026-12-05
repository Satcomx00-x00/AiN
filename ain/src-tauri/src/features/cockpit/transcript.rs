//! The conversation as the page draws it, folded from the agent's `session/update`s. Pure.

use std::collections::HashMap;

use agent_client_protocol::v1::schema::{ContentBlock, PlanEntryStatus, SessionUpdate, ToolCallStatus, ToolKind};

use super::model::{Entry, Step, ToolStatus};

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

    pub fn clear(&mut self) {
        *self = Self::default();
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
            _ => false,
        }
    }

    /// Learns of a tool call from a permission request, which may be its first mention.
    pub fn learn(&mut self, update: &agent_client_protocol::v1::schema::ToolCallUpdate) -> Tool {
        self.apply(&SessionUpdate::ToolCallUpdate(update.clone()));
        self.tool(&update.tool_call_id.to_string()).cloned().unwrap_or_default()
    }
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
}
