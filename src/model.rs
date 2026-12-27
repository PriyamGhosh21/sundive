use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    DeepWork,
    Learning,
    Communication,
    Meetings,
    Distraction,
    Other,
}

impl Category {
    pub fn label(self) -> &'static str {
        match self {
            Self::DeepWork => "Deep Work",
            Self::Learning => "Learning",
            Self::Communication => "Communication",
            Self::Meetings => "Meetings",
            Self::Distraction => "Distraction",
            Self::Other => "Other",
        }
    }

    pub fn is_productive(self) -> bool {
        matches!(self, Self::DeepWork | Self::Learning)
    }

    pub fn all() -> [Category; 6] {
        [
            Self::DeepWork,
            Self::Learning,
            Self::Communication,
            Self::Meetings,
            Self::Distraction,
            Self::Other,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiteRuleAction {
    Allow,
    Remind,
    Block,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiteRule {
    pub pattern: String,
    pub action: SiteRuleAction,
    #[serde(default)]
    pub category: Option<Category>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandMode {
    Notch,
    Pill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoiseKind {
    Off,
    Brown,
    Pink,
    Rain,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub daily_goal_minutes: u32,
    pub shutdown_hour: u8,
    pub island_mode: IslandMode,
    pub auto_hide_fullscreen: bool,
    pub nudge_enabled: bool,
    pub nudge_threshold_secs: u32,
    pub quiet_mode_on_focus: bool,
    pub launch_at_startup: bool,
    pub ambient_noise: NoiseKind,
    pub ambient_volume: f32,
    pub today_one_thing: String,
    pub last_preset_minutes: u32,
    pub last_task: String,
    pub rules: Vec<SiteRule>,
    /// "primary", "follow" (the monitor under the pointer), "all", or a device name.
    pub display: String,
    pub notch_scale: f32,
    pub notch_width: u32,
    pub notch_opacity: f32,
    pub pill_scale: f32,
    pub pill_width: u32,
    pub pill_opacity: f32,
    pub show_media: bool,
    pub show_agents: bool,
    pub detect_builds: bool,
    /// Where the bar was dragged to, in logical pixels from the top middle of the display.
    pub notch_x: i32,
    pub pill_x: i32,
    pub pill_y: i32,
    pub clipboard_history: bool,
    /// Tasks are read by the chosen model instead of the built-in rules.
    pub todo_ai: bool,
    /// Meeting mode answers the questions it hears.
    pub meeting_answers: bool,
    /// The island is left out of screen shares and recordings at all times, not only in meetings.
    pub hide_from_capture: bool,
    /// The assistant answers aloud when it was spoken to.
    pub voice_replies: bool,
    /// The voice it answers in; empty picks one.
    pub voice: String,
    /// City for the weather card; empty means no weather is fetched.
    pub weather_city: String,
    /// Calendar feed: an .ics web address or file path. Empty means no events.
    pub calendar_url: String,
    pub battery_hud: bool,
    pub full_charge_card: bool,
    pub caps_lock_hud: bool,
    pub notification_cards: bool,
    pub usage_alerts: bool,
    pub liquid_glass: bool,
    /// The card the island opens to.
    pub home_card: String,
    /// Open the island when the pointer rests on it.
    pub hover_peek: bool,
    /// Keep the closed bar tucked away until it is pointed at.
    pub auto_hide: bool,
    /// A black strip across the top of the screen for the notch to sit in.
    pub black_bar: bool,
    /// The command the "Ask AI" card hands requests to; empty until the user sets one.
    pub ai_command: String,
    /// The model "Do it" uses to work the screen; both empty until the user sets them.
    pub pilot_url: String,
    pub pilot_model: String,
    /// The cards of the middle view, in order.
    pub cards: Vec<String>,
    /// The blocks on My card, in order.
    pub my_card: Vec<String>,
    /// The pixel picture in the closed bar; empty for none.
    pub bar_art: String,
    /// The widgets on the full menu's Home page, in order.
    pub home_widgets: Vec<String>,
    /// Clicking the closed bar opens the Home page rather than the card.
    pub open_home: bool,
    /// The files set aside on the shelf, newest first.
    pub shelf: Vec<String>,
    /// Sundive's own mouse pointers, while the app runs.
    pub pointer_on: bool,
    pub pointer_style: String,
    /// Colours as 0xRRGGBB.
    pub pointer_color: u32,
    pub pointer_outline_auto: bool,
    pub pointer_outline: u32,
    /// Pixels at 100% display scaling.
    pub pointer_size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            daily_goal_minutes: 240,
            shutdown_hour: 22,
            island_mode: IslandMode::Notch,
            auto_hide_fullscreen: true,
            nudge_enabled: true,
            nudge_threshold_secs: 45,
            quiet_mode_on_focus: true,
            launch_at_startup: false,
            ambient_noise: NoiseKind::Off,
            ambient_volume: 0.35,
            today_one_thing: String::new(),
            last_preset_minutes: 50,
            last_task: "Deep work session".to_string(),
            rules: default_rules(),
            display: "primary".to_string(),
            notch_scale: DEFAULT_SCALE,
            notch_width: 196,
            notch_opacity: 1.0,
            pill_scale: DEFAULT_SCALE,
            pill_width: 196,
            pill_opacity: 1.0,
            show_media: true,
            show_agents: true,
            detect_builds: true,
            notch_x: 0,
            pill_x: 0,
            pill_y: 8,
            clipboard_history: true,
            todo_ai: false,
            meeting_answers: true,
            hide_from_capture: false,
            voice_replies: true,
            voice: String::new(),
            weather_city: String::new(),
            calendar_url: String::new(),
            battery_hud: true,
            full_charge_card: true,
            caps_lock_hud: true,
            notification_cards: true,
            usage_alerts: true,
            liquid_glass: false,
            home_card: "timer".to_string(),
            hover_peek: true,
            auto_hide: false,
            black_bar: false,
            ai_command: String::new(),
            pilot_url: String::new(),
            pilot_model: String::new(),
            cards: [
                "timer", "todo", "meeting", "mine", "clock", "controls", "calendar", "clipboard", "music", "weather", "system", "agents",
                "ask", "size",
            ]
            .map(String::from)
            .to_vec(),
            bar_art: String::new(),
            my_card: ["clock", "weather", "controls", "music"].map(String::from).to_vec(),
            home_widgets: ["music", "weather", "today", "focus", "clipboard", "system"].map(String::from).to_vec(),
            open_home: false,
            shelf: Vec::new(),
            pointer_on: false,
            pointer_style: "classic".to_string(),
            pointer_color: 0xffffff,
            pointer_outline_auto: true,
            pointer_outline: 0x111114,
            pointer_size: 32,
        }
    }
}

pub fn default_rules() -> Vec<SiteRule> {
    vec![
        rule("youtube.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("reddit.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("x.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("twitter.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("instagram.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("tiktok.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("netflix.com", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("twitch.tv", SiteRuleAction::Remind, Some(Category::Distraction)),
        rule("slack", SiteRuleAction::Remind, Some(Category::Communication)),
        rule("discord", SiteRuleAction::Remind, Some(Category::Communication)),
        rule("github.com", SiteRuleAction::Allow, Some(Category::DeepWork)),
        rule("docs.rs", SiteRuleAction::Allow, Some(Category::Learning)),
        rule("stackoverflow.com", SiteRuleAction::Allow, Some(Category::Learning)),
    ]
}

fn rule(pattern: &str, action: SiteRuleAction, category: Option<Category>) -> SiteRule {
    SiteRule {
        pattern: pattern.to_string(),
        action,
        category,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityBlock {
    pub start_ts: i64,
    pub end_ts: i64,
    pub app: String,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    pub category: Category,
    #[serde(default)]
    pub focus_session_id: Option<String>,
}

impl ActivityBlock {
    pub fn duration_secs(&self) -> u64 {
        self.end_ts.saturating_sub(self.start_ts).max(0) as u64
    }

    pub fn display_key(&self) -> String {
        if let Some(domain) = &self.domain {
            return domain.clone();
        }
        if let Some(project) = &self.project {
            return format!("{} · {}", self.app, project);
        }
        self.app.clone()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusSession {
    pub id: String,
    pub task: String,
    pub is_break: bool,
    pub planned_secs: u32,
    pub started_ts: i64,
    #[serde(default)]
    pub ended_ts: Option<i64>,
    pub elapsed_secs: u32,
    pub completed: bool,
    pub distractions: u32,
    pub on_task_secs: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedBlock {
    pub id: String,
    pub date: String,
    pub start_minute: u16,
    pub duration_minutes: u16,
    pub title: String,
    pub category: Category,
}

/// Raised when saved settings need something added to them on loading.
pub const DATA_VERSION: u32 = 4;

/// How large the island is until the user sets it, and the limits of what they may set.
pub const DEFAULT_SCALE: f32 = 0.85;
pub const SCALES: (f32, f32) = (0.7, 1.6);

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistedData {
    pub version: u32,
    pub settings: Settings,
    #[serde(default)]
    pub blocks: Vec<ActivityBlock>,
    #[serde(default)]
    pub sessions: Vec<FocusSession>,
    #[serde(default)]
    pub planned: Vec<PlannedBlock>,
    #[serde(default)]
    pub confirmed_dates: Vec<String>,
    #[serde(default)]
    pub todos: Vec<crate::todo::Todo>,
}

impl PersistedData {
    pub fn new() -> Self {
        Self {
            version: DATA_VERSION,
            settings: Settings::default(),
            blocks: Vec::new(),
            sessions: Vec::new(),
            planned: Vec::new(),
            confirmed_dates: Vec::new(),
            todos: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Working,
    Waiting,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorChoice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandPhase {
    Compact,
    Expanded,
    Nudge,
    Complete,
    Agent,
    /// The large menu with pages.
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveSessionView {
    pub id: String,
    pub task: String,
    pub is_break: bool,
    pub planned_secs: u32,
    pub remaining_secs: u32,
    pub elapsed_secs: u32,
    pub progress: f32,
    pub paused: bool,
    pub ends_at_label: String,
    pub distractions: u32,
    pub on_task_pct: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NudgeView {
    pub app_or_domain: String,
    pub minutes_drifted: u32,
    pub secs_drifted: u32,
    pub action: SiteRuleAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompleteView {
    pub task: String,
    pub is_break: bool,
    pub focused_minutes: u32,
    pub on_task_pct: u8,
    pub interruptions: u32,
    pub streak_days: u32,
    pub goal_hit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemA11y {
    pub dark_mode: bool,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub high_contrast: bool,
    pub fullscreen_active: bool,
}

impl Default for SystemA11y {
    fn default() -> Self {
        Self {
            dark_mode: true,
            reduce_motion: false,
            reduce_transparency: false,
            high_contrast: false,
            fullscreen_active: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineSegmentView {
    pub start_ts: i64,
    pub end_ts: i64,
    pub label: String,
    pub time_range: String,
    pub duration_label: String,
    pub category: Category,
    pub category_label: String,
    pub in_focus: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryTotalView {
    pub category: Category,
    pub label: String,
    pub secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopAppView {
    pub name: String,
    pub secs: u64,
    pub category: Category,
    pub category_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaySummaryView {
    pub date: String,
    pub weekday_short: String,
    pub day_num: String,
    pub is_today: bool,
    pub tracked_secs: u64,
    pub deep_secs: u64,
    pub confirmed: bool,
    pub segments: Vec<TimelineSegmentView>,
    pub planned: Vec<PlannedBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AchievementView {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub unlocked: bool,
    pub unlocked_date: Option<String>,
    pub progress_pct: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsightView {
    pub kind: String,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusBlockListItem {
    pub id: String,
    pub time_range: String,
    pub task: String,
    pub duration_label: String,
    pub completed: bool,
    pub is_break: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodaySnapshot {
    pub date_label: String,
    pub date_iso: String,
    pub shutdown_label: String,
    pub goal_secs: u64,
    pub tracked_secs: u64,
    pub productive_secs: u64,
    pub goal_pct: u8,
    pub remaining_goal_label: String,
    pub blocks_done: u32,
    pub blocks_target: u32,
    pub flow_score: u8,
    pub in_flow_mins: u32,
    pub switches: u32,
    pub switches_delta_label: String,
    pub longest_stretch_mins: u32,
    pub streak_days: u32,
    pub category_totals: Vec<CategoryTotalView>,
    pub timeline: Vec<TimelineSegmentView>,
    pub focus_blocks: Vec<FocusBlockListItem>,
    pub top_apps: Vec<TopAppView>,
    pub insights: Vec<InsightView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiSnapshot {
    pub phase: IslandPhase,
    pub active_session: Option<ActiveSessionView>,
    pub nudge: Option<NudgeView>,
    pub complete: Option<CompleteView>,
    pub agents: Vec<crate::agents::AgentCapsule>,
    pub monitors: Vec<MonitorChoice>,
    pub voices: Vec<crate::speech::Voice>,
    pub current_activity: String,
    pub current_category: Category,
    pub settings: Settings,
    pub a11y: SystemA11y,
    pub today: TodaySnapshot,
    pub week: Vec<DaySummaryView>,
    pub achievements: Vec<AchievementView>,
    pub data_dir: String,
    /// Where this program runs from, for the commands the dashboard shows.
    pub exe_path: String,
    /// Whether an API key is saved for the screen-control address. The key itself stays put.
    pub pilot_key: bool,
    pub toast: Option<String>,
}

pub fn format_duration_short(secs: u64) -> String {
    let mins = secs / 60;
    let h = mins / 60;
    let m = mins % 60;
    if h > 0 && m > 0 {
        format!("{h}h {m:02}m")
    } else if h > 0 {
        format!("{h}h")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{secs}s")
    }
}

pub fn format_local_hm(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.with_timezone(&Local).format("%l:%M %p").to_string().trim().to_string())
        .unwrap_or_default()
}
