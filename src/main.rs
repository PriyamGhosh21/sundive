#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod alerts;
mod approvals;
mod assistant;
mod mcp;
mod connect;
mod app_state;
mod categorize;
mod clipboard;
mod cursor;
mod feeds;
mod ipc;
mod island;
mod keylight;
mod media;
mod meeting;
mod model;
mod noise;
mod notify;
mod picture;
mod pilot;
mod player;
mod voice;
mod speech;
mod shelf;
mod store;
mod system;
mod todo;
mod tracker;
mod usage;
mod watch;
mod windows_shell;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use http::Response;
use serde::Deserialize;
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};
use wry::{WebContext, WebView, WebViewBuilder};

use crate::app_state::AppState;
use crate::clipboard::History;
use crate::feeds::{CalendarState, Feeds, WeatherState};
use crate::ipc::{IpcCommand, IpcRequest};
use crate::island::{Island, IslandEvent, Live};
use crate::media::{MediaCmd, MediaInfo};
use crate::noise::Noise;
use crate::system::{System, SystemCmd, SystemInfo};
use crate::model::{AgentState, Category, IslandMode, IslandPhase, NoiseKind, SiteRuleAction};

#[derive(Debug)]
enum UserEvent {
    Tick,
    ActivitySample(tracker::ForegroundSample),
    Ipc(IpcCommand, std::sync::mpsc::Sender<String>),
    Ask(u64, Box<approvals::Request>, std::sync::mpsc::Sender<String>),
    AskGone(u64),
    Ai(u64, Result<String, String>),
    Pilot(u64, pilot::Update),
    Voice(u64, voice::Heard),
    /// The chosen model's reading of a list: the words, whether spoken, and its reply.
    TodoRead(String, bool, Result<String, String>),
    Meeting(meeting::News),
    HotkeyVoice,
    Island(isize, IslandEvent),
    DashboardUiMsg(String),
    /// The music window was closed with nothing playing.
    PlayerIdle,
    TrayMenu(String),
    HotkeyToggle,
    Media(Option<MediaInfo>),
    Builds(Vec<agents::Build>),
    System(SystemInfo),
    /// Windows refused a toggle: the settings page that can do it.
    SystemBlocked(&'static str),
    Clipboard(History),
    Shelf(shelf::Shelf),
    /// What the file picker came back with.
    Chosen(Vec<String>),
    Weather(Arc<WeatherState>),
    Calendar(Arc<CalendarState>),
    Watch(watch::Change),
    Notice(notify::Notice),
    Tokens(Option<usage::Tokens>),
    KeyboardLight(Result<bool, bool>),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum UiMessage {
    Ready,
    SetPhase { phase: IslandPhase },
    StartFocus { minutes: u32, task: Option<String>, #[serde(default)] is_break: bool },
    TogglePause,
    FinishFocus,
    DismissNudge { allow_for_session: bool },
    DismissComplete,
    DismissAgent { id: String },
    Media { #[serde(skip)] cmd: MediaCmd },
    SetTask { task: String },
    SetOneThing { text: String },
    SetNoise { kind: NoiseKind, #[serde(default)] volume: Option<f32> },
    SetIslandMode { mode: IslandMode },
    UpdateSetting { key: String, value: serde_json::Value },
    UpsertRule { pattern: String, action: SiteRuleAction, #[serde(default)] category: Option<Category> },
    RemoveRule { pattern: String },
    AddPlan { date: String, start_minute: u16, duration_minutes: u16, title: String, category: Category },
    RemovePlan { id: String },
    ToggleConfirmDate { date: String },
    OpenDashboard { #[serde(default)] tab: Option<String> },
    OpenFocusSettings,
    OpenDataFolder,
    ExportCsv,
    ClearAllData,
    /// Show the YouTube Music window, playing `query` if one was asked for.
    Music { #[serde(default)] query: Option<String> },
    CloseMusic,
    SetPosition { x: i32, y: i32 },
    ResetPosition,
    AdjustFocus { remaining_secs: u32 },
    // The rest come only from the island, never from the dashboard page.
    #[serde(skip_deserializing)]
    System { cmd: SystemCmd },
    #[serde(skip_deserializing)]
    ClearClipboard,
    #[serde(skip_deserializing)]
    PinClip { id: u64 },
    #[serde(skip_deserializing)]
    RemoveClip { id: u64 },
    /// A link the user copied, opened from the clipboard page.
    #[serde(skip_deserializing)]
    OpenLink { url: String },
    #[serde(skip_deserializing)]
    AddFiles { paths: Vec<String> },
    #[serde(skip_deserializing)]
    ChooseFiles,
    #[serde(skip_deserializing)]
    OpenFile { path: String },
    #[serde(skip_deserializing)]
    ShowFile { path: String },
    #[serde(skip_deserializing)]
    RemoveFile { path: String },
    #[serde(skip_deserializing)]
    ClearFiles,
    /// Words typed into the to-do box, to be split into tasks.
    #[serde(skip_deserializing)]
    AddTodo { text: String },
    #[serde(skip_deserializing)]
    ToggleTodo { id: u64 },
    #[serde(skip_deserializing)]
    RemoveTodo { id: u64 },
    #[serde(skip_deserializing)]
    ClearDoneTodos,
    /// Listen for tasks to put on the list, or stop listening and use what was heard.
    #[serde(skip_deserializing)]
    DictateTodo,
    #[serde(skip_deserializing)]
    MeetingStart,
    #[serde(skip_deserializing)]
    MeetingStop,
    /// Puts the last meeting's action items on the to-do list.
    #[serde(skip_deserializing)]
    MeetingActions,
    #[serde(skip_deserializing)]
    OpenUrl { url: String },
    #[serde(skip_deserializing)]
    LockScreen,
    #[serde(skip_deserializing)]
    Screenshot,
    #[serde(skip_deserializing)]
    OpenApp { app_id: String },
    #[serde(skip_deserializing)]
    KeyboardLight,
    /// Only a click or key press on the island may answer an agent.
    #[serde(skip_deserializing)]
    Answer { id: u64, answer: approvals::Answer },
    #[serde(skip_deserializing)]
    AskAi { prompt: String },
    #[serde(skip_deserializing)]
    StopAi,
    #[serde(skip_deserializing)]
    ClearAi,
    /// The AI works the screen. Only a real click or key press on the island sends this.
    #[serde(skip_deserializing)]
    DoIt { task: String },
    /// Listen for a spoken task, or stop listening and use it. From the island's mic button.
    #[serde(skip_deserializing)]
    Voice,
    /// From Settings: say a sample in the picked voice.
    TryVoice,
    /// From Settings: the key goes to Windows Credential Manager and is never sent back.
    SetPilotKey { key: String },
    Quit,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        // The AI tool that screen control runs may carry the user's Sundive hooks. Its
        // steps are not another agent to show or to ask about.
        if std::env::var_os(pilot::QUIET).is_some() && matches!(args[0].as_str(), "hook" | "agent") {
            return;
        }
        // A hook talks through pipes and must print nothing but its answer.
        if args[0] == "hook" {
            return run_hook(args.get(1).map_or("claude", String::as_str));
        }
        if args[0] == "mcp" {
            return mcp::serve();
        }
        attach_console_if_needed();
        run_cli(&args);
        return;
    }

    run_gui();
}

#[cfg(windows)]
fn attach_console_if_needed() {
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(u32::MAX);
    }
}

#[cfg(not(windows))]
fn attach_console_if_needed() {}

fn run_hook(agent: &str) {
    let mut raw = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(std::io::stdin(), 16 << 20), &mut raw);
    let Ok(event) = serde_json::from_slice::<serde_json::Value>(&raw) else { return };
    match approvals::read_event(agent, &event) {
        approvals::Event::Ask(request) => {
            if let Some(answer) = ipc::ask(request)
                && let Some(output) = approvals::hook_output(&event, &answer)
            {
                println!("{output}");
            }
        }
        approvals::Event::Resolved { session, key } => {
            let _ = ipc::send_cli_command(&IpcCommand::Resolved { session, key });
        }
        approvals::Event::Ignore => {}
    }
}

fn run_cli(args: &[String]) {
    let cmd = match args.first().map(String::as_str) {
        Some(verb @ ("connect" | "disconnect")) => {
            let agent = args.get(1).map_or("", String::as_str);
            return match connect::run(agent, verb == "connect") {
                Ok(message) => println!("{message}"),
                Err(message) => eprintln!("{message}"),
            };
        }
        Some("agent") => {
            let building = args.get(1).is_some_and(|a| a == "build") || args.iter().any(|a| a == "--building");
            let name = flag_value(args, "--name").unwrap_or_else(|| "agent".into());
            // `--hook`: the agent pipes in a description of the session on standard input.
            let (session, project) = if args.iter().any(|a| a == "--hook") {
                read_hook_input()
            } else {
                let flag = |f| flag_value(args, f).unwrap_or_default();
                (flag("--session"), flag("--project"))
            };
            if args.get(1).is_some_and(|a| a == "end") {
                return send(IpcCommand::AgentEnd { name, session });
            }
            let action = match args.get(1).map(String::as_str) {
                Some("start") | Some("working") | Some("build") => AgentState::Working,
                Some("waiting") => AgentState::Waiting,
                Some("done") => AgentState::Done,
                _ => {
                    eprintln!("Usage: sundive agent <start|build|waiting|done|end> [--name NAME] [--message TEXT] [--hook]");
                    return;
                }
            };
            let message = flag_value(args, "--message").unwrap_or_default();
            IpcCommand::Agent {
                action,
                name,
                message,
                building,
                session,
                project,
            }
        }
        Some("usage") => {
            // `--statusline`: Claude Code pipes its status line data in and shows what is printed.
            if args.iter().any(|a| a == "--statusline") {
                return report_statusline();
            }
            let Some(percent) = flag_value(args, "--percent").and_then(|s| s.parse::<f64>().ok()) else {
                eprintln!("Usage: sundive usage --percent N [--name NAME] [--window 5-hour|Weekly] [--resets-at EPOCH] | --statusline");
                return;
            };
            IpcCommand::Usage {
                name: flag_value(args, "--name").unwrap_or_else(|| "Claude".into()),
                windows: vec![usage::UsageWindow {
                    label: flag_value(args, "--window").unwrap_or_else(|| "5-hour".into()).chars().take(12).collect(),
                    percent: percent.round().clamp(0.0, 100.0) as u8,
                    resets_at: flag_value(args, "--resets-at").and_then(|s| s.parse().ok()),
                }],
            }
        }
        Some("status") => IpcCommand::Status,
        Some("toggle") => IpcCommand::ToggleIsland,
        Some("open") => IpcCommand::OpenDashboard,
        Some("focus") => match args.get(1).map(String::as_str) {
            Some("start") => IpcCommand::FocusStart {
                minutes: flag_value(args, "--minutes")
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(25),
                task: flag_value(args, "--task"),
            },
            Some("toggle") => IpcCommand::FocusToggle,
            Some("stop") => IpcCommand::FocusStop,
            _ => {
                eprintln!("Usage: sundive focus <start|toggle|stop> [--minutes N] [--task TEXT]");
                return;
            }
        },
        _ => {
            println!("Sundive for Windows");
            println!("  sundive                                   Launch Dynamic Island");
            println!("  sundive agent <start|build|waiting|done>  Notify island from scripts/AI agents");
            println!("  sundive focus <start|toggle|stop>         Control focus timer");
            println!("  sundive status [--json]                   Print today's local summary");
            println!("  sundive toggle                            Expand or collapse island");
            println!("  sundive open                              Open companion dashboard");
            println!("  sundive connect <claude|codex>            Answer permission prompts from the island");
            println!("  sundive disconnect <claude|codex>         Undo that");
            println!("  sundive mcp                               Let an AI tool control Sundive");
            return;
        }
    };

    send(cmd);
}

fn report_statusline() {
    let mut raw = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(std::io::stdin(), 1 << 20), &mut raw);
    let windows = usage::from_statusline(&raw);
    if windows.is_empty() {
        return println!("Sundive · no limit data yet");
    }
    let parts: Vec<String> = windows.iter().map(|w| format!("{} {}%", w.label, w.percent)).collect();
    println!("{}", parts.join(" · "));
    let _ = ipc::send_cli_command(&IpcCommand::Usage { name: "Claude".into(), windows });
}

/// The session id and folder name from the JSON a Claude Code hook receives. Nothing else is kept.
fn read_hook_input() -> (String, String) {
    #[derive(Deserialize, Default)]
    struct Input {
        #[serde(default)]
        session_id: String,
        #[serde(default)]
        cwd: String,
    }
    let mut raw = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(std::io::stdin(), 16 << 20), &mut raw);
    let input: Input = serde_json::from_slice(&raw).unwrap_or_default();
    let project = input.cwd.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or_default();
    (input.session_id, project.to_string())
}

fn send(cmd: IpcCommand) {
    match ipc::send_cli_command(&cmd) {
        Ok(reply) => println!("{reply}"),
        Err(err) => {
            if matches!(cmd, IpcCommand::Status) {
                let state = AppState::load(store::default_data_dir());
                let snap = state.snapshot();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "running": false,
                        "today_tracked_secs": snap.today.tracked_secs,
                        "today_deep_secs": snap.today.productive_secs,
                        "flow_score": snap.today.flow_score,
                        "streak_days": snap.today.streak_days,
                        "top_apps": snap.today.top_apps,
                    }))
                    .unwrap_or_default()
                );
            } else {
                eprintln!("{err}");
            }
        }
    }
}

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn run_gui() {
    if windows_shell::already_running() {
        let _ = ipc::send_cli_command(&IpcCommand::OpenDashboard);
        return;
    }
    let data_dir = store::default_data_dir();
    let mut initial_state = AppState::load(data_dir);
    initial_state.a11y = windows_shell::read_system_a11y();
    if initial_state.data.settings.launch_at_startup {
        let _ = windows_shell::set_launch_at_startup(true);
    }
    let detect_builds = Arc::new(AtomicBool::new(initial_state.data.settings.detect_builds));
    let shared_state = Arc::new(Mutex::new(initial_state));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy: EventLoopProxy<UserEvent> = event_loop.create_proxy();

    let island_proxy = proxy.clone();
    let island = Island::new(move |hwnd, event| {
        let _ = island_proxy.send_event(UserEvent::Island(hwnd, event));
    })
    .expect("Failed to initialise Direct2D for the island");

    // Pre-build native Windows tray icon & menu
    let tray_menu = build_tray_menu();
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
        let _ = menu_proxy.send_event(UserEvent::TrayMenu(ev.id().0.clone()));
    })));

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("Sundive · Focus & Time Tracker")
        .with_icon(build_app_icon())
        .build()
        .ok();

    // Background 1-second timer + periodic system theme/a11y check
    let tick_proxy = proxy.clone();
    thread::Builder::new()
        .name("dayglass-tick".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_secs(1));
            if tick_proxy.send_event(UserEvent::Tick).is_err() {
                break;
            }
        })
        .ok();

    // Background Win32 foreground activity tracker (every 2 seconds)
    let track_proxy = proxy.clone();
    thread::Builder::new()
        .name("dayglass-tracker".into())
        .spawn(move || loop {
            if let Some(sample) = tracker::sample_foreground() {
                if track_proxy.send_event(UserEvent::ActivitySample(sample)).is_err() {
                    break;
                }
            }
            thread::sleep(Duration::from_secs(2));
        })
        .ok();

    // Looks for builds started by AI agents
    let build_proxy = proxy.clone();
    let scan_enabled = detect_builds.clone();
    thread::Builder::new()
        .name("dayglass-builds".into())
        .spawn(move || loop {
            let found = if scan_enabled.load(Ordering::Relaxed) { agents::scan_builds() } else { Vec::new() };
            if build_proxy.send_event(UserEvent::Builds(found)).is_err() {
                break;
            }
            thread::sleep(Duration::from_secs(2));
        })
        .ok();

    // Now playing
    let media_proxy = proxy.clone();
    let media_control = media::spawn(move |info| {
        let _ = media_proxy.send_event(UserEvent::Media(info));
    });

    // Localhost loopback IPC server for CLI / AI agent hooks
    let (ipc_tx, ipc_rx) = std::sync::mpsc::channel::<IpcRequest>();
    ipc::spawn_ipc_server(ipc_tx);
    let ipc_proxy = proxy.clone();
    thread::Builder::new()
        .name("dayglass-ipc-fwd".into())
        .spawn(move || {
            for request in ipc_rx {
                let event = match request {
                    IpcRequest::Command(cmd, reply_tx) => UserEvent::Ipc(cmd, reply_tx),
                    IpcRequest::Ask(id, request, reply_tx) => UserEvent::Ask(id, request, reply_tx),
                    IpcRequest::AskGone(id) => UserEvent::AskGone(id),
                };
                if ipc_proxy.send_event(event).is_err() {
                    break;
                }
            }
        })
        .ok();

    // Global hotkeys Ctrl+Alt+D and Ctrl+Alt+V
    let hk_proxy = proxy.clone();
    windows_shell::spawn_global_hotkey(move |voice| {
        let _ = hk_proxy.send_event(if voice { UserEvent::HotkeyVoice } else { UserEvent::HotkeyToggle });
    });

    let system_proxy = proxy.clone();
    let blocked_proxy = proxy.clone();
    let system = System::spawn(
        move |info| {
            let _ = system_proxy.send_event(UserEvent::System(info));
        },
        move |page| {
            let _ = blocked_proxy.send_event(UserEvent::SystemBlocked(page));
        },
    );
    let clipboard_proxy = proxy.clone();
    let history_on = shared_state.lock().unwrap().data.settings.clipboard_history;
    let clipboard = clipboard::spawn(history_on, move |history| {
        let _ = clipboard_proxy.send_event(UserEvent::Clipboard(history));
    });
    let shelf_proxy = proxy.clone();
    let shelf = shelf::spawn(move |shelf| {
        let _ = shelf_proxy.send_event(UserEvent::Shelf(shelf));
    });
    // A run that ended badly may have left Sundive's pointers on; this puts them right.
    let pointer = cursor::Pointer::new(shared_state.lock().unwrap().data_dir.clone());
    let crashed = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        cursor::restore_after_crash();
        crashed(info);
    }));
    let watch_proxy = proxy.clone();
    watch::spawn(move |change| {
        let _ = watch_proxy.send_event(UserEvent::Watch(change));
    });
    let notice_proxy = proxy.clone();
    let notifications = notify::Notifications::spawn(move |notice| {
        let _ = notice_proxy.send_event(UserEvent::Notice(notice));
    });
    let tokens_proxy = proxy.clone();
    let usage_scan = usage::Scanner::spawn(move |tokens| {
        let _ = tokens_proxy.send_event(UserEvent::Tokens(tokens));
    });
    let weather_proxy = proxy.clone();
    let calendar_proxy = proxy.clone();
    let feeds = Feeds::spawn(
        move |weather| {
            let _ = weather_proxy.send_event(UserEvent::Weather(weather));
        },
        move |calendar| {
            let _ = calendar_proxy.send_event(UserEvent::Calendar(calendar));
        },
    );

    let last_meeting = meeting::latest(&shared_state.lock().unwrap().data_dir.join("meetings")).map(Arc::new);
    let mut app = App {
        state: shared_state,
        island,
        dashboard: None,
        player: None,
        pending_tab: None,
        live: Live { meeting: Arc::new(meeting::View { notes: last_meeting, ..Default::default() }), ..Live::default() },
        media_control,
        system,
        clipboard,
        shelf,
        shelf_sent: Vec::new(),
        shelf_open: false,
        choosing: false,
        pointer,
        feeds,
        notifications,
        usage_scan,
        approvals: approvals::Queue::default(),
        assistant: assistant::Assistant::default(),
        pilot: pilot::Pilot::default(),
        voice: None,
        voice_run: 0,
        dictating: false,
        meeting: None,
        conversation: false,
        power: Default::default(),
        noise: Noise::default(),
        detect_builds,
        proxy,
    };
    let mut tick_counter: u64 = 0;

    event_loop.run(move |event, elwt, control_flow| {
        let _ = &tray_icon;
        let mut quit = false;
        match event {
            Event::NewEvents(StartCause::Init) => app.refresh(),
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                // Closing really closes: the web view and its processes go away until asked for again.
                if app.dashboard.as_ref().is_some_and(|d| d.window.id() == window_id) {
                    app.dashboard = None;
                }
                // Music carries on out of sight; a silent player is let go.
                if let Some(player) = app.player.as_ref().filter(|p| p.is(window_id)) {
                    let proxy = app.proxy.clone();
                    player.hide(move |playing| {
                        if !playing {
                            let _ = proxy.send_event(UserEvent::PlayerIdle);
                        }
                    });
                }
            }
            Event::UserEvent(ev) => match ev {
                UserEvent::PlayerIdle => {
                    // Unless it was brought back in the meantime.
                    if app.player.as_ref().is_some_and(|p| p.hidden()) {
                        app.player = None;
                        app.live.player = false;
                        app.refresh_island();
                    }
                }
                UserEvent::Tick => {
                    let now = chrono::Local::now().timestamp();
                    let reset = app.live.usage.limits.iter().any(|(_, w)| w.iter().any(|w| w.resets_at.is_some_and(|at| at <= now)));
                    if reset {
                        Arc::make_mut(&mut app.live.usage).expire(now);
                    }
                    tick_counter += 1;
                    let (changed, due) = {
                        let mut guard = app.state.lock().unwrap();
                        let mut dirty = guard.tick_1s();
                        if tick_counter % 2 == 0 {
                            let fresh = windows_shell::read_system_a11y();
                            if fresh.dark_mode != guard.a11y.dark_mode
                                || fresh.reduce_motion != guard.a11y.reduce_motion
                                || fresh.high_contrast != guard.a11y.high_contrast
                                || fresh.reduce_transparency != guard.a11y.reduce_transparency
                                || fresh.fullscreen_active != guard.a11y.fullscreen_active
                            {
                                if let Some(d) = &app.dashboard
                                    && let Some(h) = windows_shell::hwnd_from_window(&d.window)
                                {
                                    windows_shell::apply_dashboard_chrome(h, fresh.dark_mode);
                                }
                                guard.a11y = fresh;
                                dirty = true;
                            }
                        }
                        (dirty, std::mem::take(&mut guard.reminders))
                    };
                    if !due.is_empty() {
                        app.island.show_alert(alerts::reminder(&due));
                        // Not into an open microphone, which would hear it.
                        if app.voice.is_none() {
                            app.speak(&format!("Reminder: {}", due.join(", and ")));
                        }
                    }
                    app.island.keep_topmost();
                    if changed {
                        app.refresh();
                    } else if app.live.meeting.stage == meeting::Stage::Recording {
                        // The meeting's clock moves on.
                        app.refresh_island();
                    }
                }
                UserEvent::Island(hwnd, event) => {
                    for msg in app.island.handle(hwnd, event) {
                        quit |= app.apply(msg, elwt);
                    }
                }
                UserEvent::ActivitySample(sample) => {
                    let exe = sample.exe_name.to_ascii_lowercase();
                    let is_self = exe.contains("sundive") || exe.contains("dayglass-win");
                    if !is_self {
                        let is_idle = sample.idle_secs >= 180;
                        let mut guard = app.state.lock().unwrap();
                        let classified = categorize::classify(
                            &sample.exe_name,
                            &sample.window_title,
                            &guard.data.settings.rules,
                        );
                        guard.record_activity(classified, 2, is_idle);
                        drop(guard);
                        if tick_counter % 2 == 0 {
                            app.refresh();
                        }
                    }
                }
                UserEvent::Media(info) => {
                    app.live.media = info;
                    app.refresh_island();
                }
                UserEvent::System(info) => {
                    app.live.system = Arc::new(info);
                    app.refresh_island();
                }
                UserEvent::SystemBlocked(page) => {
                    app.state.lock().unwrap().phase = IslandPhase::Compact;
                    windows_shell::open_uri(page);
                    app.refresh_island();
                }
                UserEvent::Clipboard(history) => {
                    app.live.clipboard = history;
                    app.refresh_island();
                }
                UserEvent::Shelf(shelf) => {
                    app.live.shelf = shelf;
                    app.refresh_island();
                }
                UserEvent::Chosen(paths) => {
                    app.choosing = false;
                    if !paths.is_empty() {
                        app.island.show_page(island::scene::Page::Files);
                        let mut guard = app.state.lock().unwrap();
                        guard.change_shelf(|list| shelf::add(list, &paths));
                        guard.phase = IslandPhase::Full;
                        drop(guard);
                        app.refresh();
                    }
                }
                UserEvent::Watch(change) => {
                    let settings = app.state.lock().unwrap().data.settings.clone();
                    let card = match change {
                        watch::Change::Caps(on) => settings.caps_lock_hud.then(|| alerts::caps_lock(on)),
                        watch::Change::Power(charge, plugged) => {
                            app.power.read(charge, plugged, settings.battery_hud, settings.full_charge_card)
                        }
                    };
                    if let Some(card) = card {
                        app.island.show_alert(card);
                    }
                }
                UserEvent::Notice(n) => {
                    if app.state.lock().unwrap().data.settings.notification_cards {
                        app.island.show_alert(alerts::notification(&n.app, &n.app_id, &n.title, &n.body));
                    }
                }
                UserEvent::Tokens(tokens) => {
                    if app.live.usage.tokens != tokens {
                        Arc::make_mut(&mut app.live.usage).tokens = tokens;
                        app.refresh_island();
                    }
                }
                UserEvent::KeyboardLight(result) => app.island.show_alert(alerts::keyboard_light(result)),
                UserEvent::Weather(weather) => {
                    app.live.weather = weather;
                    app.refresh_island();
                }
                UserEvent::Calendar(events) => {
                    app.live.events = events;
                    app.refresh_island();
                }
                UserEvent::Builds(found) => {
                    let changed = app.state.lock().unwrap().agents.set_builds(found, chrono::Local::now().timestamp());
                    if changed {
                        app.refresh();
                    }
                }
                UserEvent::HotkeyVoice => app.toggle_voice(),
                UserEvent::TodoRead(words, spoken, reply) => app.todos_read(&words, spoken, reply),
                UserEvent::Meeting(news) => app.meeting_news(news),
                UserEvent::Voice(run, heard) => {
                    if run == app.voice_run {
                        quit |= app.voice_heard(heard, elwt);
                    }
                }
                UserEvent::HotkeyToggle => {
                    for msg in app.island.toggle_from_keyboard() {
                        quit |= app.apply(msg, elwt);
                    }
                }
                UserEvent::TrayMenu(id) => {
                    let message = match id.as_str() {
                        "open_today" => Some(UiMessage::OpenDashboard { tab: Some("today".into()) }),
                        "open_settings" => Some(UiMessage::OpenDashboard { tab: Some("settings".into()) }),
                        "focus_25" => Some(UiMessage::StartFocus { minutes: 25, task: None, is_break: false }),
                        "focus_50" => Some(UiMessage::StartFocus { minutes: 50, task: None, is_break: false }),
                        "toggle_pause" => Some(UiMessage::TogglePause),
                        "reset_position" => Some(UiMessage::ResetPosition),
                        "toggle_mode" => {
                            let mode = app.state.lock().unwrap().data.settings.island_mode;
                            let next = if mode == IslandMode::Notch { IslandMode::Pill } else { IslandMode::Notch };
                            Some(UiMessage::SetIslandMode { mode: next })
                        }
                        "quit" => Some(UiMessage::Quit),
                        _ => None,
                    };
                    if let Some(msg) = message {
                        quit |= app.apply(msg, elwt);
                    }
                }
                UserEvent::Ai(run, result) => {
                    if run == app.assistant.run {
                        app.ai_finished(result);
                    }
                }
                UserEvent::Pilot(run, update) => {
                    if run == app.pilot.run {
                        app.pilot_update(update);
                    }
                }
                UserEvent::Ask(id, request, reply_tx) => {
                    app.approvals.add(id, *request, reply_tx);
                    app.show_asks();
                }
                UserEvent::AskGone(id) => {
                    if app.approvals.gone(id) {
                        app.show_asks();
                    }
                }
                UserEvent::Ipc(cmd, reply_tx) => {
                    let reply = app.command(cmd, elwt);
                    let _ = reply_tx.send(reply);
                    app.refresh();
                }
                UserEvent::DashboardUiMsg(raw) => {
                    if let Ok(msg) = serde_json::from_str::<UiMessage>(&raw) {
                        quit |= app.apply(msg, elwt);
                    }
                }
            },
            _ => {}
        }
        for msg in app.island.tick() {
            quit |= app.apply(msg, elwt);
        }
        if app.approvals.expire() {
            app.show_asks();
        }
        *control_flow = match app.island.next_deadline() {
            _ if quit => {
                app.pointer.restore();
                app.island.shut_down();
                ControlFlow::Exit
            }
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        };
    });
}

