//! Answering a coding agent's permission prompts and questions from the island.
//!
//! The agent runs `sundive hook <agent>` when it is blocked. That process asks the running
//! app, waits, and prints the answer back in the form the agent's hooks expect. Saying nothing
//! always means "no decision": the agent then asks in its own window as it normally would.
//!
//! An answer can only come from a click or key press on the island. No command on the local
//! channel grants one, so a program cannot approve its own request.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The app lets go a little before the agent's own ten-minute hook limit.
const HOLD: Duration = Duration::from_secs(570);
/// Requests beyond this go straight back to the agent.
const MOST: usize = 8;
/// Longer input is cut here; the island then says it cannot show all of it.
const DETAIL_CHARS: usize = 4000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Question {
    pub question: String,
    #[serde(default)]
    pub header: String,
    pub options: Vec<Choice>,
    #[serde(default, rename = "multiSelect")]
    pub multi: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Kind {
    Permission {
        title: String,
        detail: String,
        /// Whether all of `detail` has to be on screen before Allow is offered.
        whole: bool,
        /// `detail` was already cut before it got here.
        cut: bool,
    },
    Question {
        questions: Vec<Question>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub agent: String,
    pub session: String,
    pub project: String,
    /// Tool and input, so the same call running later can clear the card.
    pub key: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "answer", content = "values", rename_all = "snake_case")]
pub enum Answer {
    Allow,
    Deny,
    /// One entry per question, in order.
    Answers(Vec<String>),
    /// Answer in the agent's own window.
    Elsewhere,
}

/// A request the island is showing.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub id: u64,
    pub request: Request,
}

#[derive(Default)]
pub struct Queue {
    items: Vec<(Arc<Pending>, Sender<String>, Instant)>,
}

fn line(answer: &Answer) -> String {
    serde_json::to_string(answer).unwrap_or_default()
}

impl Queue {
    pub fn add(&mut self, id: u64, request: Request, reply: Sender<String>) {
        if self.items.len() >= MOST {
            let _ = reply.send(line(&Answer::Elsewhere));
            return;
        }
        self.items.push((Arc::new(Pending { id, request }), reply, Instant::now()));
    }

    /// Sends the answer to whoever is waiting and takes the card down.
    pub fn answer(&mut self, id: u64, answer: &Answer) -> bool {
        let Some(at) = self.items.iter().position(|i| i.0.id == id) else { return false };
        let (_, reply, _) = self.items.remove(at);
        reply.send(line(answer)).is_ok()
    }

    /// The waiting process has ended.
    pub fn gone(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.0.id != id);
        self.items.len() != before
    }

    /// It was answered elsewhere: one call by its key, or everything a session was waiting on.
    pub fn resolved(&mut self, session: &str, key: Option<&str>) -> bool {
        self.release(|p, _| p.request.session == session && key.is_none_or(|k| p.request.key == k))
    }

    pub fn expire(&mut self) -> bool {
        self.release(|_, since| since.elapsed() >= HOLD)
    }

    fn release(&mut self, which: impl Fn(&Pending, Instant) -> bool) -> bool {
        let before = self.items.len();
        self.items.retain(|(pending, reply, since)| {
            let done = which(pending, *since);
            if done {
                let _ = reply.send(line(&Answer::Elsewhere));
            }
            !done
        });
        self.items.len() != before
    }

    pub fn list(&self) -> Vec<Arc<Pending>> {
        self.items.iter().map(|i| i.0.clone()).collect()
    }
}

/// Text fit to show: line breaks kept, tabs widened, and characters that hide or reorder
/// what follows them replaced with a visible mark.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push('\n'),
            '\r' => {}
            '\t' => out.push_str("    "),
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => out.push('\u{fffd}'),
            c if c.is_control() => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

/// Breaks text into lines of at most `columns`, breaking at spaces where it can. Wide
/// characters count double.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let width = |c: char| if c >= '\u{1100}' && c != '\u{fffd}' { 2 } else { 1 };
    let mut lines = Vec::new();
    for paragraph in clean(text).split('\n') {
        let mut line: Vec<char> = Vec::new();
        let mut used = 0;
        for c in paragraph.chars() {
            if used + width(c) > columns {
                // Carry the unfinished word down, unless it fills the line by itself.
                let at = line.iter().rposition(|&c| c == ' ').filter(|&at| at > columns / 3).map_or(line.len(), |at| at + 1);
                let rest: Vec<char> = line.split_off(at);
                lines.push(line.iter().collect::<String>().trim_end().to_string());
                line = rest;
                used = line.iter().map(|&c| width(c)).sum();
            }
            line.push(c);
            used += width(c);
        }
        lines.push(line.iter().collect());
    }
    lines
}

