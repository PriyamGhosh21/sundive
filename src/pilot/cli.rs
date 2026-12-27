//! Asking a model through the maker's own command-line tool, signed in as the user: Claude
//! Code (`claude`) or the Antigravity CLI (`agy`). The tool does the signing in and talks to
//! its service; Sundive never reads or holds its login.
//!
//! Both tools are agents that can do things by themselves. Claude is started with every tool
//! switched off. Antigravity has no such switch, so it is started in an empty folder with its
//! sandbox on and with rules that deny commands, writing files, the web and MCP servers, and
//! it is stopped the moment it reaches for anything but the screenshot.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::web::base64;

/// Set on the tools Sundive starts, so that their hooks do not report back to the island.
pub const QUIET: &str = "DAYGLASS_PILOT";
const LONGEST: Duration = Duration::from_secs(180);
const NO_WINDOW: u32 = 0x0800_0000;
const PICTURE: &str = "screenshot.jpg";
/// Added to the user's Antigravity settings for this run only. A denial beats any allowance
/// of theirs; without these it writes files in its folder without asking.
const DENY: &str = r#"{"permissions":{"deny":["command(*)","write_file(*)","read_url(*)","execute_url(*)","download_url(*)","mcp(*)"]}}"#;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tool {
    Claude,
    Antigravity,
}

/// Which tool an address setting names, if it names one.
pub fn tool(url: &str) -> Option<Tool> {
    match url.trim() {
        "cli:claude" => Some(Tool::Claude),
        "cli:agy" => Some(Tool::Antigravity),
        _ => None,
    }
}

/// The tool's program: on PATH, or where its installer puts it (the app may have been
/// started before the install changed PATH).
fn find(tool: Tool) -> Option<PathBuf> {
    let name = match tool {
        Tool::Claude => "claude",
        Tool::Antigravity => "agy",
    };
    let found = crate::assistant::resolve(name);
    if found.is_file() {
        return Some(found);
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from)?;
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let winget = local.join("Microsoft/WinGet");
    let (own, package) = match tool {
        Tool::Claude => (home.join(".local/bin/claude.exe"), "Anthropic.ClaudeCode_"),
        Tool::Antigravity => (local.join("agy/bin/agy.exe"), "Google.AntigravityCLI_"),
    };
    // winget either links the program or only adds its package folder to PATH.
    let packaged = std::fs::read_dir(winget.join("Packages"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(package))
        .map(|entry| entry.path().join(format!("{name}.exe")));
    [own, winget.join("Links").join(format!("{name}.exe"))].into_iter().chain(packaged).find(|p| p.is_file())
}

/// Everything said so far as one message: these tools are started afresh for every step.
fn transcript(task: &str, past: &[(String, String)], report: &str) -> String {
    if past.is_empty() {
        return report.to_string();
    }
    let mut text = format!("Task: {task}\n\nSo far:\n");
    for (said, reply) in past {
        if !said.starts_with("Task: ") {
            text.push_str(&format!("Result:\n{said}\n"));
        }
        text.push_str(&format!("You replied:\n{reply}\n"));
    }
    text.push_str(&format!("\nResult of that:\n{report}\n\nReply with the next commands."));
    text
}

/// What one line of a tool's output means.
#[derive(Debug, PartialEq)]
enum Heard {
    Reply(Result<String, String>),
    /// The tool is doing something on its own that it was not asked to.
    Stray(String),
    Nothing,
}

fn hear(tool: Tool, line: &str) -> Heard {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return Heard::Nothing };
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    match tool {
        Tool::Claude => {
            if v["type"] != "result" {
                return Heard::Nothing;
            }
            let said = text(&v["result"]);
            Heard::Reply(if v["is_error"] == true {
                Err(if said.is_empty() { text(&v["subtype"]) } else { said })
            } else {
                Ok(said)
            })
        }
        Tool::Antigravity => match v["event"].as_str() {
            Some("result") => {
                let r = &v["result"];
                Heard::Reply(if r["status"] == "SUCCESS" {
                    Ok(text(&r["response"]))
                } else {
                    Err(if r["error"].is_string() { text(&r["error"]) } else { text(&r["status"]) })
                })
            }
            Some("step_update") if stray(&v) => Heard::Stray(v.to_string()),
            _ => Heard::Nothing,
        },
    }
}