struct Dashboard {
    // Declared first so the web view is dropped before its window.
    view: WebView,
    window: Window,
    // Browser data goes with the app's own, not beside a program that may sit in a read-only folder.
    _context: WebContext,
}

struct App {
    state: Arc<Mutex<AppState>>,
    island: Island,
    dashboard: Option<Dashboard>,
    pending_tab: Option<String>,
    player: Option<player::Player>,
    live: Live,
    media_control: std::sync::mpsc::Sender<MediaCmd>,
    system: System,
    clipboard: clipboard::Control,
    /// Where the shelf's paths go to be read, the last ones sent, and whether it was on show.
    shelf: std::sync::mpsc::Sender<Vec<String>>,
    shelf_sent: Vec<String>,
    shelf_open: bool,
    /// The file picker is up.
    choosing: bool,
    pointer: cursor::Pointer,
    feeds: Feeds,
    notifications: notify::Notifications,
    usage_scan: usage::Scanner,
    approvals: approvals::Queue,
    assistant: assistant::Assistant,
    pilot: pilot::Pilot,
    /// Set while the microphone is being listened to or written down.
    voice: Option<voice::Listener>,
    voice_run: u64,
    /// The words being listened for are tasks for the list.
    dictating: bool,
    meeting: Option<meeting::Meeting>,
    /// A spoken task is running, and another will be listened for when it ends.
    conversation: bool,
    power: alerts::Power,
    noise: Noise,
    detect_builds: Arc<AtomicBool>,
    proxy: EventLoopProxy<UserEvent>,
}

