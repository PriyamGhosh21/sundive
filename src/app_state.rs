use std::path::PathBuf;

use chrono::Local;

use crate::agents::{AgentBoard, Report};
use crate::categorize::ClassifiedActivity;
use crate::model::{
    ActiveSessionView, ActivityBlock, AgentState, Category, CompleteView, FocusSession,
    IslandMode, IslandPhase, NoiseKind, NudgeView, PersistedData, PlannedBlock, SiteRule,
    SCALES, SiteRuleAction, SystemA11y, UiSnapshot, format_local_hm,
};
use crate::island::Model as IslandModel;
use crate::island::Live;
use crate::store;
use crate::windows_shell;

#[derive(Debug, Clone)]
pub struct LiveFocus {
    pub id: String,
    pub task: String,
    pub is_break: bool,
    pub planned_secs: u32,
    pub started_ts: i64,
    pub elapsed_secs: u32,
    pub paused: bool,
    pub distractions: u32,
    pub on_task_secs: u32,
    pub current_drift_target: Option<String>,
    pub current_drift_secs: u32,
    pub snoozed_targets: Vec<String>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub data: PersistedData,
    pub phase: IslandPhase,
    pub live_focus: Option<LiveFocus>,
    pub active_nudge: Option<NudgeView>,
    pub last_complete: Option<CompleteView>,
    pub agents: AgentBoard,
    /// Tasks that have come due and have not yet been shown.
    pub reminders: Vec<String>,
    pub current_activity: String,
    pub current_category: Category,
    pub current_rule_action: SiteRuleAction,
    pub a11y: SystemA11y,
    pub toast: Option<String>,
    pub toast_expires_ts: i64,
    pub dirty_save: bool,
    last_save_ts: i64,
    session_seq: u64,
}

impl AppState {
    pub fn load(data_dir: PathBuf) -> Self {
        let data = store::load_data(&data_dir);
        let now = Local::now().timestamp();
        Self {
            data_dir,
            data,
            phase: IslandPhase::Compact,
            live_focus: None,
            active_nudge: None,
            last_complete: None,
            agents: AgentBoard::default(),
            current_activity: "Ready".to_string(),
            current_category: Category::Other,
            current_rule_action: SiteRuleAction::Allow,
            a11y: SystemA11y::default(),
            toast: None,
            toast_expires_ts: 0,
            reminders: Vec::new(),
            dirty_save: false,
            last_save_ts: now,
            session_seq: 1,
        }
    }

    pub fn save_if_needed(&mut self, force: bool) {
        let now = Local::now().timestamp();
        if force || (self.dirty_save && now - self.last_save_ts >= 10) {
            if store::save_data_atomic(&self.data_dir, &self.data).is_ok() {
                self.dirty_save = false;
                self.last_save_ts = now;
            }
        }
    }

    fn next_id(&mut self, prefix: &str) -> String {
        self.session_seq += 1;
        format!("{prefix}-{}-{}", Local::now().timestamp_millis(), self.session_seq)
    }