/// A tool step that is anything other than looking at the screenshot.
fn stray(event: &Value) -> bool {
    let step = &event["step_update"];
    if step["step_type"] != "tool" {
        return false;
    }
    let reads = matches!(step["tool_name"].as_str(), Some("read_file" | "view_file"));
    let path = step["tool_info"]["parameters"]["Path"].as_str().unwrap_or_default();
    !(reads && path.rsplit(['/', '\\']).next() == Some(PICTURE))
}

/// Why there is no reply, in words the user can act on.
fn explain(tool: Tool, why: &str) -> String {
    let lower = why.to_ascii_lowercase();
    let signed_out = ["not logged in", "/login", "authentication required", "unauthenticated", "not signed in"];
    if signed_out.iter().any(|s| lower.contains(s)) {
        let command = match tool {
            Tool::Claude => "claude auth login",
            Tool::Antigravity => "agy login",
        };
        return format!("Not signed in. Run `{command}` in a terminal, then try again");
    }
    let short: String = why.trim().chars().take(300).collect();
    if short.is_empty() { "The command-line tool gave no reply".to_string() } else { short }
}

/// Runs the program, feeds it one message, and waits for its reply.
fn talk(tool: Tool, mut command: Command, message: String, stopped: &dyn Fn() -> bool) -> Result<String, String> {
    // Started from inside a Claude session, the app carries that session's settings and
    // sign-in variables; the tool is to use the user's own login.
    if std::env::var_os("CLAUDECODE").is_some() {
        for (name, _) in std::env::vars_os() {
            let upper = name.to_string_lossy().to_ascii_uppercase();
            if upper.starts_with("CLAUDE") || upper.starts_with("ANTHROPIC") {
                command.env_remove(&name);
            }
        }
    }
    command.env(QUIET, "1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    let mut child = command.spawn().map_err(|e| format!("Couldn't start the command-line tool: {e}"))?;
    if let Some(mut input) = child.stdin.take() {
        // Closing the input afterwards tells the tool there is nothing more.
        thread::spawn(move || {
            let _ = input.write_all(message.as_bytes());
        });
    }
    let (heard, lines) = channel();
    let out = child.stdout.take().expect("stdout is piped");
    thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if heard.send(line).is_err() {
                break;
            }
        }
    });
    let mut errors = child.stderr.take().expect("stderr is piped");
    let errors = thread::spawn(move || {
        let mut text = String::new();
        let _ = errors.by_ref().take(16 << 10).read_to_string(&mut text);
        text
    });
    let began = Instant::now();
    let mut plain = String::new();
    let result = loop {
        match lines.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => match hear(tool, &line) {
                Heard::Reply(reply) => break Some(reply),
                Heard::Stray(_) => {
                    break Some(Err("It tried to use its own tools, so it was stopped".to_string()));
                }
                Heard::Nothing => {
                    if !line.starts_with('{') && plain.len() < 2000 {
                        plain.push_str(&line);
                        plain.push('\n');
                    }
                }
            },
            Err(RecvTimeoutError::Disconnected) => break None,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if stopped() {
            break Some(Err("Stopped".to_string()));
        }
        if began.elapsed() > LONGEST {
            break Some(Err("The command-line tool did not answer in time".to_string()));
        }
    };
    crate::assistant::end(&mut child);
    match result {
        Some(Ok(reply)) if !reply.trim().is_empty() => Ok(reply),
        Some(Ok(_)) => Err("The model sent an empty reply".to_string()),
        Some(Err(why)) => Err(explain(tool, &why)),
        None => {
            let errors = errors.join().unwrap_or_default();
            Err(explain(tool, if errors.trim().is_empty() { &plain } else { &errors }))
        }
    }
}

