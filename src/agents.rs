//! AI agent activity: events sent through the CLI, plus builds found in the process tree.
//! Command lines are read in memory to recognise a build and are never stored.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::model::AgentState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCapsule {
    /// Identifies one session of one agent.
    pub id: String,
    pub name: String,
    /// Folder the session works in; empty when unknown.
    pub project: String,
    pub state: AgentState,
    pub building: bool,
    pub label: String,
    pub detail: String,
    pub since: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub agent: String,
    pub tool: String,
}

/// What a hook or script reports about one session.
#[derive(Debug, Clone, Default)]
pub struct Report<'a> {
    pub name: &'a str,
    pub session: &'a str,
    pub project: &'a str,
    pub building: bool,
    pub message: &'a str,
}

struct Entry {
    name: String,
    session: String,
    project: String,
    state: AgentState,
    building: bool,
    message: String,
    since: i64,
    updated: i64,
}

impl Entry {
    fn id(&self) -> String {
        format!("{}/{}", self.name.to_ascii_lowercase(), self.session)
    }
}

#[derive(Default)]
pub struct AgentBoard {
    hooks: Vec<Entry>,
    builds: Vec<(Build, i64)>,
    finished: Vec<(Build, i64)>,
    hidden: Vec<Build>,
}

fn clip(raw: &str, max: usize) -> String {
    raw.trim().chars().take(max).collect()
}

fn display_name(raw: &str) -> String {
    let clean = clip(raw, 16);
    let mut chars = clean.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Agent".to_string(),
    }
}

/// What a hook-reported session says when no build changes it.
fn hook_capsule(e: &Entry) -> AgentCapsule {
    let (label, fallback, building) = match e.state {
        AgentState::Waiting => ("Needs you", "Waiting for your input", false),
        AgentState::Working if e.building => ("Building", "Building", true),
        AgentState::Working => ("Working", "Working", false),
        AgentState::Done => ("Done", "Finished", false),
    };
    let detail = if e.message.is_empty() { fallback.to_string() } else { e.message.clone() };
    AgentCapsule {
        id: e.id(),
        name: e.name.clone(),
        project: e.project.clone(),
        state: e.state,
        building,
        label: label.to_string(),
        detail,
        since: e.since,
    }
}

impl AgentBoard {
    pub fn hook_event(&mut self, report: Report, state: AgentState, now: i64) {
        let name = display_name(report.name);
        let session = clip(report.session, 64);
        let project = clip(report.project, 40);
        let message = clip(report.message, 72);
        let building = report.building;
        match self.hooks.iter_mut().find(|e| e.name.eq_ignore_ascii_case(&name) && e.session == session) {
            Some(e) => {
                if e.state != state || e.building != building {
                    e.since = now;
                }
                // A session keeps the folder it started in, even if it moves around.
                if e.project.is_empty() {
                    e.project = project;
                }
                e.state = state;
                e.building = building;
                e.message = message;
                e.updated = now;
            }
            None => {
                if self.hooks.len() >= 32 {
                    self.hooks.remove(0);
                }
                self.hooks.push(Entry { name, session, project, state, building, message, since: now, updated: now });
            }
        }
    }

    pub fn end_session(&mut self, name: &str, session: &str) {
        let name = display_name(name);
        self.hooks.retain(|e| !(e.name.eq_ignore_ascii_case(&name) && e.session == session));
    }

    /// Replaces the set of running builds. Returns true when something visible changed.
    pub fn set_builds(&mut self, found: Vec<Build>, now: i64) -> bool {
        let mut changed = false;
        let ended: Vec<Build> = self
            .builds
            .iter()
            .filter(|(b, _)| !found.contains(b))
            .map(|(b, _)| b.clone())
            .collect();
        for b in ended {
            self.builds.retain(|(x, _)| *x != b);
            if !self.hidden.contains(&b) {
                self.finished.retain(|(x, _)| x.agent != b.agent);
                self.finished.push((b.clone(), now));
            }
            self.hidden.retain(|x| *x != b);
            changed = true;
        }
        for b in found {
            if !self.builds.iter().any(|(x, _)| *x == b) {
                self.finished.retain(|(x, _)| x.agent != b.agent);
                self.builds.push((b, now));
                changed = true;
            }
        }
        changed
    }