fn text<'a>(value: &'a Value, name: &str) -> &'a str {
    value.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn call_key(tool: &str, input: &Value) -> String {
    let mut hasher = DefaultHasher::new();
    (tool, input.to_string()).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// What a permission card says about a tool call.
fn describe(tool: &str, input: &Value) -> Kind {
    let (title, detail, whole) = match tool {
        "Bash" | "PowerShell" | "shell" => ("Run a command?".to_string(), text(input, "command").to_string(), true),
        "apply_patch" => ("Change files?".to_string(), text(input, "command").to_string(), false),
        "Edit" => (
            "Edit a file?".to_string(),
            format!("{}\n- {}\n+ {}", text(input, "file_path"), text(input, "old_string"), text(input, "new_string")),
            false,
        ),
        "Write" => {
            let content = text(input, "content");
            let head = format!("{}  ({} lines)", text(input, "file_path"), content.lines().count());
            ("Write a file?".to_string(), format!("{head}\n{content}"), false)
        }
        _ => (format!("Use {tool}?"), serde_json::to_string_pretty(input).unwrap_or_default(), true),
    };
    let cut = detail.chars().count() > DETAIL_CHARS;
    Kind::Permission { title, detail: detail.chars().take(DETAIL_CHARS).collect(), whole, cut }
}

fn agent_name(agent: &str) -> &'static str {
    match agent {
        "codex" => "Codex",
        _ => "Claude Code",
    }
}

/// What a hook event asks of the app.
#[derive(Debug, PartialEq)]
pub enum Event {
    Ask(Box<Request>),
    Resolved { session: String, key: Option<String> },
    Ignore,
}

pub fn read_event(agent: &str, event: &Value) -> Event {
    let name = text(event, "hook_event_name");
    let tool = text(event, "tool_name");
    let input = event.get("tool_input").cloned().unwrap_or(Value::Null);
    let session = text(event, "session_id").to_string();
    let request = |kind: Kind| {
        let folder = text(event, "cwd").trim_end_matches(['/', '\\']);
        Event::Ask(Box::new(Request {
            agent: agent_name(agent).to_string(),
            session: session.clone(),
            project: folder.rsplit(['/', '\\']).next().unwrap_or_default().to_string(),
            key: call_key(tool, &input),
            kind,
        }))
    };
    match name {
        // These two are not yes-or-no prompts; questions are handled before the tool runs.
        "PermissionRequest" if matches!(tool, "AskUserQuestion" | "ExitPlanMode") => Event::Ignore,
        "PermissionRequest" => request(describe(tool, &input)),
        "PreToolUse" if tool == "AskUserQuestion" => {
            match input.get("questions").cloned().map(serde_json::from_value::<Vec<Question>>) {
                Some(Ok(questions)) if !questions.is_empty() && questions.iter().all(|q| !q.options.is_empty()) => {
                    request(Kind::Question { questions })
                }
                _ => Event::Ignore,
            }
        }
        "PostToolUse" | "PostToolUseFailure" => Event::Resolved { session, key: Some(call_key(tool, &input)) },
        "Stop" | "UserPromptSubmit" | "SessionEnd" | "Interrupt" => Event::Resolved { session, key: None },
        _ => Event::Ignore,
    }
}