impl App {
    /// Redraws the island and, when it is open, the dashboard.
    fn refresh(&mut self) {
        self.refresh_island();
        self.push_dashboard();
    }

    fn refresh_island(&mut self) {
        let (model, noise, volume) = {
            let state = self.state.lock().unwrap();
            let settings = &state.data.settings;
            let paused = state.live_focus.as_ref().is_some_and(|s| s.paused);
            let noise = if paused { NoiseKind::Off } else { settings.ambient_noise };
            self.detect_builds.store(settings.detect_builds, Ordering::Relaxed);
            self.clipboard.set_enabled(settings.clipboard_history);
            self.pointer.configure(settings.pointer_on.then(|| cursor::config(settings)));
            // Read again each time the menu opens: files may have moved or changed.
            let full = state.phase == IslandPhase::Full;
            if self.shelf_sent != settings.shelf || (full && !self.shelf_open) {
                self.shelf_sent.clone_from(&settings.shelf);
                let _ = self.shelf.send(settings.shelf.clone());
            }
            self.shelf_open = full;
            self.feeds.configure(&settings.weather_city, &settings.calendar_url);
            let open = matches!(state.phase, IslandPhase::Expanded | IslandPhase::Full);
            // A summary in the closed bar needs readings too, only less often.
            let home = island::scene::home_of(&settings);
            let summed = matches!(home, island::scene::Card::Controls | island::scene::Card::System);
            self.system.watch(match () {
                _ if open => system::Watch::Fast,
                _ if summed => system::Watch::Slow,
                _ => system::Watch::Off,
            });
            self.usage_scan.watch(open || home == island::scene::Card::Agents);
            self.notifications.set_enabled(settings.notification_cards);
            (state.island_model(&self.live), noise, settings.ambient_volume)
        };
        self.noise.set(noise, volume);
        for msg in self.island.set_model(model) {
            // Only a task name can come back from a redraw.
            if let UiMessage::SetTask { task } = msg {
                self.state.lock().unwrap().set_task(&task);
                let _ = self.proxy.send_event(UserEvent::Tick);
            }
        }
    }