    pub fn start_focus(&mut self, minutes: u32, task: Option<String>, is_break: bool) {
        let mins = minutes.clamp(1, 180);
        let task_name = task
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                if is_break {
                    "Short break".to_string()
                } else {
                    self.data.settings.last_task.clone()
                }
            });

        if !is_break {
            self.data.settings.last_preset_minutes = mins;
            self.data.settings.last_task = task_name.clone();
            self.dirty_save = true;
        }

        let id = self.next_id("sess");
        let now = Local::now().timestamp();
        self.live_focus = Some(LiveFocus {
            id,
            task: task_name,
            is_break,
            planned_secs: mins * 60,
            started_ts: now,
            elapsed_secs: 0,
            paused: false,
            distractions: 0,
            on_task_secs: 0,
            current_drift_target: None,
            current_drift_secs: 0,
            snoozed_targets: Vec::new(),
        });
        self.active_nudge = None;
        self.last_complete = None;
        self.phase = IslandPhase::Compact;
        self.set_toast(if is_break {
            format!("Break started ({mins}m)")
        } else {
            format!("Focus started ({mins}m)")
        });
        self.save_if_needed(true);
    }

    pub fn toggle_pause(&mut self) {
        if let Some(s) = &mut self.live_focus {
            s.paused = !s.paused;
            let paused = s.paused;
            self.set_toast(if paused {
                "Focus paused".into()
            } else {
                "Focus resumed".into()
            });
        }
    }

    pub fn finish_focus(&mut self, completed: bool) {
        let Some(live) = self.live_focus.take() else {
            return;
        };
        let now = Local::now().timestamp();
        let finished = FocusSession {
            id: live.id,
            task: live.task.clone(),
            is_break: live.is_break,
            planned_secs: live.planned_secs,
            started_ts: live.started_ts,
            ended_ts: Some(now),
            elapsed_secs: live.elapsed_secs,
            completed,
            distractions: live.distractions,
            on_task_secs: live.on_task_secs,
        };
        if live.elapsed_secs >= 5 || completed {
            self.data.sessions.push(finished);
            self.dirty_save = true;
        }
        let today = store::compute_today(&self.data, now);
        let on_task_pct = if live.elapsed_secs > 0 {
            ((f64::from(live.on_task_secs) / f64::from(live.elapsed_secs)) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8
        } else {
            100
        };
        self.active_nudge = None;
        if completed || live.elapsed_secs >= 60 {
            self.last_complete = Some(CompleteView {
                task: live.task,
                is_break: live.is_break,
                focused_minutes: (live.elapsed_secs / 60).max(1),
                on_task_pct,
                interruptions: live.distractions,
                streak_days: today.streak_days,
                goal_hit: today.productive_secs >= today.goal_secs,
            });
            self.phase = IslandPhase::Complete;
        } else {
            self.phase = IslandPhase::Compact;
        }
        self.save_if_needed(true);
    }

    pub fn dismiss_nudge(&mut self, allow_for_session: bool) {
        if let Some(nudge) = self.active_nudge.take()
            && allow_for_session
            && let Some(live) = &mut self.live_focus
        {
            live.snoozed_targets.push(nudge.app_or_domain);
            live.current_drift_secs = 0;
        }
        self.phase = IslandPhase::Compact;
    }

    pub fn handle_agent(&mut self, state: AgentState, report: Report) {
        self.agents.hook_event(report, state, Local::now().timestamp());
    }

    pub fn record_activity(&mut self, classified: ClassifiedActivity, elapsed_secs: i64, is_idle: bool) {
        let now = Local::now().timestamp();
        self.current_activity = classified.display_target();
        self.current_category = classified.category;
        self.current_rule_action = classified.rule_action;

        if is_idle || elapsed_secs <= 0 {
            return;
        }

        let focus_id = self.live_focus.as_ref().filter(|s| !s.paused && !s.is_break).map(|s| s.id.clone());

        // Merge with previous block if same app/project/domain/category and contiguous
        let mut merged = false;
        if let Some(last) = self.data.blocks.last_mut()
            && last.app == classified.app
            && last.project == classified.project
            && last.domain == classified.domain
            && last.category == classified.category
            && last.focus_session_id == focus_id
            && (now - last.end_ts) <= 20
        {
            last.end_ts = now;
            merged = true;
        }

        if !merged {
            self.data.blocks.push(ActivityBlock {
                start_ts: now - elapsed_secs,
                end_ts: now,
                app: classified.app,
                project: classified.project,
                domain: classified.domain,
                category: classified.category,
                focus_session_id: focus_id,
            });
        }
        self.dirty_save = true;
    }

    /// Called once per second by the main timer loop. Returns true if state visibly changed.
    pub fn tick_1s(&mut self) -> bool {
        let now = Local::now().timestamp();
        let mut changed = false;

        if self.toast.is_some() && now >= self.toast_expires_ts {
            self.toast = None;
            changed = true;
        }

        changed |= self.agents.expire(now);

        let due = crate::todo::due_now(&mut self.data.todos, now);
        if !due.is_empty() {
            self.reminders.extend(due.into_iter().map(|t| t.text));
            self.dirty_save = true;
            self.save_if_needed(true);
            changed = true;
        }

        let mut finish_now = false;
        let nudge_enabled = self.data.settings.nudge_enabled;
        let nudge_threshold = self.data.settings.nudge_threshold_secs.max(10);
        let cur_target = self.current_activity.clone();
        let cur_cat = self.current_category;
        let cur_action = self.current_rule_action;

        if let Some(live) = &mut self.live_focus {
            if !live.paused {
                live.elapsed_secs += 1;
                changed = true;

                let is_distracting = !live.is_break
                    && (cur_cat == Category::Distraction
                        || matches!(cur_action, SiteRuleAction::Remind | SiteRuleAction::Block))
                    && !matches!(cur_action, SiteRuleAction::Allow)
                    && !live.snoozed_targets.iter().any(|t| t == &cur_target);

                if is_distracting {
                    if live.current_drift_target.as_deref() == Some(cur_target.as_str()) {
                        live.current_drift_secs += 1;
                    } else {
                        live.current_drift_target = Some(cur_target.clone());
                        live.current_drift_secs = 1;
                    }

                    if nudge_enabled && live.current_drift_secs >= nudge_threshold {
                        if self.active_nudge.is_none() {
                            live.distractions += 1;
                        }
                        self.active_nudge = Some(NudgeView {
                            app_or_domain: cur_target,
                            minutes_drifted: live.current_drift_secs / 60,
                            secs_drifted: live.current_drift_secs,
                            action: cur_action,
                        });
                        if !matches!(self.phase, IslandPhase::Expanded | IslandPhase::Full) {
                            self.phase = IslandPhase::Nudge;
                        }
                    }
                } else {
                    live.on_task_secs += 1;
                    live.current_drift_target = None;
                    live.current_drift_secs = 0;
                    if self.active_nudge.is_some() {
                        self.active_nudge = None;
                        if self.phase == IslandPhase::Nudge {
                            self.phase = IslandPhase::Compact;
                        }
                    }
                }

                if live.elapsed_secs >= live.planned_secs {
                    finish_now = true;
                }
            }
        }

        if finish_now {
            self.finish_focus(true);
            changed = true;
        }

        self.save_if_needed(false);
        changed
    }

    pub fn set_toast(&mut self, msg: String) {
        self.toast = Some(msg);
        self.toast_expires_ts = Local::now().timestamp() + 4;
    }

    pub fn set_island_mode(&mut self, mode: IslandMode) {
        self.data.settings.island_mode = mode;
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn set_noise(&mut self, kind: NoiseKind, volume: Option<f32>) {
        self.data.settings.ambient_noise = kind;
        if let Some(v) = volume {
            self.data.settings.ambient_volume = v.clamp(0.0, 1.0);
        }
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn upsert_rule(&mut self, pattern: String, action: SiteRuleAction, category: Option<Category>) {
        let p = pattern.trim().to_ascii_lowercase();
        if p.is_empty() {
            return;
        }
        if let Some(existing) = self.data.settings.rules.iter_mut().find(|r| r.pattern.to_ascii_lowercase() == p) {
            existing.action = action;
            existing.category = category;
        } else {
            self.data.settings.rules.push(SiteRule {
                pattern: p,
                action,
                category,
            });
        }
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn remove_rule(&mut self, pattern: &str) {
        let p = pattern.trim().to_ascii_lowercase();
        self.data.settings.rules.retain(|r| r.pattern.to_ascii_lowercase() != p);
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn add_planned_block(&mut self, date: String, start_minute: u16, duration_minutes: u16, title: String, category: Category) {
        let clean_title = title.trim().to_string();
        if clean_title.is_empty() {
            return;
        }
        let id = self.next_id("plan");
        self.data.planned.push(PlannedBlock {
            id,
            date,
            start_minute: start_minute.min(1410),
            duration_minutes: duration_minutes.clamp(15, 480),
            title: clean_title,
            category,
        });
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn remove_planned_block(&mut self, id: &str) {
        self.data.planned.retain(|p| p.id != id);
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn toggle_confirm_date(&mut self, date: String) {
        if let Some(pos) = self.data.confirmed_dates.iter().position(|d| d == &date) {
            self.data.confirmed_dates.remove(pos);
        } else {
            self.data.confirmed_dates.push(date);
        }
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn clear_all_data(&mut self) {
        let settings = self.data.settings.clone();
        self.data = PersistedData::new();
        self.data.settings = settings;
        self.live_focus = None;
        self.active_nudge = None;
        self.last_complete = None;
        self.phase = IslandPhase::Compact;
        self.set_toast("Local activity history cleared".into());
        self.save_if_needed(true);
    }

    pub fn set_task(&mut self, task: &str) {
        let clean = task.trim();
        if clean.is_empty() {
            return;
        }
        self.data.settings.last_task = clean.to_string();
        if let Some(s) = &mut self.live_focus {
            s.task = clean.to_string();
        }
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn update_setting(&mut self, key: &str, value: &serde_json::Value) {
        let s = &mut self.data.settings;
        let number = value.as_u64();
        let flag = value.as_bool();
        let fraction = value.as_f64().map(|v| v as f32);
        match key {
            "daily_goal_minutes" => s.daily_goal_minutes = number.map_or(s.daily_goal_minutes, |v| (v as u32).clamp(30, 720)),
            "shutdown_hour" => s.shutdown_hour = number.map_or(s.shutdown_hour, |v| (v as u8) % 24),
            "auto_hide_fullscreen" => s.auto_hide_fullscreen = flag.unwrap_or(s.auto_hide_fullscreen),
            "nudge_enabled" => s.nudge_enabled = flag.unwrap_or(s.nudge_enabled),
            "nudge_threshold_secs" => s.nudge_threshold_secs = number.map_or(s.nudge_threshold_secs, |v| (v as u32).clamp(10, 600)),
            "quiet_mode_on_focus" => s.quiet_mode_on_focus = flag.unwrap_or(s.quiet_mode_on_focus),
            "launch_at_startup" => {
                if let Some(v) = flag
                    && windows_shell::set_launch_at_startup(v).is_ok()
                {
                    s.launch_at_startup = v;
                }
            }
            "display" => {
                if let Some(v) = value.as_str() {
                    s.display = v.chars().take(64).collect();
                }
            }
            "notch_scale" => s.notch_scale = fraction.map_or(s.notch_scale, |v| v.clamp(SCALES.0, SCALES.1)),
            "pill_scale" => s.pill_scale = fraction.map_or(s.pill_scale, |v| v.clamp(SCALES.0, SCALES.1)),
            "notch_width" => s.notch_width = number.map_or(s.notch_width, |v| (v as u32).clamp(140, 360)),
            "pill_width" => s.pill_width = number.map_or(s.pill_width, |v| (v as u32).clamp(140, 360)),
            "notch_opacity" => s.notch_opacity = fraction.map_or(s.notch_opacity, |v| v.clamp(0.35, 1.0)),
            "pill_opacity" => s.pill_opacity = fraction.map_or(s.pill_opacity, |v| v.clamp(0.35, 1.0)),
            "notch_reset" => {
                let d = crate::model::Settings::default();
                (s.notch_scale, s.notch_width, s.notch_opacity) = (d.notch_scale, d.notch_width, d.notch_opacity);
            }
            "pill_reset" => {
                let d = crate::model::Settings::default();
                (s.pill_scale, s.pill_width, s.pill_opacity) = (d.pill_scale, d.pill_width, d.pill_opacity);
            }
            "hover_peek" => s.hover_peek = flag.unwrap_or(s.hover_peek),
            "auto_hide" => s.auto_hide = flag.unwrap_or(s.auto_hide),
            "black_bar" => s.black_bar = flag.unwrap_or(s.black_bar),
            "show_media" => s.show_media = flag.unwrap_or(s.show_media),
            "show_agents" => s.show_agents = flag.unwrap_or(s.show_agents),
            "detect_builds" => s.detect_builds = flag.unwrap_or(s.detect_builds),
            "clipboard_history" => s.clipboard_history = flag.unwrap_or(s.clipboard_history),
            "todo_ai" => s.todo_ai = flag.unwrap_or(s.todo_ai),
            "meeting_answers" => s.meeting_answers = flag.unwrap_or(s.meeting_answers),
            "hide_from_capture" => s.hide_from_capture = flag.unwrap_or(s.hide_from_capture),
            "voice_replies" => s.voice_replies = flag.unwrap_or(s.voice_replies),
            "voice" => {
                if let Some(id) = value.as_str() {
                    s.voice = id.chars().take(120).collect();
                }
            }
            "battery_hud" => s.battery_hud = flag.unwrap_or(s.battery_hud),
            "full_charge_card" => s.full_charge_card = flag.unwrap_or(s.full_charge_card),
            "caps_lock_hud" => s.caps_lock_hud = flag.unwrap_or(s.caps_lock_hud),
            "notification_cards" => s.notification_cards = flag.unwrap_or(s.notification_cards),
            "usage_alerts" => s.usage_alerts = flag.unwrap_or(s.usage_alerts),
            "liquid_glass" => s.liquid_glass = flag.unwrap_or(s.liquid_glass),
            "home_card" => {
                if let Some(v) = value.as_str()
                    && crate::island::scene::Card::from_key(v).is_some()
                {
                    s.home_card = v.to_string();
                }
            }
            "ai_command" => {
                if let Some(v) = value.as_str() {
                    s.ai_command = v.trim().chars().take(400).collect();
                }
            }
            "pilot_url" => {
                if let Some(v) = value.as_str() {
                    s.pilot_url = v.trim().chars().take(200).collect();
                }
            }
            "pilot_model" => {
                if let Some(v) = value.as_str() {
                    s.pilot_model = v.trim().chars().take(100).collect();
                }
            }
            "weather_city" => {
                if let Some(v) = value.as_str() {
                    s.weather_city = v.trim().chars().take(60).collect();
                }
            }
            "calendar_url" => {
                if let Some(v) = value.as_str() {
                    s.calendar_url = v.trim().chars().take(600).collect();
                }
            }
            "home_widgets" | "my_card" | "cards" => {
                use crate::island::scene::{Card, Widget};
                if let Some(list) = value.as_array() {
                    let mut keys: Vec<String> = Vec::new();
                    for name in list.iter().filter_map(|v| v.as_str()) {
                        let known = if key == "cards" { Card::from_key(name).is_some() } else { Widget::from_key(name).is_some() };
                        if known && !keys.iter().any(|k| k == name) {
                            keys.push(name.to_string());
                        }
                    }
                    match key {
                        "cards" => s.cards = keys,
                        "my_card" => s.my_card = keys,
                        _ => s.home_widgets = keys,
                    }
                }
            }
            "bar_art" => {
                if let Some(v) = value.as_str()
                    && (v.is_empty() || crate::island::pixel::from_key(v).is_some())
                {
                    s.bar_art = v.to_string();
                }
            }
            "open_home" => s.open_home = flag.unwrap_or(s.open_home),
            "pointer_on" => s.pointer_on = flag.unwrap_or(s.pointer_on),
            "pointer_style" => {
                if let Some(v) = value.as_str()
                    && crate::cursor::STYLES.iter().any(|(key, _)| *key == v)
                {
                    s.pointer_style = v.to_string();
                }
            }
            "pointer_color" => s.pointer_color = number.map_or(s.pointer_color, |v| v as u32 & 0xff_ffff),
            "pointer_outline_auto" => s.pointer_outline_auto = flag.unwrap_or(s.pointer_outline_auto),
            // Picking a colour turns Auto off, or the choice would not show.
            "pointer_outline" => {
                if let Some(v) = number {
                    (s.pointer_outline, s.pointer_outline_auto) = (v as u32 & 0xff_ffff, false);
                }
            }
            "pointer_size" => {
                s.pointer_size = number.map_or(s.pointer_size, |v| (v as u32).clamp(crate::cursor::SMALLEST, crate::cursor::LARGEST));
            }
            _ => return,
        }
        // Sliders send many updates, so the file is written by the throttled save. A size is
        // sent once, when the slider is let go, and is written at once so that nothing that
        // ends the app can lose it.
        self.dirty_save = true;
        self.save_if_needed(key.ends_with("_scale") || key.ends_with("_reset"));
    }

    /// Changes the to-do list and saves it.
    pub fn change_todos<T>(&mut self, change: impl FnOnce(&mut Vec<crate::todo::Todo>) -> T) -> T {
        let out = change(&mut self.data.todos);
        self.dirty_save = true;
        self.save_if_needed(true);
        out
    }

    /// Puts files on the shelf, takes one off, or empties it.
    pub fn change_shelf(&mut self, change: impl FnOnce(&mut Vec<String>)) {
        change(&mut self.data.settings.shelf);
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    /// Remembers where the bar was dragged to; zero and the default height put it back.
    pub fn set_position(&mut self, x: i32, y: i32) {
        let s = &mut self.data.settings;
        match s.island_mode {
            IslandMode::Notch => s.notch_x = x,
            IslandMode::Pill => (s.pill_x, s.pill_y) = (x, y),
        }
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    pub fn reset_position(&mut self) {
        let s = &mut self.data.settings;
        (s.notch_x, s.pill_x, s.pill_y) = (0, 0, 8);
        self.dirty_save = true;
        self.save_if_needed(true);
    }

    /// Changes how much time is left in the running session.
    pub fn adjust_focus(&mut self, remaining_secs: u32) {
        if let Some(s) = &mut self.live_focus {
            s.planned_secs = s.elapsed_secs.saturating_add(remaining_secs.clamp(60, 180 * 60));
        }
    }

    /// Only what the island draws: much cheaper than a full snapshot.
    pub fn island_model(&self, live: &Live) -> IslandModel {
        let today = store::compute_today(&self.data, Local::now().timestamp());
        IslandModel {
            phase: self.phase,
            session: self.session_view(),
            nudge: self.active_nudge.clone(),
            complete: self.last_complete.clone(),
            agents: self.agents.capsules(),
            media: live.media.clone(),
            system: live.system.clone(),
            clipboard: live.clipboard.clone(),
            shelf: live.shelf.clone(),
            todos: std::sync::Arc::new(self.data.todos.clone()),
            meeting: live.meeting.clone(),
            reading: live.reading,
            weather: live.weather.clone(),
            events: live.events.clone(),
            usage: live.usage.clone(),
            ai: live.ai.clone(),
            player: live.player,
            now: Local::now(),
            settings: self.data.settings.clone(),
            reduce_motion: self.a11y.reduce_motion,
            reduce_transparency: self.a11y.reduce_transparency,
            high_contrast: self.a11y.high_contrast,
            fullscreen: self.a11y.fullscreen_active,
            tracked_secs: today.tracked_secs,
            productive_secs: today.productive_secs,
            goal_secs: today.goal_secs,
            goal_pct: today.goal_pct,
        }
    }

    fn session_view(&self) -> Option<ActiveSessionView> {
        let now = Local::now().timestamp();
        self.live_focus.as_ref().map(|s| {
            let rem = s.planned_secs.saturating_sub(s.elapsed_secs);
            let ends_ts = now + i64::from(rem);
            let progress = if s.planned_secs > 0 {
                (s.elapsed_secs as f32 / s.planned_secs as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let on_task_pct = if s.elapsed_secs > 0 {
                ((f64::from(s.on_task_secs) / f64::from(s.elapsed_secs)) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u8
            } else {
                100
            };
            ActiveSessionView {
                id: s.id.clone(),
                task: s.task.clone(),
                is_break: s.is_break,
                planned_secs: s.planned_secs,
                remaining_secs: rem,
                elapsed_secs: s.elapsed_secs,
                progress,
                paused: s.paused,
                ends_at_label: format_local_hm(ends_ts),
                distractions: s.distractions,
                on_task_pct,
            }
        })
    }

    pub fn snapshot(&self) -> UiSnapshot {
        let now = Local::now().timestamp();
        UiSnapshot {
            phase: self.phase,
            active_session: self.session_view(),
            nudge: self.active_nudge.clone(),
            complete: self.last_complete.clone(),
            agents: self.agents.capsules(),
            monitors: Vec::new(),
            voices: Vec::new(),
            current_activity: self.current_activity.clone(),
            current_category: self.current_category,
            settings: self.data.settings.clone(),
            a11y: self.a11y.clone(),
            today: store::compute_today(&self.data, now),
            week: store::compute_week(&self.data, now),
            achievements: store::compute_achievements(&self.data, now),
            data_dir: self.data_dir.display().to_string(),
            exe_path: std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
            pilot_key: false,
            toast: self.toast.clone(),
        }
    }
}
