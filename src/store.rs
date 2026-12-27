use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Timelike, Utc};

use crate::model::{
    AchievementView, ActivityBlock, Category, CategoryTotalView, DaySummaryView,
    FocusBlockListItem, InsightView, PersistedData, TimelineSegmentView, TodaySnapshot, TopAppView,
    format_duration_short, format_local_hm,
};

pub fn default_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        data_dir_in(Path::new(&appdata))
    } else if let Ok(home) = std::env::var("USERPROFILE") {
        data_dir_in(&PathBuf::from(home).join("AppData").join("Roaming"))
    } else {
        PathBuf::from(".sundive")
    }
}

/// An install from before the app was renamed keeps its folder, so no history or setting is lost.
fn data_dir_in(roaming: &Path) -> PathBuf {
    let (new, old) = (roaming.join("Sundive"), roaming.join("DayGlassWin"));
    if data_file_path(&old).exists() && !data_file_path(&new).exists() { old } else { new }
}

pub fn data_file_path(dir: &Path) -> PathBuf {
    dir.join("data.json")
}

pub fn load_data(dir: &Path) -> PersistedData {
    let path = data_file_path(dir);
    if let Ok(raw) = fs::read_to_string(&path)
        && let Ok(mut parsed) = serde_json::from_str::<PersistedData>(&raw)
    {
        upgrade(&mut parsed);
        return parsed;
    }
    PersistedData::new()
}

/// A saved list of cards does not know of the ones added since; they are put in once.
fn upgrade(data: &mut PersistedData) {
    let cards = &mut data.settings.cards;
    for (since, card, at) in [(2, "todo", 1), (3, "meeting", 2)] {
        if data.version < since && !cards.iter().any(|c| c == card) {
            cards.insert(cards.len().min(at), card.into());
        }
    }
    // The island used to start at full size; one still at that was never set by hand.
    if data.version < 4 {
        for scale in [&mut data.settings.notch_scale, &mut data.settings.pill_scale] {
            if *scale == 1.0 {
                *scale = crate::model::DEFAULT_SCALE;
            }
        }
    }
    data.version = data.version.max(crate::model::DATA_VERSION);
}

pub fn save_data_atomic(dir: &Path, data: &PersistedData) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("create data dir failed: {e}"))?;
    let target = data_file_path(dir);
    let tmp = dir.join("data.json.tmp");
    let json = serde_json::to_string_pretty(data).map_err(|e| format!("serialize failed: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("write tmp failed: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| format!("rename failed: {e}"))?;
    Ok(())
}

pub fn export_csv(dir: &Path, data: &PersistedData) -> Result<PathBuf, String> {
    let export_dir = dir.join("exports");
    fs::create_dir_all(&export_dir).map_err(|e| format!("create export dir failed: {e}"))?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let path = export_dir.join(format!("sundive-export-{stamp}.csv"));

    let mut out = String::from("date,start,end,duration_secs,app,project,domain,category,in_focus\n");
    for b in &data.blocks {
        let date = date_iso_from_ts(b.start_ts);
        let start = format_local_hm(b.start_ts);
        let end = format_local_hm(b.end_ts);
        let row = format!(
            "{},{},{},{},{},{},{},{},{}\n",
            csv_cell(&date),
            csv_cell(&start),
            csv_cell(&end),
            b.duration_secs(),
            csv_cell(&b.app),
            csv_cell(b.project.as_deref().unwrap_or("")),
            csv_cell(b.domain.as_deref().unwrap_or("")),
            csv_cell(b.category.label()),
            b.focus_session_id.is_some()
        );
        out.push_str(&row);
    }

    fs::write(&path, out).map_err(|e| format!("write csv failed: {e}"))?;
    Ok(path)
}