    pub fn expire(&mut self, now: i64) -> bool {
        let before = self.hooks.len() + self.finished.len();
        self.hooks.retain(|e| {
            let ttl = match e.state {
                AgentState::Working | AgentState::Waiting => 30 * 60,
                AgentState::Done => 12,
            };
            now - e.updated < ttl
        });
        self.finished.retain(|(_, at)| now - at < 8);
        before != self.hooks.len() + self.finished.len()
    }

    pub fn dismiss(&mut self, id: &str) {
        let Some(capsule) = self.capsules().into_iter().find(|c| c.id == id) else { return };
        self.hooks.retain(|e| e.id() != id);
        self.finished.retain(|(b, _)| !b.agent.eq_ignore_ascii_case(&capsule.name));
        if capsule.building {
            for (b, _) in &self.builds {
                if b.agent.eq_ignore_ascii_case(&capsule.name) && !self.hidden.contains(b) {
                    self.hidden.push(b.clone());
                }
            }
        }
    }

    /// One capsule per session. A detected build joins the session most likely to be running it.
    /// Sessions waiting for you come first, then working ones, then finished ones.
    pub fn capsules(&self) -> Vec<AgentCapsule> {
        let mut out: Vec<AgentCapsule> = self.hooks.iter().map(hook_capsule).collect();
        let mut built: Vec<String> = Vec::new();
        for (build, started) in &self.builds {
            if self.hidden.contains(build) || built.iter().any(|a| a.eq_ignore_ascii_case(&build.agent)) {
                continue;
            }
            built.push(build.agent.clone());
            let label = if build.tool.contains("test") { "Testing" } else { "Building" };
            match self.build_owner(&build.agent, *started) {
                Some(owner) => {
                    // A build that began after the question means the question was answered.
                    let id = owner.id();
                    let asking = owner.state == AgentState::Waiting && *started <= owner.since;
                    if !asking && let Some(c) = out.iter_mut().find(|c| c.id == id) {
                        c.state = AgentState::Working;
                        c.building = true;
                        c.label = label.to_string();
                        c.detail = build.tool.clone();
                        c.since = *started;
                    }
                }
                None => out.push(AgentCapsule {
                    id: format!("{}/build", build.agent.to_ascii_lowercase()),
                    name: build.agent.clone(),
                    project: String::new(),
                    state: AgentState::Working,
                    building: true,
                    label: label.to_string(),
                    detail: build.tool.clone(),
                    since: *started,
                }),
            }
        }
        for (build, at) in &self.finished {
            if !out.iter().any(|c| c.name.eq_ignore_ascii_case(&build.agent)) {
                out.push(AgentCapsule {
                    id: format!("{}/build", build.agent.to_ascii_lowercase()),
                    name: build.agent.clone(),
                    project: String::new(),
                    state: AgentState::Done,
                    building: false,
                    label: "Done".to_string(),
                    detail: format!("{} ended", build.tool),
                    since: *at,
                });
            }
        }
        let rank = |s: AgentState| match s {
            AgentState::Waiting => 0,
            AgentState::Working => 1,
            AgentState::Done => 2,
        };
        out.sort_by(|a, b| (rank(a.state), &a.name, &a.id).cmp(&(rank(b.state), &b.name, &b.id)));
        out
    }

    fn build_owner(&self, agent: &str, started: i64) -> Option<&Entry> {
        let mine: Vec<&Entry> = self.hooks.iter().filter(|e| e.name.eq_ignore_ascii_case(agent)).collect();
        if mine.len() == 1 {
            return Some(mine[0]);
        }
        let latest = |state: AgentState| mine.iter().copied().filter(|e| e.state == state).max_by_key(|e| e.updated);
        latest(AgentState::Working).or_else(|| latest(AgentState::Waiting).filter(|e| e.since < started))
    }
}

fn file_name(token: &str) -> &str {
    token.rsplit(['\\', '/']).next().unwrap_or(token)
}