    fn ai_finished(&mut self, result: Result<String, String>) {
        let failed = result.is_err();
        let reply = result.unwrap_or_else(|why| why);
        let talk = assistant::Talk { asked: self.live.ai.asked.clone(), reply, failed, ..Default::default() };
        // The card itself shows the reply; a closed island gets a short note.
        if self.state.lock().unwrap().phase == IslandPhase::Compact {
            let title = if failed { "AI request failed" } else { "AI replied" };
            let first = talk.reply.lines().next().unwrap_or_default().to_string();
            self.island.show_alert(alerts::notification("Ask AI", "", title, &first));
        }
        self.live.ai = Arc::new(talk);
        self.refresh();
    }

    /// News from the task that is working the screen.
    fn pilot_update(&mut self, update: pilot::Update) {
        match update {
            pilot::Update::Log { text, last } => {
                self.live.ai = Arc::new(assistant::Talk { reply: text, ..(*self.live.ai).clone() });
                self.pilot_capsule(model::AgentState::Working, &last);
            }
            pilot::Update::Tuck => self.state.lock().unwrap().phase = IslandPhase::Compact,
            pilot::Update::Say(words) => {
                if self.conversation {
                    self.speak(&words);
                }
                return;
            }
            pilot::Update::Confirm { id, request, reply } => {
                if self.conversation {
                    self.speak("I need your permission. Please click Allow or Deny.");
                }
                self.approvals.add(id, *request, reply);
                self.show_asks();
            }
            pilot::Update::Finished(result) => {
                let failed = result.is_err();
                let said = match &result {
                    Ok(answer) => answer.clone(),
                    Err(why) => why.clone(),
                };
                self.pilot_capsule(model::AgentState::Done, if failed { "Stopped" } else { "Finished" });
                // A question still on the island belongs to a task that has ended.
                if self.approvals.resolved(pilot::SESSION, None) {
                    self.show_asks();
                }
                self.ai_finished(result);
                if failed {
                    if self.conversation {
                        let stopped = said.starts_with("Stopped");
                        self.speak(&if stopped { "Stopped.".to_string() } else { format!("Sorry. {said}") });
                    }
                    self.conversation = false;
                } else {
                    self.follow_up(&said);
                }
                return;
            }
        }
        self.refresh();
    }

