//! AI usage: limit percentages that a tool reports, and Claude tokens counted on this PC.
//! The token count reads only the usage numbers and times in Claude Code's transcripts.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    /// "5-hour" or "Weekly".
    pub label: String,
    pub percent: u8,
    #[serde(default)]
    pub resets_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Usage {
    /// Agent name and the limit windows it last reported.
    pub limits: Vec<(String, Vec<UsageWindow>)>,
    pub tokens: Option<Tokens>,
}

impl Usage {
    /// Stores a report and returns what that agent reported before.
    pub fn report(&mut self, name: &str, windows: Vec<UsageWindow>) -> Vec<UsageWindow> {
        match self.limits.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            Some((_, old)) => {
                let before = old.clone();
                for w in windows {
                    match old.iter_mut().find(|o| o.label == w.label) {
                        Some(o) => *o = w,
                        None => old.push(w),
                    }
                }
                before
            }
            None => {
                if self.limits.len() < 8 {
                    self.limits.push((name.chars().take(16).collect(), windows));
                }
                Vec::new()
            }
        }
    }

    /// Drops windows whose limit has reset. True when something went.
    pub fn expire(&mut self, now: i64) -> bool {
        let count = |u: &Usage| u.limits.iter().map(|l| l.1.len()).sum::<usize>();
        let before = count(self);
        for (_, windows) in &mut self.limits {
            windows.retain(|w| w.resets_at.is_none_or(|at| at > now));
        }
        self.limits.retain(|l| !l.1.is_empty());
        before != count(self)
    }
}

/// "4:10 PM" today, "Mon 4:10 PM" later.
pub fn reset_label(at: i64) -> String {
    let Some(when) = Local.timestamp_opt(at, 0).earliest() else { return String::new() };
    let format = if when.date_naive() == Local::now().date_naive() { "%-I:%M %p" } else { "%a %-I:%M %p" };
    when.format(format).to_string()
}

/// The limit windows in the JSON that Claude Code gives a status line command.
pub fn from_statusline(raw: &[u8]) -> Vec<UsageWindow> {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(raw) else { return Vec::new() };
    [("five_hour", "5-hour"), ("seven_day", "Weekly")]
        .into_iter()
        .filter_map(|(key, label)| {
            let window = &value["rate_limits"][key];
            Some(UsageWindow {
                label: label.to_string(),
                percent: window["used_percentage"].as_f64()?.round().clamp(0.0, 100.0) as u8,
                resets_at: window["resets_at"].as_i64(),
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Line {
    timestamp: DateTime<Utc>,
    message: Message,
}

#[derive(Deserialize)]
struct Message {
    id: String,
    usage: Counts,
}

#[derive(Deserialize)]
struct Counts {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
}

const WINDOW_SECS: i64 = 5 * 3600;

/// Reads each transcript from where it left off.
#[derive(Default)]
struct Counter {
    offsets: HashMap<PathBuf, u64>,
    /// One entry per reply: transcripts repeat a reply's usage on several lines.
    replies: HashMap<String, (i64, Tokens)>,
}

impl Counter {
    fn take(&mut self, line: &[u8]) {
        if !line.windows(7).any(|w| w == b"\"usage\"") {
            return;
        }
        if let Ok(line) = serde_json::from_slice::<Line>(line) {
            let c = line.message.usage;
            let tokens = Tokens {
                input: c.input_tokens + c.cache_creation_input_tokens,
                output: c.output_tokens,
                cached: c.cache_read_input_tokens,
            };
            self.replies.insert(line.message.id, (line.timestamp.timestamp(), tokens));
        }
    }

    fn read_file(&mut self, path: &Path, length: u64) {
        let start = self.offsets.get(path).copied().filter(|&at| at <= length).unwrap_or(0);
        let Ok(mut file) = File::open(path) else { return };
        if file.seek(SeekFrom::Start(start)).is_err() {
            return;
        }
        let mut reader = BufReader::new(file);
        let (mut at, mut line) = (start, Vec::new());
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                // A line still being written is read next time.
                Ok(n) if n > 0 && line.ends_with(b"\n") => {
                    at += n as u64;
                    self.take(&line);
                }
                _ => break,
            }
        }
        self.offsets.insert(path.to_path_buf(), at);
    }

    fn walk(&mut self, dir: &Path, since: SystemTime, depth: u8) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                if depth < 4 {
                    self.walk(&path, since, depth + 1);
                }
            } else if path.extension().is_some_and(|e| e == "jsonl") && meta.modified().is_ok_and(|m| m >= since) {
                self.read_file(&path, meta.len());
            }
        }
    }

    fn total(&mut self, now: i64) -> Option<Tokens> {
        self.replies.retain(|_, (at, _)| now - *at < WINDOW_SECS);
        (!self.replies.is_empty()).then(|| {
            self.replies.values().fold(Tokens::default(), |mut sum, (_, t)| {
                sum.input += t.input;
                sum.output += t.output;
                sum.cached += t.cached;
                sum
            })
        })
    }
}