/// Splits a Windows command line, keeping quoted paths together.
fn tokens(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in cmd.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c.to_ascii_lowercase()),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Names the build or test a process is running. Dev servers and watchers do not count.
pub fn classify_build(exe: &str, cmd: &str) -> Option<&'static str> {
    let stem = exe.strip_suffix(".exe").unwrap_or(exe);
    let args: Vec<String> = tokens(cmd).into_iter().skip(1).collect();
    if args.iter().any(|a| a == "--watch") {
        return None;
    }
    let has = |w: &str| args.iter().any(|a| a == w);
    let verb = args.iter().find(|a| !a.starts_with('-') && !a.starts_with('+')).map(String::as_str);
    match stem {
        "cargo" => match verb {
            Some("build" | "b" | "check" | "clippy" | "rustc") => Some("cargo build"),
            Some("test" | "t" | "nextest") => Some("cargo test"),
            _ => None,
        },
        "msbuild" => Some("msbuild"),
        "ninja" => Some("ninja build"),
        "make" | "nmake" | "mingw32-make" => Some("make"),
        "gcc" | "g++" | "clang" | "clang++" | "cl" => Some("compile"),
        "cmake" => has("--build").then_some("cmake build"),
        "dotnet" => match verb {
            Some("build" | "publish") => Some("dotnet build"),
            Some("test") => Some("dotnet test"),
            _ => None,
        },
        "go" => match verb {
            Some("build") => Some("go build"),
            Some("test") => Some("go test"),
            _ => None,
        },
        "docker" => has("build").then_some("docker build"),
        "flutter" => has("build").then_some("flutter build"),
        "pytest" => Some("pytest"),
        "python" | "python3" | "py" => {
            args.windows(2).find(|w| w[0] == "-m").and_then(|w| match w[1].as_str() {
                "pytest" | "unittest" => Some("python tests"),
                "build" => Some("python build"),
                _ => None,
            })
        }
        "java" => {
            let line = args.join(" ");
            (line.contains("gradlewrappermain") || line.contains("org.gradle.launcher.gradlemain"))
                .then_some("gradle build")
                .or_else(|| line.contains("plexus.classworlds").then_some("maven build"))
        }
        "bun" => match verb {
            Some("build") => Some("bun build"),
            Some("test") => Some("bun test"),
            Some("run") if has("build") => Some("bun build"),
            Some("run") if has("test") => Some("bun test"),
            _ => None,
        },
        "node" => classify_node(&args),
        _ => None,
    }
}

fn classify_node(args: &[String]) -> Option<&'static str> {
    let at = args.iter().position(|a| !a.starts_with('-'))?;
    let script = file_name(&args[at]);
    let rest = &args[at + 1..];
    let has = |w: &str| rest.iter().any(|a| a == w);
    match script {
        "npm-cli.js" | "pnpm.cjs" | "pnpm.js" | "yarn.js" => {
            if has("test") {
                Some("npm test")
            } else if rest.iter().any(|a| a == "build" || a.starts_with("build:")) {
                Some("npm build")
            } else {
                None
            }
        }
        "tsc" | "tsc.js" => Some("tsc build"),
        "vite" | "vite.js" => has("build").then_some("vite build"),
        "next" => has("build").then_some("next build"),
        "webpack" | "webpack.js" => (!has("serve")).then_some("webpack build"),
        "jest" | "jest.js" => Some("jest tests"),
        "vitest" | "vitest.mjs" => has("run").then_some("vitest tests"),
        "esbuild" => Some("esbuild build"),
        _ => None,
    }
}

pub fn agent_name(exe: &str, cmd: &str) -> Option<&'static str> {
    match exe {
        "claude.exe" => Some("Claude"),
        "codex.exe" => Some("Codex"),
        "cursor.exe" => Some("Cursor"),
        "antigravity.exe" | "antigravity ide.exe" => Some("Antigravity"),
        "windsurf.exe" => Some("Windsurf"),
        "gemini.exe" => Some("Gemini"),
        "opencode.exe" => Some("Opencode"),
        "node.exe" => {
            let c = cmd.to_ascii_lowercase().replace('\\', "/");
            if c.contains("claude-code") {
                Some("Claude")
            } else if c.contains("@openai/codex") {
                Some("Codex")
            } else if c.contains("gemini-cli") {
                Some("Gemini")
            } else {
                None
            }
        }
        _ => None,
    }
}

pub struct Proc {
    pub parent: u32,
    /// Lower-cased executable file name.
    pub exe: String,
}