    fn pilot_capsule(&mut self, state: model::AgentState, message: &str) {
        let report = agents::Report { name: pilot::NAME, session: pilot::SESSION, project: "", building: false, message };
        self.state.lock().unwrap().handle_agent(state, report);
    }

    /// Whether to answer aloud; also hands the voice picked in Settings to the speaker.
    fn speaks(&self) -> bool {
        let g = self.state.lock().unwrap();
        speech::choose(&g.data.settings.voice);
        g.data.settings.voice_replies
    }

    /// Says it aloud, if the user wants spoken replies.
    fn speak(&self, words: &str) {
        // In a meeting everyone would hear it.
        if self.speaks() && self.meeting.is_none() {
            speech::say(words);
        }
    }

    /// Starts listening for a task; pressed again, takes what has been said so far.
    fn toggle_voice(&mut self) {
        match &self.voice {
            // Pressed while it is still talking: stop talking and listen now.
            Some(_) if self.live.ai.mic == assistant::Mic::Speaking => speech::hush(),
            Some(listener) => listener.finish(),
            None => {
                // The key interrupts whatever is being said.
                speech::hush();
                self.dictating = false;
                self.start_listening(false, "Yes?");
            }
        }
    }

    /// `again` is the turn after a spoken task has finished.
    fn start_listening(&mut self, again: bool, greeting: &str) {
        let set_up = {
            let g = self.state.lock().unwrap();
            let s = &g.data.settings;
            pilot::ready(&s.pilot_url, &s.pilot_model)
        };
        // Putting tasks on the list needs no model, only the transcriber.
        let problem = voice::missing()
            .or_else(|| (!set_up && !self.dictating).then(|| "Choose what Do it uses in Settings first".to_string()));
        if let Some(why) = problem {
            self.island.show_alert(alerts::notification("Voice", "", "Voice isn't ready", &why));
            return;
        }
        // A new spoken task replaces whatever was running.
        if !self.dictating {
            self.pilot.stop();
            self.pilot.run += 1;
            self.assistant.stop();
            self.assistant.run += 1;
        }
        self.voice_run += 1;
        let (run, proxy) = (self.voice_run, self.proxy.clone());
        // Tasks are listened for at once: a greeting would only be in the way.
        let greeting = (self.speaks() && !self.dictating && self.meeting.is_none()).then(|| greeting.to_string());
        let speaking = greeting.is_some();
        self.voice = Some(voice::listen(greeting, self.dictating, move |heard| {
            let _ = proxy.send_event(UserEvent::Voice(run, heard));
        }));
        // What the last task did stays on the card for when listening ends.
        let mic = if speaking { assistant::Mic::Speaking } else { assistant::Mic::Listening };
        self.set_mic(mic, again);
        self.refresh();
    }

    fn set_mic(&mut self, mic: assistant::Mic, again: bool) {
        let talk = Arc::make_mut(&mut self.live.ai);
        (talk.mic, talk.again, talk.level) = (mic, again, 0);
        // Dictating a list leaves a running task to carry on.
        if !self.dictating {
            talk.running = false;
        }
        talk.dictating = self.dictating && mic != assistant::Mic::Off;
    }

    fn stop_voice(&mut self) {
        speech::hush();
        self.conversation = false;
        self.dictating = false;
        if self.voice.take().is_some() {
            self.voice_run += 1;
            self.set_mic(assistant::Mic::Off, false);
            self.refresh();
        }
    }

    fn voice_heard(&mut self, heard: voice::Heard, elwt: &tao::event_loop::EventLoopWindowTarget<UserEvent>) -> bool {
        let again = self.live.ai.again;
        match heard {
            voice::Heard::Open => {
                self.set_mic(assistant::Mic::Listening, again);
                self.refresh();
            }
            voice::Heard::Level(level) => {
                // Rises at once, falls away gently.
                let talk = Arc::make_mut(&mut self.live.ai);
                talk.level = level.max((u16::from(talk.level) * 3 / 5) as u8);
                self.refresh_island();
            }
            voice::Heard::Writing => {
                self.set_mic(assistant::Mic::Writing, again);
                self.refresh();
            }
            voice::Heard::Done(said) => {
                self.voice = None;
                self.set_mic(assistant::Mic::Off, false);
                if std::mem::take(&mut self.dictating) {
                    match said {
                        Ok(words) if voice::is_goodbye(&words) => self.refresh(),
                        Ok(words) => self.add_todos(&words, true),
                        Err(why) => {
                            self.island.show_alert(alerts::notification("To-do", "", "Nothing added", &why));
                            self.refresh();
                        }
                    }
                    return false;
                }
                match said {
                    Ok(task) if voice::is_goodbye(&task) => {
                        self.speak("Okay.");
                        self.voice_off("Press Ctrl+Alt+V to talk again");
                    }
                    Ok(task) => {
                        // Shown before anything is done with it, so a mishearing is seen.
                        self.island.show_alert(alerts::notification("Voice", "", "You said", &task));
                        let opening = pilot::direct(&task).map(|name| format!("Opening {name}."));
                        let quit = self.apply(UiMessage::DoIt { task }, elwt);
                        self.speak(opening.as_deref().unwrap_or("On it."));
                        self.conversation = true;
                        return quit;
                    }
                    // Silence after a task is the ordinary way to finish.
                    Err(_) if again => self.voice_off("Press Ctrl+Alt+V to talk again"),
                    Err(why) => {
                        self.speak("Sorry, I didn't catch that.");
                        self.island.show_alert(alerts::notification("Voice", "", "Nothing to do", &why));
                        self.refresh();
                    }
                }
            }
        }
        false
    }

    /// Splits typed or spoken words into tasks and says what was understood.
    fn add_todos(&mut self, words: &str, spoken: bool) {
        let (ticked, url, model) = {
            let g = self.state.lock().unwrap();
            let s = &g.data.settings;
            (s.todo_ai, s.pilot_url.clone(), s.pilot_model.clone())
        };
        if ticked && pilot::ready(&url, &model) {
            let question = todo::ai_question(words, chrono::Local::now().naive_local());
            let (proxy, words) = (self.proxy.clone(), words.to_string());
            self.live.reading += 1;
            std::thread::spawn(move || {
                let endpoint = pilot::Endpoint { url, model };
                let reply = pilot::ask_words(&endpoint, todo::AI_INSTRUCTIONS, &question, &|| false);
                let _ = proxy.send_event(UserEvent::TodoRead(words, spoken, reply));
            });
            self.refresh();
            return;
        }
        if ticked {
            let why = "Choose a model for Do it in Settings. The built-in rules were used";
            self.island.show_alert(alerts::notification("To-do", "", "AI check isn't set up", why));
        }
        let tasks = todo::parse(words, chrono::Local::now().naive_local());
        self.put_todos(tasks, spoken && !ticked);
    }

    /// What the model made of a list; the rules read it if the model could not.
    fn todos_read(&mut self, words: &str, spoken: bool, reply: Result<String, String>) {
        self.live.reading = self.live.reading.saturating_sub(1);
        let now = chrono::Local::now().naive_local();
        let tasks = reply.and_then(|reply| {
            let tasks = todo::from_ai(&reply, now);
            if tasks.is_empty() { Err("It did not answer with a list".to_string()) } else { Ok(tasks) }
        });
        match tasks {
            Ok(tasks) => self.put_todos(tasks, spoken),
            Err(why) => {
                self.put_todos(todo::parse(words, now), false);
                let note = format!("The built-in rules were used. {why}");
                self.island.show_alert(alerts::notification("To-do", "", "AI check failed", &note));
            }
        }
    }