/// What the hook prints for an answer. `None` leaves the decision to the agent.
pub fn hook_output(event: &Value, answer: &Answer) -> Option<String> {
    let permission = |decision: Value| json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } });
    let asked = text(event, "hook_event_name");
    let out = match answer {
        Answer::Allow if asked == "PermissionRequest" => permission(json!({ "behavior": "allow" })),
        Answer::Deny if asked == "PermissionRequest" => {
            permission(json!({ "behavior": "deny", "message": "The user denied this from the Sundive island." }))
        }
        Answer::Answers(values) if asked == "PreToolUse" => {
            let mut input = event.get("tool_input")?.clone();
            let questions = input.get("questions")?.as_array()?;
            if questions.len() != values.len() {
                return None;
            }
            let answers: serde_json::Map<String, Value> =
                questions.iter().zip(values).map(|(q, a)| (text(q, "question").to_string(), json!(a))).collect();
            input.as_object_mut()?.insert("answers".into(), Value::Object(answers));
            json!({ "hookSpecificOutput": { "hookEventName": "PreToolUse", "permissionDecision": "allow", "updatedInput": input } })
        }
        _ => return None,
    };
    Some(out.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn event(name: &str, tool: &str, input: Value) -> Value {
        json!({ "hook_event_name": name, "tool_name": tool, "tool_input": input, "session_id": "s1", "cwd": "C:\\work\\website\\" })
    }

    fn request(event_: &Value) -> Request {
        match read_event("claude", event_) {
            Event::Ask(request) => *request,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_command_is_shown_whole_and_answered_in_the_hooks_format() {
        let asked = event("PermissionRequest", "Bash", json!({ "command": "rm -rf build", "description": "tidy" }));
        let got = request(&asked);
        assert_eq!(got.project, "website");
        assert_eq!(got.kind, Kind::Permission { title: "Run a command?".into(), detail: "rm -rf build".into(), whole: true, cut: false });
        let allow: Value = serde_json::from_str(&hook_output(&asked, &Answer::Allow).unwrap()).unwrap();
        assert_eq!(allow["hookSpecificOutput"]["decision"]["behavior"], "allow");
        assert!(hook_output(&asked, &Answer::Deny).unwrap().contains("\"deny\""));
        assert_eq!(hook_output(&asked, &Answer::Elsewhere), None);
    }

    #[test]
    fn a_question_is_answered_with_its_own_input_and_the_choices() {
        let input = json!({ "questions": [{ "question": "Which one?", "header": "Pick", "multiSelect": false,
            "options": [{ "label": "A", "description": "first" }, { "label": "B", "description": "second" }] }] });
        let asked = event("PreToolUse", "AskUserQuestion", input.clone());
        assert!(matches!(request(&asked).kind, Kind::Question { .. }));
        let out: Value = serde_json::from_str(&hook_output(&asked, &Answer::Answers(vec!["B".into()])).unwrap()).unwrap();
        let specific = &out["hookSpecificOutput"];
        assert_eq!(specific["permissionDecision"], "allow");
        assert_eq!(specific["updatedInput"]["questions"], input["questions"]);
        assert_eq!(specific["updatedInput"]["answers"]["Which one?"], "B");
        // A yes-or-no cannot answer a question.
        assert_eq!(hook_output(&asked, &Answer::Allow), None);
        assert_eq!(read_event("claude", &event("PermissionRequest", "AskUserQuestion", input)), Event::Ignore);
    }

    #[test]
    fn a_card_clears_only_for_its_own_call_or_the_end_of_the_turn() {
        let asked = event("PermissionRequest", "Bash", json!({ "command": "make" }));
        let mut queue = Queue::default();
        let (tx, rx) = channel();
        queue.add(1, request(&asked), tx);
        let Event::Resolved { session, key } = read_event("claude", &event("PostToolUse", "Bash", json!({ "command": "ls" }))) else {
            panic!()
        };
        assert!(!queue.resolved(&session, key.as_deref()));
        let Event::Resolved { session, key } = read_event("claude", &event("PostToolUse", "Bash", json!({ "command": "make" }))) else {
            panic!()
        };
        assert!(queue.resolved(&session, key.as_deref()));
        assert!(rx.recv().unwrap().contains("elsewhere"));

        let (tx, rx) = channel();
        queue.add(2, request(&asked), tx);
        assert!(queue.answer(2, &Answer::Allow));
        assert!(!queue.answer(2, &Answer::Allow));
        assert_eq!(serde_json::from_str::<Answer>(&rx.recv().unwrap()).unwrap(), Answer::Allow);
    }

    #[test]
    fn shown_text_cannot_hide_or_reorder_itself() {
        assert_eq!(clean("a\u{202e}b\u{1b}c\r\n\td"), "a\u{fffd}b\u{fffd}c\n    d");
        let lines = wrap("cargo build --release && echo done", 14);
        assert_eq!(lines, ["cargo build", "--release &&", "echo done"]);
        assert!(wrap(&"x".repeat(40), 10).iter().all(|l| l.chars().count() <= 10));
        assert_eq!(wrap(&"x".repeat(40), 10).len(), 4);
    }
}