const CANDIDATES: [&str; 24] = [
    "cargo.exe", "msbuild.exe", "ninja.exe", "make.exe", "nmake.exe", "mingw32-make.exe", "gcc.exe",
    "g++.exe", "clang.exe", "clang++.exe", "cl.exe", "cmake.exe", "dotnet.exe", "go.exe", "docker.exe",
    "flutter.exe", "pytest.exe", "python.exe", "python3.exe", "py.exe", "java.exe", "bun.exe", "node.exe",
    "tsc.exe",
];

/// Editors run these in the background all day; their builds are not an agent's work.
const BACKGROUND: [&str; 4] = ["rust-analyzer", "language_server", "gopls", "tsserver"];

/// Finds builds whose ancestor is an AI agent. `command` and `created` are looked up lazily.
pub fn find_builds(
    procs: &HashMap<u32, Proc>,
    command: &dyn Fn(u32) -> String,
    created: &dyn Fn(u32) -> u64,
) -> Vec<Build> {
    // Per agent, keep the outermost build step ("npm build" rather than the compiler under it).
    let mut best: HashMap<&'static str, (usize, &'static str)> = HashMap::new();
    let mut ids: Vec<&u32> = procs.keys().collect();
    ids.sort();
    for &pid in ids {
        let p = &procs[&pid];
        if !CANDIDATES.contains(&p.exe.as_str()) {
            continue;
        }
        let Some(tool) = classify_build(&p.exe, &command(pid)) else {
            continue;
        };
        let (mut child, mut parent, mut depth) = (pid, p.parent, 0usize);
        while depth < 16 {
            let Some(up) = procs.get(&parent) else { break };
            // A parent younger than its child means the process id was reused.
            let (born_parent, born_child) = (created(parent), created(child));
            if born_parent != 0 && born_child != 0 && born_parent > born_child {
                break;
            }
            if BACKGROUND.iter().any(|b| up.exe.starts_with(b)) {
                break;
            }
            let cmd = if up.exe == "node.exe" { command(parent) } else { String::new() };
            if let Some(agent) = agent_name(&up.exe, &cmd) {
                let entry = best.entry(agent).or_insert((depth, tool));
                if depth < entry.0 {
                    *entry = (depth, tool);
                }
                break;
            }
            child = parent;
            parent = up.parent;
            depth += 1;
        }
    }
    let mut out: Vec<Build> = best
        .into_iter()
        .map(|(agent, (_, tool))| Build { agent: agent.to_string(), tool: tool.to_string() })
        .collect();
    out.sort_by(|a, b| a.agent.cmp(&b.agent));
    out
}