    fn put_todos(&mut self, tasks: Vec<todo::Parsed>, spoken: bool) {
        let now = chrono::Local::now();
        let added = self.state.lock().unwrap().change_todos(|list| todo::put(list, tasks));
        let lines: Vec<String> = added
            .iter()
            .map(|t| match t.when(now.date_naive()) {
                when if when.is_empty() => t.text.clone(),
                when => format!("{} · {when}", t.text),
            })
            .collect();
        match lines.len() {
            0 => self.island.show_alert(alerts::notification("To-do", "", "Nothing added", "No task was heard")),
            // A spoken list is read back, so a mishearing is seen; typed words are on screen already.
            n if spoken => {
                self.island.show_alert(alerts::todos_added(&lines));
                self.speak(&if n == 1 { "Added it.".to_string() } else { format!("Added {n} tasks.") });
            }
            _ => {}
        }
        self.refresh();
    }

    fn start_meeting(&mut self) {
        if self.meeting.is_some() || self.live.meeting.stage != meeting::Stage::Idle {
            return;
        }
        let (folder, url, model, answering) = {
            let g = self.state.lock().unwrap();
            let s = &g.data.settings;
            (g.data_dir.join("meetings"), s.pilot_url.clone(), s.pilot_model.clone(), s.meeting_answers)
        };
        let endpoint = pilot::ready(&url, &model).then_some(pilot::Endpoint { url, model });
        speech::hush();
        let proxy = self.proxy.clone();
        match meeting::start(&folder, endpoint, answering, move |news| {
            let _ = proxy.send_event(UserEvent::Meeting(news));
        }) {
            Ok(running) => {
                self.meeting = Some(running);
                let view = Arc::make_mut(&mut self.live.meeting);
                view.stage = meeting::Stage::Recording;
                view.began = chrono::Local::now().timestamp();
                view.heard.clear();
                view.problem.clear();
                view.answers.clear();
                view.thinking = false;
            }
            Err(why) => self.island.show_alert(alerts::notification("Meeting", "", "Couldn't start", &why)),
        }
        self.refresh();
    }

    fn meeting_news(&mut self, news: meeting::News) {
        let view = Arc::make_mut(&mut self.live.meeting);
        match news {
            meeting::News::Heard(said) => view.heard = said,
            meeting::News::Problem(why) => view.problem = why,
            meeting::News::Thinking(on) => view.thinking = on && view.stage == meeting::Stage::Recording,
            meeting::News::Answer(answer) => {
                // One that arrives after Stop is too late to be of use.
                if view.stage == meeting::Stage::Recording {
                    view.problem.clear();
                    view.answers.push(Arc::new(answer));
                    let extra = view.answers.len().saturating_sub(meeting::KEPT);
                    view.answers.drain(..extra);
                }
            }
            meeting::News::Summarising => view.stage = meeting::Stage::Summarising,
            meeting::News::Finished(result) => {
                view.stage = meeting::Stage::Idle;
                view.answers.clear();
                view.thinking = false;
                self.meeting = None;
                let (title, detail) = match result {
                    Ok(notes) => {
                        view.problem.clear();
                        let detail = notes.title.clone();
                        view.notes = Some(Arc::new(notes));
                        ("Meeting notes are ready", detail)
                    }
                    Err(why) => {
                        view.problem = why.clone();
                        ("No meeting notes", why)
                    }
                };
                self.island.show_alert(alerts::meeting(title, &detail));
            }
        }
        self.refresh();
    }

    fn voice_off(&mut self, why: &str) {
        self.conversation = false;
        self.island.show_alert(alerts::notification("Voice", "", "Voice off", why));
        self.refresh();
    }

    /// After a spoken task has worked, the next one is listened for.
    fn follow_up(&mut self, answer: &str) {
        if !self.conversation {
            return;
        }
        // Whatever is coming out of the speakers would be taken as the next instruction.
        if self.live.media.as_ref().is_some_and(|m| m.playing) {
            self.speak("Done.");
            self.voice_off("Something is playing. Press Ctrl+Alt+V for the next task");
        } else {
            // The model's own answer is read out; "Opened x" has just been said.
            let told = answer.trim().trim_end_matches('.');
            let told = if told.is_empty() || told.starts_with("Opened ") { "Done" } else { told };
            self.start_listening(true, &format!("{}. Anything else?", speech::spoken(told)));
        }
    }

    fn show_asks(&mut self) {
        self.island.set_asks(self.approvals.list());
    }

    fn push_dashboard(&mut self) {
        let Some(dashboard) = &self.dashboard else { return };
        let mut snapshot = self.state.lock().unwrap().snapshot();
        snapshot.monitors = Island::monitor_choices();
        snapshot.voices = speech::voices();
        snapshot.pilot_key = pilot::has_key(&snapshot.settings.pilot_url);
        if let Ok(json) = serde_json::to_string(&snapshot) {
            let _ = dashboard.view.evaluate_script(&format!(
                "window.__DAYGLASS_UPDATE__ && window.__DAYGLASS_UPDATE__({json});"
            ));
        }
    }

    fn open_dashboard(
        &mut self,
        tab: Option<String>,
        elwt: &tao::event_loop::EventLoopWindowTarget<UserEvent>,
    ) {
        match &self.dashboard {
            Some(d) => {
                d.window.set_visible(true);
                d.window.set_minimized(false);
                d.window.set_focus();
                if let Some(tab) = tab {
                    show_tab(&d.view, &tab);
                }
                self.push_dashboard();
            }
            None if web_view_missing() => windows_shell::offer_webview2(),
            None => {
                // The page asks for data once it has loaded; the tab is applied then.
                self.pending_tab = tab;
                let (dark, data_dir) = {
                    let state = self.state.lock().unwrap();
                    (state.a11y.dark_mode, state.data_dir.clone())
                };
                self.dashboard = create_dashboard(elwt, &self.proxy, dark, &data_dir);
            }
        }
    }

    fn command(&mut self, cmd: IpcCommand, elwt: &tao::event_loop::EventLoopWindowTarget<UserEvent>) -> String {
        if matches!(cmd, IpcCommand::OpenDashboard) {
            self.open_dashboard(Some("today".into()), elwt);
            return serde_json::json!({ "ok": true }).to_string();
        }
        // Whether something plays, never what.
        let music_playing = self.live.media.as_ref().is_some_and(|m| m.playing);
        let mut crossed = None;
        let mut g = self.state.lock().unwrap();
        match cmd {
            IpcCommand::Agent { action, name, message, building, session, project } => {
                let report = agents::Report { name: &name, session: &session, project: &project, building, message: &message };
                g.handle_agent(action, report);
            }
            IpcCommand::AgentEnd { name, session } => g.agents.end_session(&name, &session),
            IpcCommand::Usage { name, windows } => {
                let before = Arc::make_mut(&mut self.live.usage).report(&name, windows.clone());
                if g.data.settings.usage_alerts {
                    // The highest new crossing wins.
                    crossed = windows
                        .iter()
                        .filter_map(|w| alerts::usage_crossing(&name, before.iter().find(|b| b.label == w.label), w))
                        .max_by(|a, b| a.level.unwrap_or(0.0).total_cmp(&b.level.unwrap_or(0.0)));
                }
            }
            IpcCommand::FocusStart { minutes, task } => g.start_focus(minutes, task, false),
            IpcCommand::FocusToggle => g.toggle_pause(),
            IpcCommand::FocusStop => g.finish_focus(false),
            // Taken off the connection before it gets here.
            IpcCommand::Ask { .. } => return serde_json::json!({ "ok": false }).to_string(),
            IpcCommand::Resolved { session, key } => {
                drop(g);
                if self.approvals.resolved(&session, key.as_deref()) {
                    self.show_asks();
                }
                return serde_json::json!({ "ok": true }).to_string();
            }
            IpcCommand::Notify { title, detail } => {
                drop(g);
                self.island.show_alert(alerts::notification("AI assistant", "", &title, &detail));
                return serde_json::json!({ "ok": true }).to_string();
            }
            IpcCommand::ShowCard { card } => {
                let Some(card) = island::scene::Card::from_key(&card) else {
                    return serde_json::json!({ "ok": false, "error": "unknown card" }).to_string();
                };
                self.island.open_on(card);
                g.phase = IslandPhase::Expanded;
                return serde_json::json!({ "ok": true }).to_string();
            }
            IpcCommand::Volume { percent } => {
                self.system.send(system::SystemCmd::Volume(f32::from(percent.min(100)) / 100.0));
                return serde_json::json!({ "ok": true }).to_string();
            }
            IpcCommand::Media { action } => {
                let cmd = match action.as_str() {
                    "play_pause" => media::MediaCmd::PlayPause,
                    "next" => media::MediaCmd::Next,
                    "previous" => media::MediaCmd::Previous,
                    _ => return serde_json::json!({ "ok": false, "error": "unknown action" }).to_string(),
                };
                let _ = self.media_control.send(cmd);
                return serde_json::json!({ "ok": true }).to_string();
            }
            IpcCommand::ToggleIsland => {
                let open = matches!(g.phase, IslandPhase::Expanded | IslandPhase::Full);
                g.phase = if open { IslandPhase::Compact } else { IslandPhase::Expanded };
                return serde_json::json!({ "ok": true, "phase": g.phase }).to_string();
            }
            IpcCommand::OpenDashboard => {}
            IpcCommand::Status => {
                let limits: std::collections::BTreeMap<_, _> =
                    self.live.usage.limits.iter().map(|(n, w)| (n, w)).collect();
                let snap = g.snapshot();
                return serde_json::json!({
                    "ok": true,
                    "running": true,
                    "phase": snap.phase,
                    "current_activity": snap.current_activity,
                    "active_session": snap.active_session,
                    "agents": snap.agents,
                    "music_playing": music_playing,
                    "usage_limits": limits,
                    "today_tracked_secs": snap.today.tracked_secs,
                    "today_deep_secs": snap.today.productive_secs,
                    "flow_score": snap.today.flow_score,
                    "streak_days": snap.today.streak_days,
                    "top_apps": snap.today.top_apps,
                })
                .to_string();
            }
        }
        drop(g);
        if let Some(card) = crossed {
            self.island.show_alert(card);
        }
        serde_json::json!({ "ok": true }).to_string()
    }

