//! Hands what was typed on the "Ask AI" card to a command the user chose, and collects the reply.
//! The command runs directly, without a shell, so nothing in the request is read as a command.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const LONGEST: Duration = Duration::from_secs(600);
/// Only the end of a very long reply is kept.
const KEPT: usize = 16 * 1024;
const NO_WINDOW: u32 = 0x0800_0000;

/// What the microphone is doing for a spoken task.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Mic {
    #[default]
    Off,
    /// Saying something first; the microphone opens when it has finished.
    Speaking,
    Listening,
    /// Done listening; the words are being written down.
    Writing,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Talk {
    pub running: bool,
    pub mic: Mic,
    /// How loud the voice is just now, 0 to 100.
    pub level: u8,
    /// Listening again after a spoken task, for the next one.
    pub again: bool,
    /// Listening for tasks to put on the to-do list, not for one to carry out.
    pub dictating: bool,
    pub asked: String,
    pub reply: String,
    pub failed: bool,
}

#[derive(Default)]
pub struct Assistant {
    stop: Option<Sender<()>>,
    /// Counts requests, so a reply to an earlier one is not shown for a later one.
    pub run: u64,
}

/// Splits a command line at spaces, keeping "quoted parts" together.
pub fn parse_command(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut started) = (false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if std::mem::take(&mut started) {
                    parts.push(std::mem::take(&mut current));
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        parts.push(current);
    }
    parts
}

/// Finds a program on PATH the way a terminal would, including `.cmd` shims from npm.
pub(crate) fn resolve(program: &str) -> PathBuf {
    if program.contains(['/', '\\']) || Path::new(program).extension().is_some() {
        return program.into();
    }
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .flat_map(|folder| ["exe", "cmd", "bat"].map(|ext| folder.join(format!("{program}.{ext}"))))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| program.into())
}

fn collect(mut from: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut kept = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(n) = from.read(&mut chunk) {
            if n == 0 {
                break;
            }
            kept.extend_from_slice(&chunk[..n]);
            if kept.len() > KEPT * 2 {
                kept.drain(..kept.len() - KEPT);
            }
        }
        String::from_utf8_lossy(&kept).trim().to_string()
    })
}

/// Ends the program and anything it started.
pub(crate) fn end(child: &mut Child) {
    let mut kill = Command::new("taskkill");
    kill.args(["/T", "/F", "/PID", &child.id().to_string()]);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut kill, NO_WINDOW);
    let _ = kill.output();
    let _ = child.kill();
    let _ = child.wait();
}

fn start(line: &str, prompt: &str) -> Result<Child, String> {
    let mut parts = parse_command(line);
    if parts.is_empty() {
        return Err("No AI command is set".to_string());
    }
    // The request goes where `{task}` stands, or else to standard input.
    let placed = parts.iter().any(|p| p == "{task}");
    for part in &mut parts {
        if part == "{task}" {
            *part = prompt.to_string();
        }
    }
    let mut command = Command::new(resolve(&parts[0]));
    command.args(&parts[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(home) = std::env::var_os("USERPROFILE") {
        command.current_dir(home);
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    let mut child = command.spawn().map_err(|e| format!("Couldn't start {}: {e}", parts[0]))?;
    if let Some(mut input) = child.stdin.take()
        && !placed
    {
        let prompt = prompt.to_string();
        thread::spawn(move || {
            let _ = input.write_all(prompt.as_bytes());
        });
    }
    Ok(child)
}

impl Assistant {
    /// Runs the command in the background. `done` gets the reply, or why there is none.
    pub fn ask(&mut self, line: &str, prompt: String, done: impl FnOnce(u64, Result<String, String>) + Send + 'static) {
        self.stop();
        self.run += 1;
        let (run, line) = (self.run, line.to_string());
        let (stop, stopped) = channel();
        self.stop = Some(stop);
        thread::Builder::new()
            .name("dayglass-ai".into())
            .spawn(move || {
                let mut child = match start(&line, &prompt) {
                    Ok(child) => child,
                    Err(why) => return done(run, Err(why)),
                };
                let out = child.stdout.take().map(collect);
                let errors = child.stderr.take().map(collect);
                let began = Instant::now();
                let status = loop {
                    if let Ok(Some(status)) = child.try_wait() {
                        break Some(status);
                    }
                    if stopped.recv_timeout(Duration::from_millis(200)) != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                        end(&mut child);
                        break None;
                    }
                    if began.elapsed() > LONGEST {
                        end(&mut child);
                        break None;
                    }
                };
                let out = out.and_then(|t| t.join().ok()).unwrap_or_default();
                let errors = errors.and_then(|t| t.join().ok()).unwrap_or_default();
                done(
                    run,
                    match status {
                        Some(s) if s.success() => Ok(if out.is_empty() { "Done.".to_string() } else { out }),
                        Some(_) => Err(if errors.is_empty() { out } else { errors }),
                        None => Err("Stopped".to_string()),
                    },
                );
            })
            .ok();
    }

    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_keeps_quoted_parts_whole() {
        assert_eq!(parse_command(r#"claude -p"#), ["claude", "-p"]);
        assert_eq!(
            parse_command(r#""C:/Program Files/ai.exe" --text {task}  --note """#),
            ["C:/Program Files/ai.exe", "--text", "{task}", "--note", ""]
        );
        assert!(parse_command("   ").is_empty());
    }

    #[test]
    fn the_request_reaches_the_program_and_its_reply_comes_back() {
        let ask = |line: &str, prompt: &str| {
            let (tx, rx) = channel();
            let mut assistant = Assistant::default();
            assistant.ask(line, prompt.to_string(), move |_, result| {
                let _ = tx.send(result);
            });
            rx.recv_timeout(Duration::from_secs(20)).unwrap()
        };
        // Nothing in the request is taken as a command.
        assert_eq!(ask("sort", "pear & echo oops\napple").unwrap().replace('\r', ""), "apple\npear & echo oops");
        assert!(ask("no-such-program-here", "x").unwrap_err().contains("Couldn't start"));
        assert!(ask("", "x").is_err());
    }
}