fn command(tool: Tool, program: &Path, model: &str, folder: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(folder);
    match tool {
        Tool::Claude => {
            command.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"]);
            command.args(["--system-prompt-file", "instructions.txt"]);
            // No tools of its own, none of the user's hooks, servers or notes, nothing saved.
            command.args(["--tools", "", "--disallowedTools", "mcp__*", "--strict-mcp-config"]);
            command.args(["--safe-mode", "--disable-slash-commands", "--no-session-persistence"]);
        }
        Tool::Antigravity => {
            command.args(["--input-format", "stream-json", "--output-format", "stream-json"]);
            command.args(["--sandbox", "--disable-slash-commands", "--no-server", "--settings", DENY]);
        }
    }
    if !model.trim().is_empty() {
        command.args(["--model", model.trim()]);
    }
    command
}

/// Sends the screenshot and what happened, and returns the model's commands.
pub fn ask(
    tool: Tool,
    model: &str,
    system: &str,
    task: &str,
    past: &[(String, String)],
    report: &str,
    jpeg: &[u8],
    stopped: &dyn Fn() -> bool,
) -> Result<String, String> {
    let program = find(tool).ok_or(match tool {
        Tool::Claude => "Claude Code is not installed (winget install Anthropic.ClaudeCode)",
        Tool::Antigravity => "The Antigravity CLI is not installed (winget install Google.AntigravityCLI)",
    })?;
    // An empty folder of its own, so the tool picks up no project's files or rules.
    let folder = std::env::temp_dir().join(format!("dayglass-pilot-{}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|e| format!("Couldn't make a working folder: {e}"))?;
    let save = |name: &str, bytes: &[u8]| {
        std::fs::write(folder.join(name), bytes).map_err(|e| format!("Couldn't write {name}: {e}"))
    };
    let said = transcript(task, past, report);
    let message = match tool {
        Tool::Claude => {
            save("instructions.txt", system.as_bytes())?;
            let picture = json!({ "type": "image", "source": { "type": "base64", "media_type": "image/jpeg", "data": base64(jpeg) } });
            let content = json!([picture, { "type": "text", "text": said }]);
            json!({ "type": "user", "message": { "role": "user", "content": content } })
        }
        // It reads text only on its input, so the picture goes in as a file.
        Tool::Antigravity => {
            save(PICTURE, jpeg)?;
            let text = format!(
                "{system}\n\nThe screenshot is the file {PICTURE} in the current folder. Read that file to see it. \
                 Use no other tool, write no files and run nothing: your reply is only the command lines.\n\n{said}"
            );
            json!({ "event": "user", "message": { "content": text } })
        }
    };
    let reply = talk(tool, command(tool, &program, model, &folder), format!("{message}\n"), stopped);
    // The screenshot does not outlive the question.
    let _ = std::fs::remove_dir_all(&folder);
    reply
}

/// Sends words only and returns the reply.
pub fn ask_words(tool: Tool, model: &str, system: &str, text: &str, stopped: &dyn Fn() -> bool) -> Result<String, String> {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let program = find(tool).ok_or(match tool {
        Tool::Claude => "Claude Code is not installed (winget install Anthropic.ClaudeCode)",
        Tool::Antigravity => "The Antigravity CLI is not installed (winget install Google.AntigravityCLI)",
    })?;
    // A folder for this question alone: a screen task may be using its own at the same time.
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("dayglass-words-{}-{turn}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|e| format!("Couldn't make a working folder: {e}"))?;
    let message = match tool {
        Tool::Claude => {
            std::fs::write(folder.join("instructions.txt"), system).map_err(|e| format!("Couldn't write the instructions: {e}"))?;
            json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "text", "text": text }] } })
        }
        Tool::Antigravity => {
            let content = format!("{system}\n\nUse no tool, write no files and run nothing: answer in words.\n\n{text}");
            json!({ "event": "user", "message": { "content": content } })
        }
    };
    let reply = talk(tool, command(tool, &program, model, &folder), format!("{message}\n"), stopped);
    let _ = std::fs::remove_dir_all(&folder);
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_told_the_whole_story() {
        assert_eq!(transcript("Open notes", &[], "Task: Open notes"), "Task: Open notes");
        let past = [
            ("Task: Open notes".to_string(), "press win".to_string()),
            ("Ran `press win`".to_string(), "type \"notes\"".to_string()),
        ];
        let told = transcript("Open notes", &past, "Ran `type \"notes\"`");
        assert_eq!(told.matches("Task: Open notes").count(), 1);
        assert!(told.contains("You replied:\npress win") && told.contains("Result:\nRan `press win`"));
        assert!(told.ends_with("Result of that:\nRan `type \"notes\"`\n\nReply with the next commands."));
    }

    #[test]
    fn each_tool_s_reply_is_read_from_its_output() {
        let ok = r#"{"type":"result","subtype":"success","is_error":false,"result":"press win"}"#;
        assert_eq!(hear(Tool::Claude, ok), Heard::Reply(Ok("press win".into())));
        let out = r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#;
        let Heard::Reply(Err(why)) = hear(Tool::Claude, out) else { panic!() };
        assert!(explain(Tool::Claude, &why).contains("claude auth login"));
        assert_eq!(hear(Tool::Claude, r#"{"type":"system","subtype":"init"}"#), Heard::Nothing);

        let ok = r#"{"event":"result","result":{"status":"SUCCESS","response":"press win"}}"#;
        assert_eq!(hear(Tool::Antigravity, ok), Heard::Reply(Ok("press win".into())));
        let bad = r#"{"event":"result","result":{"status":"ERROR","error":"authentication required"}}"#;
        let Heard::Reply(Err(why)) = hear(Tool::Antigravity, bad) else { panic!() };
        assert!(explain(Tool::Antigravity, &why).contains("agy login"));
        assert_eq!(hear(Tool::Antigravity, "loading..."), Heard::Nothing);
    }

    #[test]
    fn only_looking_at_the_screenshot_is_allowed() {
        // The shape the Antigravity CLI 1.6.4 reports its tool steps in.
        let step = |tool: &str, path: &str| {
            json!({ "event": "step_update", "step_update": {
                "state": "ACTIVE", "step_type": "tool", "tool_name": tool,
                "tool_info": { "name": tool, "parameters": { "Path": path } },
            } })
            .to_string()
        };
        assert_eq!(hear(Tool::Antigravity, &step("read_file", r"C:\t\screenshot.jpg")), Heard::Nothing);
        for (tool, path) in [("write_file", r"C:\t\screenshot.jpg"), ("read_file", r"C:\secret.txt"), ("run_command", "")] {
            assert!(matches!(hear(Tool::Antigravity, &step(tool, path)), Heard::Stray(_)), "{tool} {path}");
        }
        let words = r#"{"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"press win"}}"#;
        assert_eq!(hear(Tool::Antigravity, words), Heard::Nothing);
    }

    /// Asks a real tool about a picture: `PILOT_PICTURE` is a JPEG holding a "Save" button.
    /// Uses the signed-in account.
    fn reads_the_picture(tool: Tool, model: &str) {
        let jpeg = std::fs::read(std::env::var("PILOT_PICTURE").expect("set PILOT_PICTURE")).unwrap();
        let system = "You work a PC. Reply with command lines only: click X Y, with X and Y from 0 to 1000 across the screenshot.";
        let task = "Click the Save button";
        let reply = ask(tool, model, system, task, &[], &format!("Task: {task}"), &jpeg, &|| false);
        println!("reply: {reply:?}");
        assert!(reply.unwrap().contains("click "));
    }

    #[test]
    #[ignore = "uses the Antigravity account"]
    fn the_antigravity_cli_reads_the_picture() {
        reads_the_picture(Tool::Antigravity, "gemini-4-hydrogen-low");
    }

    #[test]
    #[ignore = "uses the Claude account"]
    fn claude_code_reads_the_picture() {
        reads_the_picture(Tool::Claude, "");
    }

    #[test]
    fn a_tool_is_named_by_its_setting() {
        assert_eq!(tool("cli:claude"), Some(Tool::Claude));
        assert_eq!(tool(" cli:agy "), Some(Tool::Antigravity));
        assert_eq!(tool("https://api.openai.com/v1"), None);
    }
}