    /// Applies one request from the island, tray or dashboard. Returns true to quit.
    fn apply(&mut self, msg: UiMessage, elwt: &tao::event_loop::EventLoopWindowTarget<UserEvent>) -> bool {
        match msg {
            UiMessage::Ready => {
                if let Some(tab) = self.pending_tab.take()
                    && let Some(d) = &self.dashboard
                {
                    show_tab(&d.view, &tab);
                }
            }
            UiMessage::SetPhase { phase } => self.state.lock().unwrap().phase = phase,
            UiMessage::StartFocus { minutes, task, is_break } => {
                self.state.lock().unwrap().start_focus(minutes, task, is_break);
            }
            UiMessage::TogglePause => self.state.lock().unwrap().toggle_pause(),
            UiMessage::FinishFocus => self.state.lock().unwrap().finish_focus(false),
            UiMessage::DismissNudge { allow_for_session } => {
                self.state.lock().unwrap().dismiss_nudge(allow_for_session);
            }
            UiMessage::DismissComplete => {
                let mut g = self.state.lock().unwrap();
                g.last_complete = None;
                g.phase = IslandPhase::Compact;
            }
            UiMessage::DismissAgent { id } => {
                let mut g = self.state.lock().unwrap();
                g.agents.dismiss(&id);
                // Dismissing from the full menu leaves it open.
                if g.phase == IslandPhase::Agent {
                    g.phase = IslandPhase::Compact;
                }
            }
            UiMessage::Media { cmd } => {
                let _ = self.media_control.send(cmd);
                return false;
            }
            UiMessage::SetTask { task } => self.state.lock().unwrap().set_task(&task),
            UiMessage::SetOneThing { text } => {
                let mut g = self.state.lock().unwrap();
                g.data.settings.today_one_thing = text.trim().chars().take(80).collect();
                g.dirty_save = true;
                g.save_if_needed(true);
            }
            UiMessage::SetNoise { kind, volume } => self.state.lock().unwrap().set_noise(kind, volume),
            UiMessage::SetIslandMode { mode } => self.state.lock().unwrap().set_island_mode(mode),
            UiMessage::UpdateSetting { key, value } => {
                let mut g = self.state.lock().unwrap();
                g.update_setting(&key, &value);
                if let Some(running) = &self.meeting {
                    running.answer_questions(g.data.settings.meeting_answers);
                }
            }
            UiMessage::UpsertRule { pattern, action, category } => {
                self.state.lock().unwrap().upsert_rule(pattern, action, category);
            }
            UiMessage::RemoveRule { pattern } => self.state.lock().unwrap().remove_rule(&pattern),
            UiMessage::AddPlan { date, start_minute, duration_minutes, title, category } => {
                self.state.lock().unwrap().add_planned_block(date, start_minute, duration_minutes, title, category);
            }
            UiMessage::RemovePlan { id } => self.state.lock().unwrap().remove_planned_block(&id),
            UiMessage::ToggleConfirmDate { date } => self.state.lock().unwrap().toggle_confirm_date(date),
            UiMessage::OpenDashboard { tab } => {
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                self.open_dashboard(tab, elwt);
            }
            UiMessage::Music { query } => {
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                match &self.player {
                    Some(player) => player.show(query.as_deref()),
                    None if web_view_missing() => windows_shell::offer_webview2(),
                    None => {
                        let data_dir = self.state.lock().unwrap().data_dir.clone();
                        self.player = player::Player::open(elwt, &data_dir, query.as_deref());
                    }
                }
                self.live.player = self.player.is_some();
            }
            UiMessage::CloseMusic => {
                self.player = None;
                self.live.player = false;
            }
            UiMessage::OpenFocusSettings => windows_shell::open_uri("ms-settings:quiethours"),
            UiMessage::OpenDataFolder => {
                let dir = self.state.lock().unwrap().data_dir.display().to_string();
                windows_shell::open_uri(&dir);
            }
            UiMessage::ExportCsv => {
                let mut g = self.state.lock().unwrap();
                match store::export_csv(&g.data_dir, &g.data) {
                    Ok(path) => {
                        if let Some(parent) = path.parent() {
                            windows_shell::open_uri(&parent.display().to_string());
                        }
                        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        g.set_toast(format!("Exported CSV to {name}"));
                    }
                    Err(e) => g.set_toast(format!("Export failed: {e}")),
                }
            }
            UiMessage::ClearAllData => self.state.lock().unwrap().clear_all_data(),
            UiMessage::SetPosition { x, y } => {
                self.state.lock().unwrap().set_position(x.clamp(-20_000, 20_000), y.clamp(0, 20_000));
            }
            UiMessage::ResetPosition => self.state.lock().unwrap().reset_position(),
            UiMessage::AdjustFocus { remaining_secs } => self.state.lock().unwrap().adjust_focus(remaining_secs),
            UiMessage::System { cmd } => {
                // The new reading arrives from the system thread.
                self.system.send(cmd);
                return false;
            }
            UiMessage::ClearClipboard => {
                self.clipboard.clear();
                return false;
            }
            UiMessage::PinClip { id } => {
                self.clipboard.pin(id);
                return false;
            }
            UiMessage::RemoveClip { id } => {
                self.clipboard.remove(id);
                return false;
            }
            UiMessage::OpenLink { url } => {
                let url = if url.starts_with("www.") { format!("https://{url}") } else { url };
                if clipboard::is_link(&url) {
                    self.state.lock().unwrap().phase = IslandPhase::Compact;
                    windows_shell::open_uri(&url);
                }
            }
            UiMessage::AddFiles { paths } => self.state.lock().unwrap().change_shelf(|list| shelf::add(list, &paths)),
            UiMessage::ChooseFiles => {
                if !self.choosing {
                    self.choosing = true;
                    // The panel is above other windows, so it makes way for the picker.
                    self.state.lock().unwrap().phase = IslandPhase::Compact;
                    let proxy = self.proxy.clone();
                    shelf::choose(move |paths| {
                        let _ = proxy.send_event(UserEvent::Chosen(paths));
                    });
                }
            }
            UiMessage::OpenFile { path } => {
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                windows_shell::open_uri(&path);
            }
            UiMessage::ShowFile { path } => {
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                windows_shell::show_in_folder(&path);
            }
            UiMessage::RemoveFile { path } => self.state.lock().unwrap().change_shelf(|list| list.retain(|p| *p != path)),
            UiMessage::ClearFiles => self.state.lock().unwrap().change_shelf(Vec::clear),
            UiMessage::OpenUrl { url } => {
                if url.starts_with("https://") {
                    self.state.lock().unwrap().phase = IslandPhase::Compact;
                    windows_shell::open_uri(&url);
                }
            }
            UiMessage::OpenApp { app_id } => {
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                windows_shell::open_app(&app_id);
            }
            UiMessage::KeyboardLight => {
                // Close first: Windows' approval prompt takes over the screen.
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                let proxy = self.proxy.clone();
                keylight::toggle(move |result| {
                    let _ = proxy.send_event(UserEvent::KeyboardLight(result));
                });
            }
            UiMessage::LockScreen => {
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                windows_shell::lock_screen();
            }
            UiMessage::Screenshot => {
                // Close first, so the panel is not in the picture.
                self.state.lock().unwrap().phase = IslandPhase::Compact;
                self.refresh();
                windows_shell::open_uri("ms-screenclip:");
            }
            UiMessage::Answer { id, answer } => {
                self.approvals.answer(id, &answer);
                self.show_asks();
            }
            UiMessage::AskAi { prompt } => {
                self.stop_voice();
                self.pilot.stop();
                self.pilot.run += 1;
                let command = self.state.lock().unwrap().data.settings.ai_command.clone();
                let proxy = self.proxy.clone();
                self.live.ai = Arc::new(assistant::Talk { running: true, asked: prompt.clone(), ..Default::default() });
                self.assistant.ask(&command, prompt, move |run, result| {
                    let _ = proxy.send_event(UserEvent::Ai(run, result));
                });
            }
            UiMessage::Voice => self.toggle_voice(),
            UiMessage::DictateTodo => match &self.voice {
                Some(listener) => listener.finish(),
                None => {
                    speech::hush();
                    self.conversation = false;
                    self.dictating = true;
                    self.start_listening(false, "");
                }
            },
            UiMessage::AddTodo { text } => self.add_todos(&text, false),
            UiMessage::MeetingStart => self.start_meeting(),
            UiMessage::MeetingStop => {
                if let Some(running) = &self.meeting {
                    running.stop();
                    let view = Arc::make_mut(&mut self.live.meeting);
                    view.stage = meeting::Stage::Writing;
                    view.thinking = false;
                    self.refresh();
                }
            }
            UiMessage::MeetingActions => {
                let actions = self.live.meeting.notes.as_ref().map(|n| n.actions.clone()).unwrap_or_default();
                // Each is already one task, so it is not split again.
                let now = chrono::Local::now().naive_local();
                let tasks = actions
                    .iter()
                    .map(|a| match todo::parse(a, now).as_slice() {
                        [one] => todo::Parsed { text: a.clone(), ..one.clone() },
                        _ => todo::Parsed { text: a.clone(), due: None, any_time: false },
                    })
                    .collect();
                self.put_todos(tasks, true);
            }
            UiMessage::ToggleTodo { id } => {
                self.state.lock().unwrap().change_todos(|list| todo::toggle(list, id));
                self.refresh();
            }
            UiMessage::RemoveTodo { id } => {
                self.state.lock().unwrap().change_todos(|list| list.retain(|t| t.id != id));
                self.refresh();
            }
            UiMessage::ClearDoneTodos => {
                self.state.lock().unwrap().change_todos(|list| list.retain(|t| !t.done));
                self.refresh();
            }
            UiMessage::TryVoice => {
                self.speaks();
                speech::hush();
                speech::say("Hi, this is how I will sound when I answer you.");
            }
            UiMessage::StopAi => {
                // While a list is being said, Stop ends only the listening.
                let list = self.dictating;
                self.stop_voice();
                if !list {
                    self.assistant.stop();
                    self.pilot.stop();
                }
            }
            UiMessage::DoIt { task } => {
                self.stop_voice();
                self.assistant.stop();
                self.assistant.run += 1;
                let endpoint = {
                    let g = self.state.lock().unwrap();
                    let s = &g.data.settings;
                    pilot::Endpoint { url: s.pilot_url.clone(), model: s.pilot_model.clone() }
                };
                self.live.ai = Arc::new(assistant::Talk { running: true, asked: task.clone(), ..Default::default() });
                let proxy = self.proxy.clone();
                self.pilot.start(endpoint, task, move |run, update| {
                    let _ = proxy.send_event(UserEvent::Pilot(run, update));
                });
            }
            UiMessage::SetPilotKey { key } => {
                let url = self.state.lock().unwrap().data.settings.pilot_url.clone();
                if let Err(why) = pilot::store_key(&url, &key) {
                    self.island.show_alert(alerts::notification("Screen control", "", "Key not saved", &why));
                }
            }
            UiMessage::ClearAi => self.live.ai = Arc::default(),
            UiMessage::Quit => {
                self.assistant.stop();
                self.pilot.stop();
                self.state.lock().unwrap().save_if_needed(true);
                return true;
            }
        }
        self.refresh();
        false
    }
}