#[cfg(windows)]
pub fn scan_builds() -> Vec<Build> {
    use std::cell::RefCell;
    use std::ffi::c_void;

    use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::core::{s, w};

    type Query = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;

    let mut procs = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return Vec::new();
        };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut entry).is_ok();
        while ok {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            procs.insert(entry.th32ProcessID, Proc { parent: entry.th32ParentProcessID, exe });
            ok = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }

    let query: Option<Query> = unsafe {
        GetModuleHandleW(w!("ntdll.dll"))
            .ok()
            .and_then(|m| GetProcAddress(m, s!("NtQueryInformationProcess")))
            .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(f))
    };
    let commands: RefCell<HashMap<u32, String>> = RefCell::default();
    let command = |pid: u32| -> String {
        if let Some(c) = commands.borrow().get(&pid) {
            return c.clone();
        }
        const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
        let mut text = String::new();
        if let Some(query) = query
            && let Ok(h) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        {
            let mut buf = vec![0u64; 8192];
            let mut needed = 0u32;
            let status = unsafe {
                query(h, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), 65536, &mut needed)
            };
            if status >= 0 {
                // UNICODE_STRING { u16 Length, u16 MaximumLength, PWSTR Buffer }
                let base = buf.as_ptr().cast::<u8>();
                unsafe {
                    let bytes = usize::from(*base.cast::<u16>());
                    let ptr = *base.add(size_of::<usize>()).cast::<*const u16>();
                    if !ptr.is_null() {
                        text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, bytes / 2));
                    }
                }
            }
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        commands.borrow_mut().insert(pid, text.clone());
        text
    };
    let created = |pid: u32| -> u64 {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return 0;
            };
            let (mut born, mut exit, mut kernel, mut user) =
                (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
            let ok = GetProcessTimes(h, &mut born, &mut exit, &mut kernel, &mut user).is_ok();
            let _ = CloseHandle(h);
            if ok { (u64::from(born.dwHighDateTime) << 32) | u64::from(born.dwLowDateTime) } else { 0 }
        }
    };
    find_builds(&procs, &command, &created)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_builds_but_not_dev_servers() {
        assert_eq!(classify_build("cargo.exe", "cargo build --release"), Some("cargo build"));
        assert_eq!(classify_build("cargo.exe", "cargo run"), None);
        let npm = r#""C:\Program Files\nodejs\node.exe" "C:\Program Files\nodejs\node_modules\npm\bin\npm-cli.js" run build"#;
        assert_eq!(classify_build("node.exe", npm), Some("npm build"));
        assert_eq!(classify_build("node.exe", "node C:/p/node_modules/vite/bin/vite.js"), None);
        assert_eq!(classify_build("node.exe", "node tsc --watch"), None);
    }

    #[test]
    fn attributes_a_build_to_the_agent_above_it() {
        let p = |parent, exe: &str| Proc { parent, exe: exe.to_string() };
        let procs = HashMap::from([
            (1, p(0, "claude.exe")),
            (2, p(1, "bash.exe")),
            (3, p(2, "cargo.exe")),
            (4, p(0, "antigravity ide.exe")),
            (5, p(4, "rust-analyzer.exe")),
            (6, p(5, "cargo.exe")),
        ]);
        let found = find_builds(&procs, &|_| "cargo check".to_string(), &|_| 0);
        assert_eq!(found, vec![Build { agent: "Claude".into(), tool: "cargo build".into() }]);
    }

    fn report<'a>(session: &'a str, project: &'a str) -> Report<'a> {
        Report { name: "claude", session, project, building: false, message: "" }
    }

    #[test]
    fn waiting_outranks_a_build_and_a_finished_build_says_done() {
        let mut board = AgentBoard::default();
        let build = Build { agent: "Claude".into(), tool: "cargo build".into() };
        board.set_builds(vec![build], 100);
        assert_eq!(board.capsules()[0].label, "Building");
        board.hook_event(report("a", "island"), AgentState::Waiting, 101);
        assert_eq!(board.capsules().len(), 1);
        assert_eq!(board.capsules()[0].label, "Needs you");
        board.hooks.clear();
        board.set_builds(Vec::new(), 110);
        assert_eq!(board.capsules()[0].label, "Done");
        board.expire(130);
        assert!(board.capsules().is_empty());
    }

    #[test]
    fn sessions_do_not_overwrite_each_other() {
        let mut board = AgentBoard::default();
        board.hook_event(report("a", "alpha"), AgentState::Waiting, 100);
        board.hook_event(report("b", "beta"), AgentState::Working, 101);
        board.hook_event(report("b", "elsewhere"), AgentState::Working, 102);
        let capsules = board.capsules();
        assert_eq!(capsules.len(), 2);
        assert_eq!((capsules[0].project.as_str(), capsules[0].label.as_str()), ("alpha", "Needs you"));
        assert_eq!((capsules[1].project.as_str(), capsules[1].label.as_str()), ("beta", "Working"));
        // A build goes to the session that is working, not the one asking.
        board.set_builds(vec![Build { agent: "Claude".into(), tool: "cargo test".into() }], 103);
        let capsules = board.capsules();
        assert_eq!(capsules[0].label, "Needs you");
        assert_eq!(capsules[1].label, "Testing");
        board.end_session("Claude", "a");
        assert_eq!(board.capsules().len(), 1);
        board.dismiss("claude/b");
        assert!(board.capsules().is_empty());
    }

    #[test]
    fn an_approved_build_replaces_the_question() {
        let mut board = AgentBoard::default();
        board.hook_event(report("a", "alpha"), AgentState::Waiting, 100);
        board.set_builds(vec![Build { agent: "Claude".into(), tool: "cargo build".into() }], 104);
        assert_eq!(board.capsules()[0].label, "Building");
    }
}