fn csv_cell(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

pub fn date_iso_from_ts(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

pub fn compute_today(data: &PersistedData, now_ts: i64) -> TodaySnapshot {
    let now_local = DateTime::<Utc>::from_timestamp(now_ts, 0)
        .map(|dt| dt.with_timezone(&Local))
        .unwrap_or_else(Local::now);
    let today = now_local.date_naive();
    let today_str = today.format("%Y-%m-%d").to_string();

    let today_blocks: Vec<&ActivityBlock> = data
        .blocks
        .iter()
        .filter(|b| date_iso_from_ts(b.start_ts) == today_str && b.duration_secs() > 0)
        .collect();

    let mut cat_map: HashMap<Category, u64> = HashMap::new();
    let mut app_map: HashMap<String, (u64, Category)> = HashMap::new();
    let mut tracked_secs = 0u64;
    let mut productive_secs = 0u64;
    let mut switches = 0u32;
    let mut prev_key: Option<String> = None;

    let mut longest_stretch_secs = 0u64;
    let mut current_stretch_secs = 0u64;
    let mut last_prod_end: Option<i64> = None;

    for b in &today_blocks {
        let d = b.duration_secs();
        tracked_secs += d;
        *cat_map.entry(b.category).or_insert(0) += d;
        if b.category.is_productive() {
            productive_secs += d;
            if let Some(prev_end) = last_prod_end
                && b.start_ts - prev_end <= 180
            {
                current_stretch_secs += d;
            } else {
                current_stretch_secs = d;
            }
            last_prod_end = Some(b.end_ts);
            if current_stretch_secs > longest_stretch_secs {
                longest_stretch_secs = current_stretch_secs;
            }
        } else {
            last_prod_end = None;
            current_stretch_secs = 0;
        }

        let key = b.display_key();
        if let Some(pk) = &prev_key
            && pk != &key
        {
            switches += 1;
        }
        prev_key = Some(key.clone());

        let entry = app_map.entry(key).or_insert((0, b.category));
        entry.0 += d;
    }

    let goal_secs = u64::from(data.settings.daily_goal_minutes.max(15)) * 60;
    let goal_pct = ((productive_secs as f64 / goal_secs as f64) * 100.0).round().clamp(0.0, 100.0) as u8;
    let remaining_goal_label = if productive_secs >= goal_secs {
        "Goal hit".to_string()
    } else {
        format!("{} to go", format_duration_short(goal_secs - productive_secs))
    };

    let today_sessions: Vec<FocusBlockListItem> = data
        .sessions
        .iter()
        .filter(|s| date_iso_from_ts(s.started_ts) == today_str)
        .rev()
        .map(|s| {
            let end_ts = s.ended_ts.unwrap_or(s.started_ts + i64::from(s.elapsed_secs));
            FocusBlockListItem {
                id: s.id.clone(),
                time_range: format!("{} to {}", format_local_hm(s.started_ts), format_local_hm(end_ts)),
                task: s.task.clone(),
                duration_label: format_duration_short(u64::from(s.elapsed_secs.max(1))),
                completed: s.completed,
                is_break: s.is_break,
            }
        })
        .collect();

    let blocks_done = data
        .sessions
        .iter()
        .filter(|s| !s.is_break && s.completed && date_iso_from_ts(s.started_ts) == today_str)
        .count() as u32;
    let blocks_target = (data.settings.daily_goal_minutes / 50).clamp(2, 8);

    // Average switches across previous 7 days for comparison
    let avg_switches = average_switches_prev_days(data, today, 7);
    let switches_delta_label = if avg_switches < 1.0 {
        "Baseline today".to_string()
    } else {
        let diff_pct = (((f64::from(switches) - avg_switches) / avg_switches) * 100.0).round() as i32;
        if diff_pct < -5 {
            format!("{}% fewer than usual", diff_pct.abs())
        } else if diff_pct > 5 {
            format!("{}% more than usual", diff_pct)
        } else {
            "On your usual pace".to_string()
        }
    };

    let focus_ratio = if tracked_secs > 0 {
        productive_secs as f64 / tracked_secs as f64
    } else {
        0.0
    };
    let stretch_bonus = (longest_stretch_secs as f64 / 2700.0).min(1.0) * 30.0;
    let flow_score = if tracked_secs < 60 {
        0
    } else {
        (focus_ratio * 70.0 + stretch_bonus).round().clamp(0.0, 100.0) as u8
    };

    let mut category_totals: Vec<CategoryTotalView> = Category::all()
        .into_iter()
        .filter_map(|c| {
            let secs = *cat_map.get(&c).unwrap_or(&0);
            if secs > 0 || matches!(c, Category::DeepWork | Category::Learning | Category::Communication) {
                Some(CategoryTotalView {
                    category: c,
                    label: c.label().to_string(),
                    secs,
                })
            } else {
                None
            }
        })
        .collect();
    category_totals.sort_by(|a, b| b.secs.cmp(&a.secs));

    let mut top_apps: Vec<TopAppView> = app_map
        .into_iter()
        .map(|(name, (secs, category))| TopAppView {
            name,
            secs,
            category,
            category_label: category.label().to_string(),
        })
        .collect();
    top_apps.sort_by(|a, b| b.secs.cmp(&a.secs));
    top_apps.truncate(6);

    let timeline = merge_timeline_segments(&today_blocks);
    let streak_days = compute_streak(data, today);
    let insights = compute_insights(&today_blocks, &top_apps, longest_stretch_secs);

    let shutdown_hour = data.settings.shutdown_hour % 24;
    let shutdown_label = {
        let dummy = Local.with_ymd_and_hms(2026, 1, 1, u32::from(shutdown_hour), 0, 0).single();
        dummy
            .map(|dt| format!("Shutdown at {}", dt.format("%l %p").to_string().trim()))
            .unwrap_or_else(|| format!("Shutdown at {shutdown_hour}:00"))
    };

    TodaySnapshot {
        date_label: now_local.format("%A, %b %-d").to_string(),
        date_iso: today_str,
        shutdown_label,
        goal_secs,
        tracked_secs,
        productive_secs,
        goal_pct,
        remaining_goal_label,
        blocks_done,
        blocks_target,
        flow_score,
        in_flow_mins: (longest_stretch_secs / 60) as u32,
        switches,
        switches_delta_label,
        longest_stretch_mins: (longest_stretch_secs / 60) as u32,
        streak_days,
        category_totals,
        timeline,
        focus_blocks: today_sessions,
        top_apps,
        insights,
    }
}

fn average_switches_prev_days(data: &PersistedData, today: NaiveDate, days: i64) -> f64 {
    let mut totals = HashMap::<String, (Option<String>, u32)>::new();
    for b in &data.blocks {
        let d_str = date_iso_from_ts(b.start_ts);
        if let Ok(d) = NaiveDate::parse_from_str(&d_str, "%Y-%m-%d") {
            let delta = (today - d).num_days();
            if delta >= 1 && delta <= days {
                let entry = totals.entry(d_str).or_insert((None, 0));
                let key = b.display_key();
                if let Some(prev) = &entry.0
                    && prev != &key
                {
                    entry.1 += 1;
                }
                entry.0 = Some(key);
            }
        }
    }
    if totals.is_empty() {
        return 0.0;
    }
    let sum: u32 = totals.values().map(|(_, c)| *c).sum();
    f64::from(sum) / totals.len() as f64
}

fn merge_timeline_segments(blocks: &[&ActivityBlock]) -> Vec<TimelineSegmentView> {
    let mut out: Vec<TimelineSegmentView> = Vec::new();
    for b in blocks {
        let label = b.display_key();
        if let Some(last) = out.last_mut()
            && last.category == b.category
            && b.start_ts - last.end_ts <= 90
        {
            last.end_ts = last.end_ts.max(b.end_ts);
            let dur = last.end_ts.saturating_sub(last.start_ts) as u64;
            last.duration_label = format_duration_short(dur);
            last.time_range = format!("{} to {}", format_local_hm(last.start_ts), format_local_hm(last.end_ts));
            if last.label != label && dur < 300 {
                last.label = label;
            }
            continue;
        }
        let dur = b.duration_secs();
        out.push(TimelineSegmentView {
            start_ts: b.start_ts,
            end_ts: b.end_ts,
            label,
            time_range: format!("{} to {}", format_local_hm(b.start_ts), format_local_hm(b.end_ts)),
            duration_label: format_duration_short(dur),
            category: b.category,
            category_label: b.category.label().to_string(),
            in_focus: b.focus_session_id.is_some(),
        });
    }
    out
}

fn compute_insights(
    today_blocks: &[&ActivityBlock],
    top_apps: &[TopAppView],
    longest_stretch_secs: u64,
) -> Vec<InsightView> {
    let mut items = Vec::new();
    if today_blocks.is_empty() {
        items.push(InsightView {
            kind: "empty".into(),
            title: "Automatic tracking is active".into(),
            detail: "Work normally. Apps, projects, and domains appear here locally.".into(),
        });
        return items;
    }

    // Best hour bucket for deep work
    let mut by_hour = [0u64; 24];
    for b in today_blocks {
        if b.category.is_productive()
            && let Some(dt) = DateTime::<Utc>::from_timestamp(b.start_ts, 0)
        {
            let h = dt.with_timezone(&Local).hour() as usize;
            by_hour[h] += b.duration_secs();
        }
    }
    if let Some((best_hour, secs)) = by_hour.iter().enumerate().max_by_key(|(_, s)| *s)
        && *secs >= 600
    {
        items.push(InsightView {
            kind: "peak".into(),
            title: format!("Strongest focus window around {}:00", best_hour),
            detail: format!("{} of deep work and learning logged in that hour.", format_duration_short(*secs)),
        });
    }

    if longest_stretch_secs >= 1500 {
        items.push(InsightView {
            kind: "stretch".into(),
            title: format!("Longest uninterrupted stretch: {}", format_duration_short(longest_stretch_secs)),
            detail: "Keep distractions on Remind mode to protect blocks like this.".into(),
        });
    }

    if let Some(d) = top_apps.iter().find(|a| a.category == Category::Distraction && a.secs >= 120) {
        items.push(InsightView {
            kind: "drift".into(),
            title: format!("{} pulled you out for {}", d.name, format_duration_short(d.secs)),
            detail: "Open Settings to keep it on Remind or switch it to Block.".into(),
        });
    }

    if items.is_empty() {
        items.push(InsightView {
            kind: "pace".into(),
            title: "Steady session building".into(),
            detail: "Complete a 25-minute focus block to unlock flow insights.".into(),
        });
    }
    items
}

pub fn compute_week(data: &PersistedData, now_ts: i64) -> Vec<DaySummaryView> {
    let now_local = DateTime::<Utc>::from_timestamp(now_ts, 0)
        .map(|dt| dt.with_timezone(&Local))
        .unwrap_or_else(Local::now);
    let today = now_local.date_naive();
    let offset_from_mon = today.weekday().num_days_from_monday() as i64;
    let monday = today - Duration::days(offset_from_mon);
    let confirmed_set: HashSet<&str> = data.confirmed_dates.iter().map(String::as_str).collect();

    (0..7)
        .map(|idx| {
            let day = monday + Duration::days(idx);
            let iso = day.format("%Y-%m-%d").to_string();
            let blocks: Vec<&ActivityBlock> = data
                .blocks
                .iter()
                .filter(|b| date_iso_from_ts(b.start_ts) == iso && b.duration_secs() > 0)
                .collect();
            let tracked_secs: u64 = blocks.iter().map(|b| b.duration_secs()).sum();
            let deep_secs: u64 = blocks
                .iter()
                .filter(|b| b.category.is_productive())
                .map(|b| b.duration_secs())
                .sum();
            let planned = data
                .planned
                .iter()
                .filter(|p| p.date == iso)
                .cloned()
                .collect();
            DaySummaryView {
                date: iso.clone(),
                weekday_short: day.format("%a").to_string(),
                day_num: day.format("%-d").to_string(),
                is_today: day == today,
                tracked_secs,
                deep_secs,
                confirmed: confirmed_set.contains(iso.as_str()),
                segments: merge_timeline_segments(&blocks),
                planned,
            }
        })
        .collect()
}

pub fn compute_streak(data: &PersistedData, today: NaiveDate) -> u32 {
    let mut active_days = HashSet::<NaiveDate>::new();
    let mut deep_per_day: HashMap<NaiveDate, u64> = HashMap::new();

    for s in &data.sessions {
        if !s.is_break
            && s.completed
            && let Ok(d) = NaiveDate::parse_from_str(&date_iso_from_ts(s.started_ts), "%Y-%m-%d")
        {
            active_days.insert(d);
        }
    }
    for b in &data.blocks {
        if b.category.is_productive()
            && let Ok(d) = NaiveDate::parse_from_str(&date_iso_from_ts(b.start_ts), "%Y-%m-%d")
        {
            *deep_per_day.entry(d).or_insert(0) += b.duration_secs();
        }
    }
    for (d, secs) in deep_per_day {
        if secs >= 1800 {
            active_days.insert(d);
        }
    }

    let mut streak = 0u32;
    let mut cursor = if active_days.contains(&today) {
        today
    } else {
        today - Duration::days(1)
    };
    while active_days.contains(&cursor) {
        streak += 1;
        cursor -= Duration::days(1);
    }
    streak
}

pub fn compute_achievements(data: &PersistedData, now_ts: i64) -> Vec<AchievementView> {
    let now_local = DateTime::<Utc>::from_timestamp(now_ts, 0)
        .map(|dt| dt.with_timezone(&Local))
        .unwrap_or_else(Local::now);
    let today = now_local.date_naive();
    let streak = compute_streak(data, today);

    let completed_focus: Vec<&crate::model::FocusSession> = data
        .sessions
        .iter()
        .filter(|s| !s.is_break && s.completed)
        .collect();
    let total_focus_count = completed_focus.len() as u32;
    let zero_drift_session = completed_focus.iter().any(|s| s.distractions == 0 && s.elapsed_secs >= 1200);
    let marathon = completed_focus.iter().any(|s| s.elapsed_secs >= 5400);
    let early_bird = completed_focus.iter().any(|s| {
        DateTime::<Utc>::from_timestamp(s.started_ts, 0)
            .map(|dt| dt.with_timezone(&Local).hour() < 9)
            .unwrap_or(false)
    });
    let night_owl = completed_focus.iter().any(|s| {
        DateTime::<Utc>::from_timestamp(s.started_ts, 0)
            .map(|dt| dt.with_timezone(&Local).hour() >= 21)
            .unwrap_or(false)
    });

    let mut deep_by_day: HashMap<String, u64> = HashMap::new();
    for b in &data.blocks {
        if b.category.is_productive() {
            *deep_by_day.entry(date_iso_from_ts(b.start_ts)).or_insert(0) += b.duration_secs();
        }
    }
    let best_day_secs = deep_by_day.values().copied().max().unwrap_or(0);
    let total_deep_hours = deep_by_day.values().sum::<u64>() / 3600;
    let planner_count = data.planned.len() as u32;
    let confirmed_count = data.confirmed_dates.len() as u32;

    let pct = |val: u64, goal: u64| -> u8 { ((val as f64 / goal as f64) * 100.0).round().clamp(0.0, 100.0) as u8 };

    vec![
        ach("first_focus", "First focus", "Complete your first focus session", total_focus_count >= 1, pct(u64::from(total_focus_count), 1)),
        ach("zero_drift", "Locked in", "Finish a 20m+ session with zero drift", zero_drift_session, if zero_drift_session { 100 } else { 0 }),
        ach("early_bird", "Early bird", "Complete a focus block before 9 AM", early_bird, if early_bird { 100 } else { 0 }),
        ach("five_day_streak", "Five-day streak", "Protect deep work 5 days in a row", streak >= 5, pct(u64::from(streak), 5)),
        ach("four_hour_day", "Four-hour day", "Log 4 hours of deep work in one day", best_day_secs >= 14400, pct(best_day_secs, 14400)),
        ach("marathon", "Deep diver", "Complete a 90-minute focus session", marathon, if marathon { 100 } else { 0 }),
        ach("planner", "Planner", "Schedule 3 focus blocks in Calendar", planner_count >= 3, pct(u64::from(planner_count), 3)),
        ach("confirmed_week", "Accounted for", "Confirm 5 days in Calendar", confirmed_count >= 5, pct(u64::from(confirmed_count), 5)),
        ach("ten_sessions", "Ritual", "Finish 10 focus sessions", total_focus_count >= 10, pct(u64::from(total_focus_count), 10)),
        ach("twenty_five_hours", "Craftsman", "Accumulate 25 hours of deep work", total_deep_hours >= 25, pct(total_deep_hours, 25)),
        ach("night_owl", "Night shift", "Complete a session after 9 PM", night_owl, if night_owl { 100 } else { 0 }),
        ach("week_warrior", "Week warrior", "Keep a 7-day focus streak", streak >= 7, pct(u64::from(streak), 7)),
    ]
}

fn ach(id: &str, title: &str, subtitle: &str, unlocked: bool, progress_pct: u8) -> AchievementView {
    AchievementView {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        unlocked,
        unlocked_date: None,
        progress_pct,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_full_size_island_moves_to_the_new_size_once() {
        let mut data = PersistedData::new();
        data.version = 3;
        (data.settings.notch_scale, data.settings.pill_scale) = (1.0, 1.25);
        upgrade(&mut data);
        assert_eq!((data.settings.notch_scale, data.settings.pill_scale), (0.85, 1.25));
        // Full size chosen from now on is kept.
        data.settings.notch_scale = 1.0;
        upgrade(&mut data);
        assert_eq!(data.settings.notch_scale, 1.0);
    }

    #[test]
    fn a_saved_card_list_gains_the_to_do_card_once() {
        let mut data = PersistedData::new();
        data.version = 1;
        data.settings.cards = vec!["timer".into(), "music".into()];
        upgrade(&mut data);
        assert_eq!(data.settings.cards, ["timer", "todo", "meeting", "music"]);
        // Taken out afterwards, it stays out.
        data.settings.cards.remove(1);
        upgrade(&mut data);
        assert_eq!(data.settings.cards, ["timer", "meeting", "music"]);
    }

    use super::*;
    use crate::model::FocusSession;

    #[test]
    fn an_install_from_before_the_rename_keeps_its_folder() {
        let roaming = std::env::temp_dir().join(format!("sundive-name-{}", std::process::id()));
        let _ = fs::remove_dir_all(&roaming);
        assert_eq!(data_dir_in(&roaming), roaming.join("Sundive"));
        fs::create_dir_all(roaming.join("DayGlassWin")).unwrap();
        fs::write(roaming.join("DayGlassWin").join("data.json"), "{}").unwrap();
        // Even when something else has already made the new folder.
        fs::create_dir_all(roaming.join("Sundive")).unwrap();
        assert_eq!(data_dir_in(&roaming), roaming.join("DayGlassWin"));
        let _ = fs::remove_dir_all(&roaming);
    }

    #[test]
    fn computes_today_totals_and_switches() {
        let mut data = PersistedData::new();
        let now = Local::now().timestamp();
        let base = now - 3600;
        data.blocks.push(ActivityBlock {
            start_ts: base,
            end_ts: base + 1200,
            app: "VS Code".into(),
            project: Some("island".into()),
            domain: None,
            category: Category::DeepWork,
            focus_session_id: Some("s1".into()),
        });
        data.blocks.push(ActivityBlock {
            start_ts: base + 1210,
            end_ts: base + 1510,
            app: "Edge".into(),
            project: None,
            domain: Some("docs.rs".into()),
            category: Category::Learning,
            focus_session_id: Some("s1".into()),
        });
        data.sessions.push(FocusSession {
            id: "s1".into(),
            task: "Build Rust island".into(),
            is_break: false,
            planned_secs: 1500,
            started_ts: base,
            ended_ts: Some(base + 1500),
            elapsed_secs: 1500,
            completed: true,
            distractions: 0,
            on_task_secs: 1500,
        });

        let today = compute_today(&data, now);
        assert_eq!(today.tracked_secs, 1500);
        assert_eq!(today.productive_secs, 1500);
        assert_eq!(today.switches, 1);
        assert_eq!(today.blocks_done, 1);
        assert!(today.flow_score >= 80);

        let achs = compute_achievements(&data, now);
        assert!(achs.iter().find(|a| a.id == "first_focus").unwrap().unlocked);
        assert!(achs.iter().find(|a| a.id == "zero_drift").unwrap().unlocked);
    }

    #[test]
    fn atomic_save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("dayglass-test-{}", Local::now().timestamp_nanos_opt().unwrap_or(1)));
        let mut data = PersistedData::new();
        data.settings.last_task = "Ship test".into();
        save_data_atomic(&dir, &data).unwrap();
        let loaded = load_data(&dir);
        assert_eq!(loaded.settings.last_task, "Ship test");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod settings_upgrade {
    use crate::model::PersistedData;

    /// Data written before the island settings existed must load with its values intact.
    #[test]
    fn older_data_file_keeps_its_values() {
        let old = r#"{"version":1,"settings":{"daily_goal_minutes":300,"island_mode":"pill","last_task":"Old task","rules":[]},"sessions":[]}"#;
        let data: PersistedData = serde_json::from_str(old).expect("old data must parse");
        assert_eq!(data.settings.daily_goal_minutes, 300);
        assert_eq!(data.settings.last_task, "Old task");
        assert_eq!(data.settings.display, "primary");
        assert_eq!(data.settings.notch_width, 196);
        assert!(data.settings.detect_builds);
    }
}