/// The dashboard and the music player are web pages; some PCs lack what draws them.
fn web_view_missing() -> bool {
    wry::webview_version().is_err()
}

fn show_tab(view: &WebView, tab: &str) {
    let _ = view.evaluate_script(&format!("window.__DAYGLASS_TAB__ && window.__DAYGLASS_TAB__({tab:?});"));
}

fn create_dashboard(
    elwt: &tao::event_loop::EventLoopWindowTarget<UserEvent>,
    proxy: &EventLoopProxy<UserEvent>,
    dark: bool,
    data_dir: &std::path::Path,
) -> Option<Dashboard> {
    let window = WindowBuilder::new()
        .with_title("Sundive")
        .with_window_icon(window_icon())
        .with_inner_size(LogicalSize::new(1040.0, 690.0))
        .with_min_inner_size(LogicalSize::new(720.0, 520.0))
        .with_visible(true)
        .build(elwt)
        .ok()?;

    if let Some(h) = windows_shell::hwnd_from_window(&window) {
        windows_shell::apply_dashboard_chrome(h, dark);
    }

    let dash_proxy = proxy.clone();
    let mut context = WebContext::new(Some(data_dir.join("web")));
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_custom_protocol("dayglass".into(), |_id, req| serve_asset(req.uri().path()))
        .with_url("dayglass://localhost/dashboard.html")
        .with_ipc_handler(move |req| {
            let _ = dash_proxy.send_event(UserEvent::DashboardUiMsg(req.body().to_string()));
        })
        .build(&window)
        .ok()?;

    Some(Dashboard { view, window, _context: context })
}

fn serve_asset(path: &str) -> Response<std::borrow::Cow<'static, [u8]>> {
    let clean = path.trim_start_matches('/');
    let (content_type, body): (&str, &'static [u8]) = match clean {
        "dashboard.html" | "" => ("text/html; charset=utf-8", include_bytes!("../ui/dashboard.html")),
        "dashboard.css" => ("text/css; charset=utf-8", include_bytes!("../ui/dashboard.css")),
        "dashboard.js" => ("application/javascript; charset=utf-8", include_bytes!("../ui/dashboard.js")),
        "tokens.css" => ("text/css; charset=utf-8", include_bytes!("../ui/tokens.css")),
        "logo.png" => ("image/png", include_bytes!("../assets/sundive.png")),
        _ => ("text/plain; charset=utf-8", b"Not found"),
    };
    let status = if clean == "dashboard.html"
        || clean == "dashboard.css"
        || clean == "dashboard.js"
        || clean == "tokens.css"
        || clean == "logo.png"
        || clean.is_empty()
    {
        200
    } else {
        404
    };
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .body(std::borrow::Cow::Borrowed(body))
        .unwrap()
}

fn build_tray_menu() -> Menu {
    let menu = Menu::new();
    let _ = menu.append(&MenuItem::with_id("open_today", "Open Today", true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("focus_25", "Start 25 min Focus", true, None));
    let _ = menu.append(&MenuItem::with_id("focus_50", "Start 50 min Focus", true, None));
    let _ = menu.append(&MenuItem::with_id("toggle_pause", "Pause / Resume", true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("toggle_mode", "Switch Dynamic Island / Floating Pill", true, None));
    let _ = menu.append(&MenuItem::with_id("reset_position", "Reset Island Position", true, None));
    let _ = menu.append(&MenuItem::with_id("open_settings", "Settings…", true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id("quit", "Quit Sundive", true, None));
    menu
}

/// The Sundive mark as 64 by 64 RGBA pixels, drawn once and kept beside the .ico.
const ICON_PIXELS: &[u8] = include_bytes!("../assets/sundive-64.rgba");

fn build_app_icon() -> Icon {
    Icon::from_rgba(ICON_PIXELS.to_vec(), 64, 64).expect("valid tray icon")
}

/// The same mark for the title bar.
fn window_icon() -> Option<tao::window::Icon> {
    tao::window::Icon::from_rgba(ICON_PIXELS.to_vec(), 64, 64).ok()
}