/// Counts while something shows the number, at most twice a minute.
pub struct Scanner {
    tx: Sender<()>,
    watching: Arc<AtomicBool>,
}

impl Scanner {
    pub fn spawn(on_change: impl Fn(Option<Tokens>) + Send + 'static) -> Self {
        let (tx, rx) = channel::<()>();
        let watching = Arc::new(AtomicBool::new(false));
        let flag = watching.clone();
        thread::Builder::new()
            .name("dayglass-usage".into())
            .spawn(move || {
                let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
                let projects = home.join(".claude").join("projects");
                let mut counter = Counter::default();
                let mut scanned: Option<Instant> = None;
                loop {
                    match rx.recv_timeout(Duration::from_secs(10)) {
                        Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    if !flag.load(Ordering::Relaxed) || scanned.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
                        continue;
                    }
                    let since = SystemTime::now() - Duration::from_secs(WINDOW_SECS as u64);
                    counter.walk(&projects, since, 0);
                    scanned = Some(Instant::now());
                    on_change(counter.total(Utc::now().timestamp()));
                }
            })
            .ok();
        Self { tx, watching }
    }

    pub fn watch(&self, on: bool) {
        if self.watching.swap(on, Ordering::Relaxed) != on && on {
            let _ = self.tx.send(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_status_line_limits() {
        let raw = br#"{"model":{"display_name":"x"},"rate_limits":{"five_hour":{"used_percentage":81.6,"resets_at":1800000000},"seven_day":{"used_percentage":40}}}"#;
        let windows = from_statusline(raw);
        assert_eq!(windows[0], UsageWindow { label: "5-hour".into(), percent: 82, resets_at: Some(1_800_000_000) });
        assert_eq!((windows[1].label.as_str(), windows[1].percent), ("Weekly", 40));
        assert!(from_statusline(b"{}").is_empty());
        let mut usage = Usage::default();
        assert!(usage.report("Claude", windows.clone()).is_empty());
        assert_eq!(usage.report("claude", windows[..1].to_vec()).len(), 2);
        assert!(usage.expire(1_800_000_001));
        assert_eq!(usage.limits[0].1.len(), 1);
    }

    #[test]
    fn counts_each_reply_once_and_only_recent_ones() {
        let mut c = Counter::default();
        let line = |id: &str, time: &str, out: u64| {
            format!(r#"{{"timestamp":"{time}","message":{{"id":"{id}","content":[],"usage":{{"input_tokens":3,"cache_creation_input_tokens":7,"output_tokens":{out},"cache_read_input_tokens":100}}}}}}"#)
        };
        c.take(line("a", "2026-12-25T10:00:00Z", 5).as_bytes());
        c.take(line("a", "2026-12-25T10:00:01Z", 9).as_bytes());
        c.take(line("b", "2026-12-25T01:00:00Z", 50).as_bytes());
        c.take(br#"{"type":"user","message":{"content":"the word \"usage\" alone"}}"#);
        let now = DateTime::parse_from_rfc3339("2026-12-25T11:00:00Z").unwrap().timestamp();
        assert_eq!(c.total(now), Some(Tokens { input: 10, output: 9, cached: 100 }));
    }
}
