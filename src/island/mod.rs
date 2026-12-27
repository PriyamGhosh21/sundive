//! The native island: one layered window per chosen monitor, drawn with Direct2D.
//! It owns only view state; every change to app data goes out as a `UiMessage`.

mod ask;
mod cards;
mod clips;
mod files;
mod home;
mod menu;
mod meet;
mod mine;
mod todos;
pub mod pixel;
mod pointer;
mod render;
pub mod scene;
mod win;

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Datelike, Months, NaiveDate};

use windows::Win32::Foundation::{HWND, POINT, SIZE};

pub use self::scene::Model;
pub use self::win::WinEvent as IslandEvent;
use self::render::Renderer;
use self::scene::{
    ARRIVE, BAR_H, Card, Hit, Look, Page, PageState, Scene, Strip, Toggle, View, Widget, art_moving, body_size, build,
    dial_fraction, dial_minutes,
};
use self::win::{Monitor, WinEvent};
use crate::UiMessage;
use crate::alerts::{Alert, Open};
use crate::assistant::Mic;
use crate::approvals::{Answer, Kind, Pending};
use crate::assistant::Talk;
use crate::usage::Usage;
use crate::clipboard::{self, Content, History};
use crate::cursor::{self, Shape as Pointing};
use crate::picture::Thumb;
use crate::shelf::Shelf;
use crate::feeds::{CalendarState, WeatherState};
use crate::media::MediaInfo;
use crate::system::{SystemCmd, SystemInfo};
use crate::model::{AgentState, IslandMode, IslandPhase, MonitorChoice, NoiseKind};

const COLLAPSE_AFTER: Duration = Duration::from_millis(650);
/// The full menu is wide, so the pointer gets longer to find its way back.
const COLLAPSE_MENU_AFTER: Duration = Duration::from_millis(1400);
/// Pointer travel, in pixels, that turns a press into a drag.
const DRAG_SLOP: i32 = 5;
const FRAME: Duration = Duration::from_millis(16);
/// A card under the pointer stays a little longer.
const ALERT_HOLD: Duration = Duration::from_millis(1500);
/// One notch of a mouse wheel; touchpads send it in small pieces.
const WHEEL_STEP: i32 = 120;
/// Keeps one touchpad swipe from racing through every card.
const WHEEL_REST: Duration = Duration::from_millis(110);
/// How long after an agent's card appears before a click on it counts.
const ARM_AFTER: Duration = Duration::from_millis(700);
/// How long the pointer rests on the closed bar before it opens.
const PEEK_AFTER: Duration = Duration::from_millis(350);
/// How long a meeting's answer stays dropped down, if not put away.
const ANSWER_SECS: i64 = 90;
const TUCK_AFTER: Duration = Duration::from_millis(700);
/// How long the size card waits after the pointer leaves it.
const RESIZE_GRACE: Duration = Duration::from_secs(3);
/// How far a new card slides in from.
const SLIDE: f32 = 36.0;
/// Music bars and spinners: smooth enough, and cheap.
const AMBIENT_FRAME: Duration = Duration::from_millis(60);

/// Everything the island shows that is not saved with the app's data.
#[derive(Default)]
pub struct Live {
    pub media: Option<MediaInfo>,
    pub system: Arc<SystemInfo>,
    pub clipboard: History,
    pub shelf: Shelf,
    pub weather: Arc<WeatherState>,
    pub events: Arc<CalendarState>,
    pub usage: Arc<Usage>,
    pub ai: Arc<Talk>,
    /// The YouTube Music window exists, shown or not.
    pub player: bool,
    pub meeting: Arc<crate::meeting::View>,
    /// Lists the chosen model is reading now.
    pub reading: usize,
}

/// What a held mouse button is doing.
enum Drag {
    Dial,
    NoiseVolume,
    SystemVolume,
    Look(Look),
    PointerSize,
    /// A press on a shelf file: travel drags it out, a click opens it.
    File { index: usize, cursor: (i32, i32) },
    /// Moving the bar; a press that does not travel is a click.
    Move { cursor: (i32, i32), from: (i32, i32), moved: bool, click: Option<Hit> },
}

/// Moves `value` a step of `dt` seconds towards `target` as a lightly damped spring, which
/// overshoots a little and settles in about a third of a second.
fn spring(value: &mut f32, speed: &mut f32, target: f32, dt: f32) {
    const STIFFNESS: f32 = 340.0;
    const DAMPING: f32 = 29.0;
    let mut left = dt;
    while left > 0.0 {
        let step = left.min(1.0 / 240.0);
        *speed += (STIFFNESS * (target - *value) - DAMPING * *speed) * step;
        *value += *speed * step;
        left -= step;
    }
    if (target - *value).abs() < 0.4 && speed.abs() < 6.0 {
        (*value, *speed) = (target, 0.0);
    }
}

#[cfg(test)]
mod spring_tests {
    #[test]
    fn a_resize_settles_quickly_with_a_small_overshoot() {
        let (mut value, mut speed, mut most, mut frames) = (34.0, 0.0, 34.0f32, 0);
        while (value, speed) != (234.0, 0.0) {
            super::spring(&mut value, &mut speed, 234.0, 1.0 / 60.0);
            most = most.max(value);
            frames += 1;
            assert!(frames < 40, "still moving at {value}");
        }
        assert!(most > 234.5 && most < 242.0, "{most}");
    }
}

struct Window {
    hwnd: HWND,
    monitor: Monitor,
    size: (f32, f32, f32),
    scene: Scene,
    /// Screen position of the window and the logical x at its left edge.
    at: POINT,
    origin_x: f32,
    scale: f32,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    visible: bool,
    /// How fast the size is changing, and when it was last moved on.
    speed: (f32, f32, f32),
    stepped: Instant,
    /// What is shown, in short, and since when; then the card in it, and since when.
    showing: String,
    since: Instant,
    card: Card,
    turned: Instant,
    /// The blur behind the island while Liquid Glass is on.
    backdrop: Option<HWND>,
}

pub struct Island {
    renderer: Renderer,
    windows: Vec<Window>,
    model: Option<Model>,
    started: Instant,
    /// The window the user is working in; only it opens up.
    active: isize,
    strip: Strip,
    editing: Option<(String, bool)>,
    selected_minutes: u32,
    saved_preset: u32,
    agent: Option<String>,
    keyboard: Option<Hit>,
    previous_foreground: Option<HWND>,
    collapse_at: Option<Instant>,
    drag: Option<Drag>,
    next_frame: Option<Instant>,
    display: String,
    page: Page,
    /// The calendar page's month and day; `None` follows today.
    month: Option<NaiveDate>,
    day: Option<NaiveDate>,
    pinned: bool,
    /// Minutes under the pointer while the sun is dragged.
    dial: Option<u32>,
    copied: Option<u64>,
    /// What the Home, Clipboard and Files pages keep.
    pages: PageState,
    /// What the Pointer page's previews were drawn from.
    previewed: Option<cursor::Config>,
    /// The clipboard search box has the keyboard.
    finding: bool,
    /// A shelf file is being dragged to another program.
    dragging_out: bool,
    /// The middle view is being customised, on the tab for My card or for the cards.
    arranging: Option<bool>,
    /// Where the bar is while it is being moved, before that is saved.
    moving: Option<(i32, i32)>,
    /// The card being shown and when it goes, and one that a smaller card is covering.
    alert: Option<(Arc<Alert>, Instant)>,
    held: Option<Arc<Alert>>,
    /// The middle view's card, its slide-in, and the card to open on next time if not the home one.
    card: Card,
    slide: f32,
    open_on: Option<Card>,
    wheel: i32,
    wheel_at: Instant,
    sizing: Option<f32>,
    /// The meeting answer that has been put away.
    answer_closed: u32,
    /// When a resting pointer opens the island; off until it has left once after a close.
    peek_at: Option<Instant>,
    peek_ready: bool,
    /// An auto-hidden bar shows while the pointer is near and a moment after.
    revealed: bool,
    tuck_at: Option<Instant>,
    bars: Vec<win::Bar>,
    /// Agent prompts waiting, oldest first, and progress through the one on show.
    asks: Vec<Arc<Pending>>,
    ask_id: u64,
    ask_step: usize,
    answers: Vec<String>,
    chosen: Vec<usize>,
    /// Clicks count from here, so a card appearing under the pointer is not answered by accident.
    armed_at: Instant,
    /// Whether the click or key being handled came from a device.
    real_input: bool,
    refused: bool,
    /// Text for the "Ask AI" box, and whether the keyboard is in it rather than the task name.
    draft: String,
    prompting: bool,
    /// What is being typed is a song to search for.
    searching: bool,
    /// A task half typed for the to-do list, and whether the keyboard is in its box.
    note: String,
    noting: bool,
}

impl Island {
    pub fn new(sink: impl Fn(isize, WinEvent) + 'static) -> windows::core::Result<Self> {
        win::set_sink(sink);
        Ok(Self {
            renderer: Renderer::new()?,
            windows: Vec::new(),
            model: None,
            started: Instant::now(),
            active: 0,
            strip: Strip::None,
            editing: None,
            selected_minutes: 50,
            saved_preset: 0,
            agent: None,
            keyboard: None,
            previous_foreground: None,
            collapse_at: None,
            drag: None,
            next_frame: None,
            display: String::new(),
            page: Page::Home,
            month: None,
            day: None,
            pinned: false,
            dial: None,
            copied: None,
            pages: PageState::default(),
            previewed: None,
            finding: false,
            dragging_out: false,
            arranging: None,
            moving: None,
            alert: None,
            held: None,
            card: Card::Timer,
            slide: 0.0,
            open_on: None,
            wheel: 0,
            wheel_at: Instant::now(),
            sizing: None,
            answer_closed: 0,
            peek_at: None,
            peek_ready: true,
            revealed: false,
            tuck_at: None,
            bars: Vec::new(),
            asks: Vec::new(),
            ask_id: 0,
            ask_step: 0,
            answers: Vec::new(),
            chosen: Vec::new(),
            armed_at: Instant::now(),
            real_input: false,
            refused: false,
            draft: String::new(),
            prompting: false,
            searching: false,
            note: String::new(),
            noting: false,
        })
    }

    /// The card to show the next time the island opens, or now if it is open.
    pub fn open_on(&mut self, card: Card) {
        if self.phase() == IslandPhase::Expanded {
            let _ = self.show_card(card, 1.0);
            self.render();
        } else {
            self.open_on = Some(card);
        }
    }

    pub fn set_asks(&mut self, asks: Vec<Arc<Pending>>) {
        let id = asks.first().map_or(0, |a| a.id);
        self.asks = asks;
        if id != self.ask_id {
            self.ask_id = id;
            self.next_step(0);
            self.answers.clear();
            self.armed_at = Instant::now() + ARM_AFTER;
        }
        self.render();
    }

    fn next_step(&mut self, step: usize) {
        (self.ask_step, self.refused) = (step, false);
        self.chosen.clear();
    }

    /// Answering an agent takes a real click or key press, a moment after the card appears.
    fn may_answer(&mut self) -> bool {
        if !self.real_input {
            self.refused = true;
            return false;
        }
        Instant::now() >= self.armed_at
    }

    fn answer(&mut self, hit: &Hit) -> Option<UiMessage> {
        let ask = self.asks.first()?.clone();
        let reply = |answer| Some(UiMessage::Answer { id: ask.id, answer });
        if *hit == Hit::AskElsewhere {
            return reply(Answer::Elsewhere);
        }
        if !self.may_answer() {
            return None;
        }
        match (hit, &ask.request.kind) {
            (Hit::AskAllow, _) if ask::can_allow(&ask) => reply(Answer::Allow),
            (Hit::AskDeny, Kind::Permission { .. }) => reply(Answer::Deny),
            (Hit::AskOption(i), Kind::Question { questions }) => {
                let question = questions.get(self.ask_step)?;
                let label = question.options.get(*i)?.label.clone();
                if question.multi {
                    match self.chosen.iter().position(|c| c == i) {
                        Some(at) => {
                            self.chosen.remove(at);
                        }
                        None => self.chosen.push(*i),
                    }
                    return None;
                }
                self.answers.push(label);
                self.after_question(questions.len(), ask.id)
            }
            (Hit::AskSend, Kind::Question { questions }) => {
                let question = questions.get(self.ask_step)?;
                self.chosen.sort_unstable();
                let labels: Vec<&str> =
                    self.chosen.iter().filter_map(|&i| question.options.get(i)).map(|o| o.label.as_str()).collect();
                if labels.is_empty() {
                    return None;
                }
                self.answers.push(labels.join(", "));
                self.after_question(questions.len(), ask.id)
            }
            _ => None,
        }
    }

    fn after_question(&mut self, count: usize, id: u64) -> Option<UiMessage> {
        if self.answers.len() < count {
            self.next_step(self.answers.len());
            self.armed_at = Instant::now() + ARM_AFTER / 2;
            return None;
        }
        Some(UiMessage::Answer { id, answer: Answer::Answers(std::mem::take(&mut self.answers)) })
    }

    pub fn show_alert(&mut self, alert: Alert) {
        if let Some((shown, _)) = &self.alert
            && alert.small
            && !shown.small
        {
            self.held = Some(shown.clone());
        }
        let until = Instant::now() + Duration::from_secs_f32(alert.seconds);
        self.alert = Some((Arc::new(alert), until));
        self.render();
    }

    pub fn monitor_choices() -> Vec<MonitorChoice> {
        win::monitors()
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let (w, h) = (m.rect.2 - m.rect.0, m.rect.3 - m.rect.1);
                let primary = if m.primary { " (main)" } else { "" };
                MonitorChoice { id: m.id, label: format!("Display {}{primary} · {w}×{h}", i + 1) }
            })
            .collect()
    }

    /// Returns messages for the app (a task name saved because the view closed, say).
    pub fn set_model(&mut self, model: Model) -> Vec<UiMessage> {
        let mut out = Vec::new();
        // Adopt the saved preset only when it changes, so an unstarted choice survives updates.
        let preset = model.settings.last_preset_minutes.clamp(1, 180);
        if preset != self.saved_preset {
            self.saved_preset = preset;
            self.selected_minutes = preset;
        }
        // Closing under a resting pointer must not open it again at once.
        let closed = model.phase == IslandPhase::Compact
            && self.model.as_ref().is_some_and(|m| m.phase != IslandPhase::Compact);
        if closed && self.windows.iter().any(|w| w.hover.is_some()) {
            self.peek_ready = false;
        }
        if model.phase != IslandPhase::Compact {
            self.peek_at = None;
        }
        // Each time the island opens it starts on the home card.
        let was_open = self.model.as_ref().is_some_and(|m| m.phase == IslandPhase::Expanded);
        if model.phase == IslandPhase::Expanded && !was_open {
            self.card = self.open_on.take().unwrap_or_else(|| model.home_card());
            (self.slide, self.wheel) = (0.0, 0);
        }
        if !matches!(model.phase, IslandPhase::Expanded | IslandPhase::Full) {
            self.strip = Strip::None;
            out.extend(self.end_edit(true));
            self.release_keyboard();
            self.collapse_at = None;
            self.pinned = false;
        }
        if !matches!(model.phase, IslandPhase::Expanded | IslandPhase::Full) {
            (self.month, self.day, self.copied) = (None, None, None);
        }
        if model.phase != IslandPhase::Expanded {
            self.arranging = None;
        }
        if model.phase != IslandPhase::Full {
            let pointers = std::mem::take(&mut self.pages.pointers);
            self.pages = PageState { pointers, ..PageState::default() };
        }
        if !matches!(self.drag, Some(Drag::Move { .. })) {
            self.moving = None;
        }
        if let Some(media) = model.media.as_ref() {
            self.renderer.set_art(media.art_id, media.art.as_ref().map(|a| a.as_slice()));
        }
        let display_changed = self.display != model.settings.display;
        self.display.clone_from(&model.settings.display);
        self.model = Some(model);
        if display_changed || self.windows.is_empty() {
            self.sync_windows();
        }
        self.render();
        out
    }

    fn targets(&self, monitors: &[Monitor]) -> Vec<Monitor> {
        let chosen: Vec<Monitor> = match self.display.as_str() {
            "all" => monitors.to_vec(),
            "follow" => {
                let under = win::cursor_monitor();
                monitors.iter().filter(|m| m.handle == under).cloned().collect()
            }
            "primary" => Vec::new(),
            id => monitors.iter().filter(|m| m.id == id).cloned().collect(),
        };
        // An unplugged choice falls back to the main display.
        if chosen.is_empty() { monitors.first().cloned().into_iter().collect() } else { chosen }
    }

    fn sync_windows(&mut self) {
        let targets = self.targets(&win::monitors());
        while self.windows.len() > targets.len() {
            if let Some(w) = self.windows.pop() {
                if let Some(backdrop) = w.backdrop {
                    win::destroy(backdrop);
                }
                win::destroy(w.hwnd);
            }
        }
        for (i, monitor) in targets.into_iter().enumerate() {
            match self.windows.get_mut(i) {
                Some(w) => w.monitor = monitor,
                None => {
                    let Some(hwnd) = win::create_window() else { continue };
                    self.windows.push(Window {
                        hwnd,
                        monitor,
                        size: (0.0, 0.0, 0.0),
                        scene: Scene::default(),
                        at: POINT::default(),
                        origin_x: 0.0,
                        scale: 1.0,
                        hover: None,
                        pressed: None,
                        visible: false,
                        speed: (0.0, 0.0, 0.0),
                        stepped: Instant::now(),
                        showing: String::new(),
                        since: Instant::now(),
                        card: Card::Timer,
                        turned: Instant::now(),
                        backdrop: None,
                    });
                }
            }
        }
        if !self.windows.iter().any(|w| w.hwnd.0 as isize == self.active) {
            self.active = self.windows.first().map_or(0, |w| w.hwnd.0 as isize);
        }
    }

    fn view(&self, window: &Window, model: &Model) -> View {
        let active = window.hwnd.0 as isize == self.active;
        // Nudges and session results show everywhere; opening up happens in one place.
        let phase = match model.phase {
            IslandPhase::Expanded | IslandPhase::Agent | IslandPhase::Full if !active => IslandPhase::Compact,
            other => other,
        };
        // An open microphone is never hidden behind a card or a tucked bar.
        let mic = model.ai.mic != Mic::Off;
        View {
            phase,
            strip: self.strip,
            editing: self.editing.clone().filter(|_| active && !self.prompting && !self.searching && !self.finding && !self.noting),
            note: match &self.editing {
                Some((text, _)) if self.noting => text.clone(),
                _ => self.note.clone(),
            },
            noting: active && self.noting && self.editing.is_some(),
            query: self.editing.as_ref().filter(|_| active && self.searching).map(|(text, _)| text.clone()),
            draft: match &self.editing {
                Some((text, _)) if self.prompting => text.clone(),
                _ => self.draft.clone(),
            },
            typing: active && self.prompting && self.editing.is_some(),
            selected_minutes: self.selected_minutes,
            agent: self.agent.clone(),
            hover: window.hover.clone(),
            pressed: window.pressed.clone(),
            keyboard: self.keyboard.clone().filter(|_| active),
            opened: ARRIVE,
            age: ARRIVE,
            time: self.started.elapsed().as_secs_f32(),
            page: self.page,
            month: self.month.unwrap_or_else(|| first_of_month(model.now.date_naive())),
            day: self.day.unwrap_or_else(|| model.now.date_naive()),
            pinned: self.pinned,
            dial: self.dial.filter(|_| active),
            copied: self.copied.clone(),
            alert: self.alert.as_ref().filter(|_| !mic).map(|a| a.0.clone()),
            card: self.card,
            slide: self.slide,
            sizing: self.sizing,
            answer: (model.meeting.stage == crate::meeting::Stage::Recording)
                .then(|| model.meeting.answers.last())
                .flatten()
                .filter(|a| a.id != self.answer_closed && model.now.timestamp() - a.at < ANSWER_SECS)
                .cloned(),
            tucked: model.settings.auto_hide
                && !mic
                && phase == IslandPhase::Compact
                && !self.revealed
                && self.alert.is_none()
                && self.asks.is_empty()
                && model.meeting.stage == crate::meeting::Stage::Idle,
            ask: self.asks.first().cloned(),
            ask_step: self.ask_step,
            chosen: self.chosen.clone(),
            more: self.asks.len().saturating_sub(1),
            refused: self.refused,
            pages: self.page_state(active),
            arranging: self.arranging,
        }
    }

    fn page_state(&self, active: bool) -> PageState {
        let mut pages = self.pages.clone();
        pages.searching = active && self.finding;
        if self.finding
            && let Some((text, _)) = &self.editing
        {
            pages.search.clone_from(text);
        }
        pages
    }

    /// Draws the Pointer page's previews again when the pointer chosen has changed.
    fn draw_previews(&mut self, model: &Model) {
        if self.page != Page::Pointer || model.phase != IslandPhase::Full {
            return;
        }
        // The size only changes how large they are shown.
        let config = cursor::Config { size: 0, ..cursor::config(&model.settings) };
        if self.previewed == Some(config) && !self.pages.pointers.is_empty() {
            return;
        }
        let shapes = [Pointing::Arrow, Pointing::Hand, Pointing::Text, Pointing::Move, Pointing::SizeWe];
        let drawn: Vec<Arc<Thumb>> = shapes.into_iter().map(|s| Arc::new(cursor::preview(config, s, 112))).collect();
        self.pages.pointers = Arc::new(drawn);
        self.previewed = Some(config);
    }

    /// Whether what the island shows is not for the others in a call.
    fn private(&self) -> bool {
        let Some(m) = &self.model else { return false };
        m.settings.hide_from_capture
            || m.meeting.stage != crate::meeting::Stage::Idle
            || (m.phase == IslandPhase::Full && self.page == Page::Meeting)
            || (m.phase == IslandPhase::Expanded && self.card == Card::Meeting)
            // The card that names a meeting's notes.
            || self.alert.as_ref().is_some_and(|a| a.0.open == Open::Meeting)
    }

    /// Draws, then sees that the windows are out of screen shares while they should be.
    fn render(&mut self) {
        let hide = self.private();
        // Before drawing for a window already there, after it for one just made.
        self.conceal(hide);
        self.draw_windows();
        self.conceal(hide);
    }

    fn conceal(&self, hide: bool) {
        for w in &self.windows {
            win::hide_from_capture(w.hwnd, hide);
            if let Some(backdrop) = w.backdrop {
                win::hide_from_capture(backdrop, hide);
            }
        }
        for bar in &self.bars {
            bar.hide_from_capture(hide);
        }
    }

    /// Draws every window at its current animation step and schedules the next one.
    fn draw_windows(&mut self) {
        let Some(model) = self.model.clone() else { return };
        self.place_bars(&model);
        self.draw_previews(&model);
        let fullscreen_monitor =
            (model.settings.auto_hide_fullscreen && model.fullscreen).then(win::foreground_monitor);
        let (mut resizing, mut animating, mut pixels) = (false, false, false);
        if self.slide != 0.0 {
            self.slide = if model.reduce_motion || self.slide.abs() < 1.0 { 0.0 } else { self.slide * 0.65 };
            resizing = self.slide != 0.0;
        }
        for i in 0..self.windows.len() {
            let mut view = self.view(&self.windows[i], &model);
            let target = body_size(&model, &view);
            let w = &mut self.windows[i];
            // A waiting agent shows even over a full-screen app.
            // Calls are often full screen; the recording stays in sight through them.
            let recording = model.meeting.stage != crate::meeting::Stage::Idle;
            if fullscreen_monitor == Some(w.monitor.handle) && self.asks.is_empty() && model.ai.mic == Mic::Off && !recording {
                if w.visible {
                    win::show(w.hwnd, false);
                    if let Some(backdrop) = w.backdrop {
                        win::show(backdrop, false);
                    }
                    w.visible = false;
                }
                continue;
            }
            if w.size.0 == 0.0 || model.reduce_motion {
                (w.size, w.speed) = (target, (0.0, 0.0, 0.0));
            } else if w.size != target {
                // From rest the clock says nothing useful, so take one frame.
                let dt = if w.speed == (0.0, 0.0, 0.0) { 1.0 / 60.0 } else { w.stepped.elapsed().as_secs_f32().min(1.0 / 30.0) };
                spring(&mut w.size.0, &mut w.speed.0, target.0, dt);
                spring(&mut w.size.1, &mut w.speed.1, target.1, dt);
                spring(&mut w.size.2, &mut w.speed.2, target.2, dt);
                w.size.2 = w.size.2.max(0.0);
                resizing |= w.size != target;
            }
            w.stepped = Instant::now();
            let showing = format!(
                "{:?} {:?} {} {:?} {} {:?} {} {:?}",
                view.phase, view.page, view.tucked, view.ask.as_ref().map(|a| a.id), view.alert.is_some(),
                view.agent, model.ai.mic != Mic::Off, view.answer.as_ref().map(|a| a.id),
            );
            if w.showing != showing {
                (w.showing, w.since) = (showing, Instant::now());
            }
            if w.card != view.card {
                (w.card, w.turned) = (view.card, Instant::now());
            }
            if model.reduce_motion {
                (view.opened, view.age) = (ARRIVE, ARRIVE);
            } else {
                view.opened = w.since.elapsed().as_secs_f32();
                view.age = view.opened.min(w.turned.elapsed().as_secs_f32());
            }
            resizing |= view.age < ARRIVE;
            // Spinners sit beside the bar and the middle view; music bars only in the closed bar.
            animating |= view.phase != IslandPhase::Full
                && (model.ai.mic != Mic::Off
                    || model.agents().iter().any(|a| a.state == AgentState::Working)
                    || (w.size.1 <= BAR_H && model.media().is_some_and(|m| m.playing))
                    // The sun breathes on the open timer while a session runs.
                    || (view.phase == IslandPhase::Expanded
                        && view.card == Card::Timer
                        && model.session.as_ref().is_some_and(|s| !s.paused)));
            pixels |= art_moving(&model, &view, w.size.1);
            let renderer = &self.renderer;
            w.scene = build(&model, &view, w.size, &|text, font| renderer.text_width(text, font));
            let (left, top, right, bottom) = w.monitor.rect;
            // A large menu on a small screen shrinks to fit.
            let fit = ((right - left) as f32 / w.scene.bounds.w).min((bottom - top) as f32 / w.scene.bounds.h);
            w.scale = (w.monitor.scale * model.user_scale()).min(fit);
            let (dx, dy) = self.moving.unwrap_or_else(|| saved_position(&model));
            let anchor = (left + right) / 2 + (dx as f32 * w.monitor.scale).round() as i32;
            let x = anchor + (w.scene.bounds.x * w.scale).floor() as i32;
            let size = SIZE {
                cx: (w.scene.bounds.w * w.scale).ceil() as i32 + 1,
                cy: (w.scene.bounds.h * w.scale).ceil() as i32,
            };
            // An open panel stays on screen even when the bar sits near an edge.
            let y = top + (dy as f32 * w.monitor.scale).round() as i32;
            w.at = POINT {
                x: x.clamp(left, (right - size.cx + 1).max(left)),
                y: y.clamp(top, (bottom - size.cy).max(top)),
            };
            w.origin_x = (x - anchor) as f32 / w.scale;
            let _ = self.renderer.present(w.hwnd, &w.scene, w.origin_x, w.scale, w.at, size);
            if !w.visible {
                win::show(w.hwnd, true);
                w.visible = true;
            }
            if model.glass() {
                w.backdrop = w.backdrop.or_else(win::create_backdrop);
                if let Some(backdrop) = w.backdrop {
                    let (width, height, radius) = w.size;
                    let px = |v: f32| (v * w.scale).round() as i32;
                    let at = (w.at.x + px(-width / 2.0 - w.origin_x), w.at.y);
                    let size = (px(width), px(height));
                    win::place_backdrop(backdrop, w.hwnd, at, size, radius * w.scale, w.monitor.scale, model.notch());
                }
            } else if let Some(backdrop) = w.backdrop.take() {
                win::destroy(backdrop);
            }
        }
        let ambient = animating && !model.reduce_motion;
        self.next_frame = if resizing {
            Some(Instant::now() + FRAME)
        } else if ambient {
            Some(Instant::now() + AMBIENT_FRAME)
        } else if pixels {
            Some(Instant::now() + pixel::BEAT)
        } else if self.display == "follow" {
            Some(Instant::now() + Duration::from_millis(400))
        } else {
            None
        };
    }

    /// Keeps a black strip on each chosen screen, out of the way of full-screen apps.
    fn place_bars(&mut self, model: &Model) {
        let wanted: Vec<&Monitor> =
            if model.settings.black_bar { self.windows.iter().map(|w| &w.monitor).collect() } else { Vec::new() };
        self.bars.retain(|bar| wanted.iter().any(|m| m.handle == bar.monitor));
        let fullscreen = model.fullscreen.then(win::foreground_monitor);
        for monitor in wanted {
            // As tall as the closed bar, plus the gap above a pill.
            let gap = if model.notch() { 0.0 } else { model.settings.pill_y as f32 };
            let height = ((BAR_H * model.user_scale() + gap) * monitor.scale).round() as i32;
            let index = match self.bars.iter().position(|b| b.monitor == monitor.handle) {
                Some(i) => i,
                None => {
                    let Some(bar) = win::Bar::new(monitor.handle) else { continue };
                    self.bars.push(bar);
                    self.bars.len() - 1
                }
            };
            self.bars[index].place(monitor.rect, height, fullscreen != Some(monitor.handle));
        }
    }

    /// Takes back the screen space; the process may end without dropping anything.
    pub fn shut_down(&mut self) {
        self.bars.clear();
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        [self.next_frame, self.collapse_at, self.alert.as_ref().map(|a| a.1), self.peek_at, self.tuck_at]
            .into_iter()
            .flatten()
            .min()
    }

    pub fn tick(&mut self) -> Vec<UiMessage> {
        let now = Instant::now();
        let mut out = Vec::new();
        if self.collapse_at.is_some_and(|at| now >= at) {
            self.collapse_at = None;
            out.push(UiMessage::SetPhase { phase: IslandPhase::Compact });
        }
        if self.peek_at.is_some_and(|at| now >= at) {
            self.peek_at = None;
            if self.drag.is_none() && self.phase() == IslandPhase::Compact {
                self.peek_ready = false;
                out.push(self.opening());
            }
        }
        if self.tuck_at.is_some_and(|at| now >= at) {
            self.tuck_at = None;
            self.revealed = false;
            self.render();
        }
        if self.alert.as_ref().is_some_and(|a| now >= a.1) {
            // A reminder waits for an open island to close, where its card can be seen.
            let unseen = self.phase() != IslandPhase::Compact
                && self.alert.as_ref().is_some_and(|a| a.0.open == Open::Todos);
            if unseen || self.windows.iter().any(|w| w.hover == Some(Hit::Alert)) {
                if let Some(alert) = &mut self.alert {
                    alert.1 = now + ALERT_HOLD;
                }
            } else {
                self.alert = self.held.take().map(|a| (a, now + ALERT_HOLD));
                self.render();
            }
        }
        if self.next_frame.is_some_and(|at| now >= at) {
            if self.display == "follow" && self.phase() == IslandPhase::Compact {
                let under = win::cursor_monitor();
                if self.windows.first().is_some_and(|w| w.monitor.handle != under) {
                    self.sync_windows();
                }
            }
            self.render();
        }
        out
    }

    /// Called once a second: stay above other windows.
    pub fn keep_topmost(&self) {
        for w in self.windows.iter().filter(|w| w.visible) {
            win::keep_topmost(w.hwnd);
            if let Some(backdrop) = w.backdrop {
                win::put_below(backdrop, w.hwnd);
            }
            if let Some(bar) = self.bars.iter().find(|b| b.monitor == w.monitor.handle) {
                bar.put_below(w.backdrop.unwrap_or(w.hwnd));
            }
        }
    }

    pub fn displays_changed(&mut self) {
        self.sync_windows();
        self.render();
    }

    fn phase(&self) -> IslandPhase {
        self.model.as_ref().map_or(IslandPhase::Compact, |m| m.phase)
    }

    /// The hotkey opens the island on the monitor in use and gives it the keyboard.
    pub fn toggle_from_keyboard(&mut self) -> Vec<UiMessage> {
        if matches!(self.phase(), IslandPhase::Expanded | IslandPhase::Full) {
            return vec![UiMessage::SetPhase { phase: IslandPhase::Compact }];
        }
        if self.display == "follow" {
            self.sync_windows();
        }
        let under = win::cursor_monitor();
        let window = self.windows.iter().find(|w| w.monitor.handle == under).or(self.windows.first());
        if let Some(hwnd) = window.map(|w| w.hwnd) {
            self.active = hwnd.0 as isize;
            self.previous_foreground = Some(win::foreground());
            win::set_keyboard(hwnd, true);
            self.keyboard = Some(Hit::Cta);
        }
        vec![UiMessage::SetPhase { phase: IslandPhase::Expanded }]
    }

    /// What a click or a resting pointer on the closed bar opens: the card, or the Home page.
    fn opening(&mut self) -> UiMessage {
        let home = self.model.as_ref().is_some_and(|m| m.settings.open_home);
        if home {
            self.page = Page::Home;
        }
        UiMessage::SetPhase { phase: if home { IslandPhase::Full } else { IslandPhase::Expanded } }
    }

    /// Shows a page of the full menu the next time, or now if it is open.
    pub fn show_page(&mut self, page: Page) {
        self.page = page;
        self.render();
    }

    fn release_keyboard(&mut self) {
        self.keyboard = None;
        if let Some(previous) = self.previous_foreground.take() {
            for w in &self.windows {
                win::set_keyboard(w.hwnd, false);
            }
            win::restore_foreground(previous);
        }
    }

    fn begin_edit(&mut self) {
        let Some(model) = &self.model else { return };
        let task = model.session.as_ref().map_or_else(|| model.settings.last_task.clone(), |s| s.task.clone());
        self.editing = Some((task, true));
        if let Some(w) = self.windows.iter().find(|w| w.hwnd.0 as isize == self.active) {
            self.previous_foreground.get_or_insert_with(win::foreground);
            win::set_keyboard(w.hwnd, true);
        }
    }

    /// Takes the keyboard for the "Ask AI" box.
    fn begin_prompt(&mut self) {
        self.editing = Some((std::mem::take(&mut self.draft), false));
        self.prompting = true;
        if let Some(w) = self.windows.iter().find(|w| w.hwnd.0 as isize == self.active) {
            self.previous_foreground.get_or_insert_with(win::foreground);
            win::set_keyboard(w.hwnd, true);
        }
    }

    /// Takes the keyboard for the music search box.
    fn begin_search(&mut self) {
        self.editing = Some((String::new(), false));
        self.searching = true;
        if let Some(w) = self.windows.iter().find(|w| w.hwnd.0 as isize == self.active) {
            self.previous_foreground.get_or_insert_with(win::foreground);
            win::set_keyboard(w.hwnd, true);
        }
    }

    /// Takes the keyboard for the to-do box.
    fn begin_note(&mut self) {
        self.editing = Some((std::mem::take(&mut self.note), false));
        self.noting = true;
        if let Some(w) = self.windows.iter().find(|w| w.hwnd.0 as isize == self.active) {
            self.previous_foreground.get_or_insert_with(win::foreground);
            win::set_keyboard(w.hwnd, true);
        }
    }

    /// Takes what is in the to-do box to be added, leaving the box ready for the next.
    fn submit_note(&mut self) -> Option<UiMessage> {
        let text = match &mut self.editing {
            Some((text, _)) if self.noting => std::mem::take(text),
            _ => std::mem::take(&mut self.note),
        };
        let text = text.trim().to_string();
        (!text.is_empty()).then(|| UiMessage::AddTodo { text })
    }

    /// Takes the keyboard for the clipboard search box.
    fn begin_find(&mut self) {
        self.editing = Some((std::mem::take(&mut self.pages.search), false));
        self.finding = true;
        if let Some(w) = self.windows.iter().find(|w| w.hwnd.0 as isize == self.active) {
            self.previous_foreground.get_or_insert_with(win::foreground);
            win::set_keyboard(w.hwnd, true);
        }
    }

    /// What was typed, as a task for the AI to carry out on screen.
    fn submit_task(&mut self) -> Option<UiMessage> {
        match self.submit_prompt() {
            Some(UiMessage::AskAi { prompt }) => Some(UiMessage::DoIt { task: prompt }),
            other => other,
        }
    }

    fn submit_prompt(&mut self) -> Option<UiMessage> {
        let prompt = if self.prompting && self.editing.is_some() {
            let _ = self.end_edit(true);
            std::mem::take(&mut self.draft)
        } else {
            std::mem::take(&mut self.draft)
        };
        let prompt = prompt.trim().to_string();
        (!prompt.is_empty()).then(|| UiMessage::AskAi { prompt })
    }

    fn end_edit(&mut self, save: bool) -> Option<UiMessage> {
        let (task, _) = self.editing.take()?;
        if self.keyboard.is_none() {
            // Focus was taken only for typing: hand it back.
            if let Some(previous) = self.previous_foreground.take() {
                for w in &self.windows {
                    win::set_keyboard(w.hwnd, false);
                }
                win::restore_foreground(previous);
            }
        }
        // The clipboard stays filtered by what was typed, unless it was dismissed.
        if std::mem::take(&mut self.finding) {
            self.pages.search = if save { task } else { String::new() };
            return None;
        }
        // A half-typed task is kept, unless it was dismissed.
        if std::mem::take(&mut self.noting) {
            self.note = if save { task } else { String::new() };
            return None;
        }
        // A search is only sent by pressing Enter.
        if std::mem::take(&mut self.searching) {
            return None;
        }
        // A half-typed request is kept, not sent.
        if std::mem::take(&mut self.prompting) {
            self.draft = task;
            return None;
        }
        (save && !task.trim().is_empty()).then(|| UiMessage::SetTask { task })
    }

    pub fn handle(&mut self, hwnd: isize, event: WinEvent) -> Vec<UiMessage> {
        let Some(index) = self.windows.iter().position(|w| w.hwnd.0 as isize == hwnd) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        match event {
            WinEvent::Move(x, y) => {
                self.collapse_at = None;
                self.tuck_at = None;
                if !self.revealed {
                    self.revealed = true;
                    self.render();
                }
                let w = &mut self.windows[index];
                let (lx, ly) = (w.origin_x + x as f32 / w.scale, y as f32 / w.scale);
                if self.drag.is_some() {
                    out.extend(self.dragged(index, lx));
                } else {
                    let hit = w.scene.hit(lx, ly).map(|(_, h)| h.clone());
                    win::set_hand_cursor(w.hwnd, hit.as_ref().is_some_and(|h| !matches!(h, Hit::Surface)));
                    let on_bar = hit == Some(Hit::Expand);
                    if w.hover != hit {
                        w.hover = hit;
                        self.render();
                    }
                    let peek = self.model.as_ref().is_some_and(|m| m.settings.hover_peek && m.phase == IslandPhase::Compact);
                    if on_bar && peek && self.peek_ready {
                        if self.peek_at.is_none() {
                            self.active = hwnd;
                            self.peek_at = Some(Instant::now() + PEEK_AFTER);
                        }
                    } else {
                        self.peek_at = None;
                    }
                }
            }
            WinEvent::Leave => {
                self.windows[index].hover = None;
                (self.peek_at, self.peek_ready) = (None, true);
                if self.revealed {
                    self.tuck_at = Some(Instant::now() + TUCK_AFTER);
                }
                // Only leaving the island that is open closes it, not a second display's bar.
                if hwnd == self.active
                    && matches!(self.phase(), IslandPhase::Expanded | IslandPhase::Agent | IslandPhase::Full)
                    && self.drag.is_none()
                    && !self.pinned
                    && self.strip == Strip::None
                    && self.editing.is_none()
                    && !self.pages.editing
                    && self.arranging.is_none()
                    && !self.dragging_out
                {
                    let wait = match self.phase() {
                        IslandPhase::Full => COLLAPSE_MENU_AFTER,
                        // A new size or shape can move the edge out from under the pointer.
                        // So can a scroll to a shorter card.
                        IslandPhase::Expanded
                            if self.card == Card::Size || self.windows[index].turned.elapsed() < RESIZE_GRACE / 2 =>
                        {
                            RESIZE_GRACE
                        }
                        _ => COLLAPSE_AFTER,
                    };
                    self.collapse_at = Some(Instant::now() + wait);
                }
                self.render();
            }
            WinEvent::Down(x, y, real) => {
                self.real_input = real;
                self.active = hwnd;
                self.peek_at = None;
                self.keyboard = None;
                let w = &self.windows[index];
                let (lx, ly) = (w.origin_x + x as f32 / w.scale, y as f32 / w.scale);
                if let Some(hit) = w.scene.hit(lx, ly).map(|(_, h)| h.clone()) {
                    self.windows[index].pressed = Some(hit.clone());
                    if !matches!(hit, Hit::Task | Hit::AiInput | Hit::AiSend | Hit::MusicSearch | Hit::ClipSearch | Hit::TodoInput | Hit::TodoAdd) {
                        out.extend(self.end_edit(true));
                    }
                    match hit {
                        Hit::Dial => self.drag = Some(Drag::Dial),
                        Hit::Volume => self.drag = Some(Drag::NoiseVolume),
                        Hit::SystemVolume => self.drag = Some(Drag::SystemVolume),
                        Hit::Look(look) => self.drag = Some(Drag::Look(look)),
                        Hit::PointerSize => self.drag = Some(Drag::PointerSize),
                        Hit::File(index) => self.drag = Some(Drag::File { index, cursor: win::cursor_pos() }),
                        // The bar and blank panel can be dragged to another place.
                        Hit::Expand | Hit::Surface => {
                            let from = self.model.as_ref().map_or((0, 0), saved_position);
                            let click = (hit == Hit::Expand).then_some(hit);
                            self.drag = Some(Drag::Move { cursor: win::cursor_pos(), from, moved: false, click });
                        }
                        other => out.extend(self.activate(other)),
                    }
                    if !matches!(self.drag, Some(Drag::Move { .. } | Drag::File { .. }) | None) {
                        out.extend(self.dragged(index, lx));
                    }
                    self.render();
                }
            }
            WinEvent::Up => {
                self.windows[index].pressed = None;
                match self.drag.take() {
                    Some(Drag::Dial) => {
                        if let Some(minutes) = self.dial.take() {
                            out.extend(self.set_minutes(minutes));
                        }
                    }
                    Some(Drag::Look(Look::Size)) => {
                        if let Some(value) = self.sizing.take() {
                            out.extend(self.set_look(Look::Size, value));
                        }
                    }
                    Some(Drag::Move { moved: true, .. }) => {
                        if let Some((x, y)) = self.moving {
                            out.push(UiMessage::SetPosition { x, y });
                        }
                    }
                    Some(Drag::Move { click: Some(hit), .. }) => out.extend(self.activate(hit)),
                    Some(Drag::PointerSize) => {
                        if let Some(size) = self.pages.pointer_size.take() {
                            out.push(UiMessage::UpdateSetting { key: "pointer_size".into(), value: size.into() });
                        }
                    }
                    Some(Drag::File { index, .. }) => out.extend(self.activate(Hit::File(index))),
                    _ => {}
                }
                self.render();
            }
            WinEvent::Wheel(delta) => {
                let direction = delta.signum();
                let middle = self.phase() == IslandPhase::Expanded;
                match self.windows[index].hover {
                    // In the middle view the wheel turns cards, over the arc too.
                    Some(Hit::Dial) if !middle => out.extend(self.nudge_minutes(direction)),
                    Some(Hit::Volume) => out.extend(self.nudge_noise(direction)),
                    Some(Hit::SystemVolume) => out.extend(self.nudge_volume(direction)),
                    _ if middle => out.extend(self.turn(delta)),
                    _ => {
                        if let Some(steps) = self.notches(delta) {
                            match self.page {
                                Page::Clipboard => self.scroll_clips(steps),
                                Page::Files => self.scroll_files(steps),
                                Page::Todo => self.scroll_todos(steps),
                                Page::Meeting => self.scroll_meeting(steps),
                                _ => {}
                            }
                        }
                    }
                }
                self.render();
            }
            WinEvent::Key { code, ctrl, shift, real } => {
                self.real_input = real;
                out.extend(self.key(index, code, ctrl, shift));
                self.render();
            }
            WinEvent::Char(unit) => {
                self.type_char(unit);
                self.render();
            }
            WinEvent::Blur => {
                if self.editing.is_some() {
                    self.keyboard = None;
                    self.previous_foreground = None;
                    win::set_keyboard(self.windows[index].hwnd, false);
                    out.extend(self.end_edit(true));
                } else if self.keyboard.take().is_some() {
                    self.previous_foreground = None;
                    win::set_keyboard(self.windows[index].hwnd, false);
                }
                self.render();
            }
            WinEvent::Displays => self.displays_changed(),
            WinEvent::Dropped(paths) => {
                if !paths.is_empty() {
                    self.active = hwnd;
                    self.page = Page::Files;
                    self.pages.file_scroll = 0;
                    out.push(UiMessage::AddFiles { paths });
                    out.push(UiMessage::SetPhase { phase: IslandPhase::Full });
                }
            }
            WinEvent::DragEnded => {
                self.dragging_out = false;
                self.windows[index].hover = None;
                // Moving back over the island cancels this.
                if !self.pinned && self.phase() == IslandPhase::Full {
                    self.collapse_at = Some(Instant::now() + COLLAPSE_MENU_AFTER);
                }
                self.render();
            }
        }
        out
    }

    /// Wheel travel towards the next card; rolling down goes forward.
    fn turn(&mut self, delta: i32) -> Option<UiMessage> {
        if self.arranging.is_some() {
            return None;
        }
        let steps = self.notches(delta)?;
        self.show_card(self.model.as_ref()?.step_card(self.card, steps), steps as f32)
    }

    /// One step, forward or back, once the wheel has travelled far enough.
    fn notches(&mut self, delta: i32) -> Option<i32> {
        if delta.signum() != self.wheel.signum() {
            self.wheel = 0;
        }
        self.wheel += delta;
        if self.wheel.abs() < WHEEL_STEP || self.wheel_at.elapsed() < WHEEL_REST {
            return None;
        }
        let steps = -self.wheel.signum();
        (self.wheel, self.wheel_at) = (0, Instant::now());
        Some(steps)
    }

    fn scroll_clips(&mut self, steps: i32) {
        let Some(model) = &self.model else { return };
        let search = self.page_state(true).search;
        let most = clips::matching(&model.clipboard, self.pages.filter, &search).len().saturating_sub(clips::SHOWN);
        self.pages.clip_scroll = (self.pages.clip_scroll.min(most) as i32 + steps).clamp(0, most as i32) as usize;
    }

    fn scroll_files(&mut self, steps: i32) {
        let Some(model) = &self.model else { return };
        let most = files::places(model).saturating_sub(files::SHOWN);
        self.pages.file_scroll = (self.pages.file_scroll.min(most) as i32 + steps).clamp(0, most as i32) as usize;
        self.pages.file_copied = None;
    }

    fn scroll_meeting(&mut self, steps: i32) {
        // The page stops at the last line; this only keeps the count from running away.
        let Some(meeting) = self.model.as_ref().map(|m| &m.meeting) else { return };
        let lines = |text: &String| 1 + text.len() / 80;
        let most = if meeting.stage == crate::meeting::Stage::Recording {
            meeting.answers.iter().map(|a| lines(&a.question) + lines(&a.answer) + 1).sum()
        } else {
            let Some(notes) = &meeting.notes else { return };
            let items = [&notes.summary, &notes.findings, &notes.decisions, &notes.actions];
            items.iter().map(|list| list.iter().map(lines).sum::<usize>() + 1).sum::<usize>()
        };
        self.pages.meeting_scroll = (self.pages.meeting_scroll.min(most) as i32 + steps).clamp(0, most as i32) as usize;
    }

    fn scroll_todos(&mut self, steps: i32) {
        let Some(model) = &self.model else { return };
        // Two columns, so a step moves a task in each.
        let most = model.todos.len().saturating_sub(todos::PAGE_ROWS).div_ceil(2) * 2;
        self.pages.todo_scroll = (self.pages.todo_scroll.min(most) as i32 + steps * 2).clamp(0, most as i32) as usize;
    }

    /// `from` is 1 when the card comes up from below and -1 from above.
    fn show_card(&mut self, card: Card, from: f32) -> Option<UiMessage> {
        self.arranging = None;
        if card == self.card {
            return None;
        }
        self.card = card;
        self.slide = SLIDE * from;
        self.strip = Strip::None;
        self.copied = None;
        // The pointer is now over something else.
        for w in &mut self.windows {
            w.hover = None;
        }
        self.end_edit(true)
    }

    /// The pointer moved with the button held.
    fn dragged(&mut self, index: usize, x: f32) -> Option<UiMessage> {
        if let Some(Drag::File { index: file, cursor }) = self.drag {
            let now = win::cursor_pos();
            if (now.0 - cursor.0).abs() + (now.1 - cursor.1).abs() >= DRAG_SLOP {
                self.drag = None;
                let entry = self.model.as_ref().and_then(|m| m.shelf.get(file)).filter(|e| !e.missing);
                if let Some(entry) = entry {
                    self.dragging_out = true;
                    self.collapse_at = None;
                    win::start_drag(self.windows[index].hwnd, entry.path.clone());
                }
            }
            return None;
        }
        let w = &self.windows[index];
        let along = |hit: Hit| {
            let track = w.scene.hits.iter().find(|(_, h)| *h == hit)?.0;
            Some(((x - track.x) / track.w).clamp(0.0, 1.0))
        };
        match &mut self.drag {
            Some(Drag::Dial) => {
                let minutes = dial_minutes(dial_fraction(w.scene.dial?, x));
                if self.dial != Some(minutes) {
                    self.dial = Some(minutes);
                    self.render();
                }
                None
            }
            Some(Drag::NoiseVolume) => {
                let volume = along(Hit::Volume)?;
                let kind = self.noise_kind()?;
                Some(UiMessage::SetNoise { kind, volume: Some(volume) })
            }
            Some(Drag::SystemVolume) => Some(UiMessage::System { cmd: SystemCmd::Volume(along(Hit::SystemVolume)?) }),
            Some(Drag::Look(look)) => {
                let look = *look;
                let value = look.at(along(Hit::Look(look))?);
                if look != Look::Size {
                    return self.set_look(look, value);
                }
                if self.sizing != Some(value) {
                    self.sizing = Some(value);
                    self.render();
                }
                None
            }
            Some(Drag::Move { cursor, from, moved, .. }) => {
                let now = win::cursor_pos();
                let (dx, dy) = (now.0 - cursor.0, now.1 - cursor.1);
                if !*moved && dx.abs() + dy.abs() < DRAG_SLOP {
                    return None;
                }
                *moved = true;
                let model = self.model.as_ref()?;
                let (left, top, right, bottom) = w.monitor.rect;
                let dpi = w.monitor.scale;
                let user = model.user_scale();
                let half = model.closed_width() * user / 2.0;
                let reach = (((right - left) as f32 / dpi / 2.0 - half).max(0.0)) as i32;
                let lowest = (((bottom - top) as f32 / dpi - BAR_H * user).max(0.0)) as i32;
                let mut x = (from.0 + (dx as f32 / dpi).round() as i32).clamp(-reach, reach);
                // Close to the middle snaps to the middle.
                if x.abs() < 14 {
                    x = 0;
                }
                let y = if model.notch() { 0 } else { (from.1 + (dy as f32 / dpi).round() as i32).clamp(0, lowest) };
                self.moving = Some((x, y));
                self.render();
                None
            }
            Some(Drag::PointerSize) => {
                let level = along(Hit::PointerSize)?;
                let size = cursor::SMALLEST + (level * (cursor::LARGEST - cursor::SMALLEST) as f32).round() as u32;
                if self.pages.pointer_size != Some(size) {
                    self.pages.pointer_size = Some(size);
                    self.render();
                }
                None
            }
            Some(Drag::File { .. }) | None => None,
        }
    }

    /// Minutes the dial shows now: left in the session, or chosen for the next one.
    fn minutes(&self) -> u32 {
        self.model
            .as_ref()
            .and_then(|m| m.session.as_ref())
            .map_or(self.selected_minutes, |s| s.remaining_secs.div_ceil(60))
    }

    fn set_minutes(&mut self, minutes: u32) -> Option<UiMessage> {
        if self.model.as_ref().is_some_and(|m| m.session.is_some()) {
            return Some(UiMessage::AdjustFocus { remaining_secs: minutes * 60 });
        }
        self.selected_minutes = minutes;
        None
    }

    fn nudge_minutes(&mut self, direction: i32) -> Option<UiMessage> {
        let now = self.minutes();
        let next = match direction {
            1.. if now < 10 => now + 1,
            1.. => (now / 5 + 1) * 5,
            _ if now <= 10 => now.saturating_sub(1),
            _ => (now - 1) / 5 * 5,
        };
        self.set_minutes(next.clamp(1, 180))
    }

    fn noise_kind(&self) -> Option<NoiseKind> {
        let current = self.model.as_ref()?.settings.ambient_noise;
        Some(if current == NoiseKind::Off { NoiseKind::Brown } else { current })
    }

    fn set_look(&self, look: Look, value: f32) -> Option<UiMessage> {
        let (key, value) = look.setting(value, self.model.as_ref()?.notch());
        Some(UiMessage::UpdateSetting { key, value })
    }

    fn nudge_look(&self, look: Look, direction: i32) -> Option<UiMessage> {
        let model = self.model.as_ref()?;
        self.set_look(look, look.nudged(look.value(&model.settings, model.notch()), direction))
    }

    fn nudge_noise(&self, direction: i32) -> Option<UiMessage> {
        let volume = self.model.as_ref()?.settings.ambient_volume + 0.05 * direction as f32;
        Some(UiMessage::SetNoise { kind: self.noise_kind()?, volume: Some(volume.clamp(0.0, 1.0)) })
    }

    fn nudge_volume(&self, direction: i32) -> Option<UiMessage> {
        let volume = self.model.as_ref()?.system.volume? + 0.02 * direction as f32;
        Some(UiMessage::System { cmd: SystemCmd::Volume(volume.clamp(0.0, 1.0)) })
    }

    fn set_strip(&mut self, strip: Strip) {
        self.strip = if self.strip == strip { Strip::None } else { strip };
    }

    fn activate(&mut self, hit: Hit) -> Option<UiMessage> {
        let model = self.model.as_ref()?;
        let phase = |phase| Some(UiMessage::SetPhase { phase });
        let focus = |minutes, task, is_break| Some(UiMessage::StartFocus { minutes, task, is_break });
        let break_now = || focus(5, Some("Short break".to_string()), true);
        let system = |cmd| Some(UiMessage::System { cmd });
        let settings = || Some(UiMessage::OpenDashboard { tab: Some("settings".into()) });
        let set = |key: &str, value: serde_json::Value| Some(UiMessage::UpdateSetting { key: key.into(), value });
        let owner = || self.windows.iter().find(|w| w.hwnd.0 as isize == self.active).map(|w| w.hwnd);
        let widgets = |list: Vec<Widget>| set("home_widgets", list.iter().map(|w| w.key()).collect::<Vec<_>>().into());
        let file = |i: usize| model.shelf.get(i);
        let cards_setting = |list: Vec<Card>| set("cards", list.iter().map(|c| c.key()).collect::<Vec<_>>().into());
        let blocks = |list: Vec<Widget>| set("my_card", list.iter().map(|w| w.key()).collect::<Vec<_>>().into());
        match hit {
            Hit::Surface | Hit::Volume | Hit::SystemVolume | Hit::Dial | Hit::Look(_) | Hit::PointerSize => None,
            Hit::AskAllow | Hit::AskDeny | Hit::AskElsewhere | Hit::AskOption(_) | Hit::AskSend => self.answer(&hit),
            Hit::Switch(switch) => Some(UiMessage::UpdateSetting {
                key: switch.key().into(),
                value: (!switch.on(&model.settings)).into(),
            }),
            Hit::Style(mode) => (model.settings.island_mode != mode).then_some(UiMessage::SetIslandMode { mode }),
            Hit::ResetLook => {
                let key = if model.notch() { "notch_reset" } else { "pill_reset" };
                Some(UiMessage::UpdateSetting { key: key.into(), value: serde_json::Value::Null })
            }
            Hit::Expand => {
                self.alert = None;
                self.open_on = None;
                Some(self.opening())
            }
            Hit::FocusCapsule => {
                self.alert = None;
                self.open_on = Some(Card::Timer);
                phase(IslandPhase::Expanded)
            }
            Hit::Alert => {
                let (alert, _) = self.alert.take()?;
                self.held = None;
                match &alert.open {
                    Open::Nothing => None,
                    Open::System => {
                        self.page = Page::System;
                        phase(IslandPhase::Full)
                    }
                    Open::Usage => {
                        self.page = Page::Agents;
                        phase(IslandPhase::Full)
                    }
                    Open::App(app_id) => Some(UiMessage::OpenApp { app_id: app_id.clone() }),
                    Open::Todos => {
                        self.page = Page::Todo;
                        phase(IslandPhase::Full)
                    }
                    Open::Meeting => {
                        self.page = Page::Meeting;
                        phase(IslandPhase::Full)
                    }
                }
            }
            Hit::Preset(minutes) => {
                self.selected_minutes = minutes;
                self.strip = Strip::None;
                None
            }
            Hit::MusicSearch => {
                if self.searching {
                    return None;
                }
                let task = self.end_edit(true);
                self.begin_search();
                task
            }
            Hit::MusicOpen => Some(UiMessage::Music { query: None }),
            Hit::MusicClose => Some(UiMessage::CloseMusic),
            Hit::AiInput => {
                if self.prompting {
                    return None;
                }
                let task = self.end_edit(true);
                self.begin_prompt();
                task
            }
            Hit::AiSend => self.submit_prompt(),
            // Handing over the mouse and keyboard takes the user's own hand.
            Hit::AiDo => {
                if self.real_input {
                    self.submit_task()
                } else {
                    None
                }
            }
            // A spoken task is carried out, so listening too takes the user's own hand.
            Hit::AiVoice => self.real_input.then_some(UiMessage::Voice),
            Hit::AiStop => Some(UiMessage::StopAi),
            Hit::AiClear => Some(UiMessage::ClearAi),
            Hit::TodoAi => set("todo_ai", (!model.settings.todo_ai).into()),
            // Recording takes the user's own hand, as listening does.
            Hit::MeetingStart => {
                self.pages.meeting_scroll = 0;
                self.real_input.then_some(UiMessage::MeetingStart)
            }
            Hit::MeetingStop => Some(UiMessage::MeetingStop),
            Hit::MeetingAnswers => set("meeting_answers", (!model.settings.meeting_answers).into()),
            Hit::AnswerClose => {
                self.answer_closed = model.meeting.answers.last().map_or(0, |a| a.id);
                self.render();
                None
            }
            Hit::MeetingActions => Some(UiMessage::MeetingActions),
            Hit::MeetingCopy => {
                let notes = model.meeting.notes.as_ref()?;
                clipboard::set_text(owner()?, &crate::meeting::written(notes));
                None
            }
            Hit::MeetingFolder => {
                let file = model.meeting.notes.as_ref()?.folder.join("notes.md");
                crate::windows_shell::show_in_folder(&file.to_string_lossy());
                None
            }
            Hit::MeetingScroll(steps) => {
                self.scroll_meeting(steps);
                None
            }
            Hit::TodoInput => {
                if self.noting {
                    return None;
                }
                let task = self.end_edit(true);
                self.begin_note();
                task
            }
            Hit::TodoAdd => self.submit_note(),
            // Listening takes the user's own hand.
            Hit::TodoMic => self.real_input.then_some(UiMessage::DictateTodo),
            Hit::TodoToggle(id) => Some(UiMessage::ToggleTodo { id }),
            Hit::TodoRemove(id) => Some(UiMessage::RemoveTodo { id }),
            Hit::TodoClear => {
                self.pages.todo_scroll = 0;
                Some(UiMessage::ClearDoneTodos)
            }
            Hit::TodoScroll(steps) => {
                self.scroll_todos(steps);
                None
            }
            Hit::TodoAll => {
                (self.page, self.pages.todo_scroll) = (Page::Todo, 0);
                if model.phase == IslandPhase::Full { None } else { phase(IslandPhase::Full) }
            }
            Hit::Task => {
                if self.editing.is_none() {
                    self.begin_edit();
                }
                None
            }
            Hit::Sound => {
                self.set_strip(Strip::Sound);
                None
            }
            Hit::Noise(kind) => Some(UiMessage::SetNoise { kind, volume: None }),
            Hit::Cta if model.session.is_some() => Some(UiMessage::TogglePause),
            Hit::Cta | Hit::CompAgain => focus(self.selected_minutes, None, false),
            Hit::Finish => Some(UiMessage::FinishFocus),
            Hit::More => {
                self.set_strip(Strip::More);
                None
            }
            Hit::Today => {
                self.strip = Strip::None;
                Some(UiMessage::OpenDashboard { tab: Some("today".into()) })
            }
            Hit::Settings | Hit::SetUp => {
                self.strip = Strip::None;
                settings()
            }
            Hit::Break | Hit::CompBreak => break_now(),
            Hit::Mode => {
                self.strip = Strip::None;
                let mode = if model.notch() { IslandMode::Pill } else { IslandMode::Notch };
                Some(UiMessage::SetIslandMode { mode })
            }
            Hit::Quit => Some(UiMessage::Quit),
            Hit::NudgeBack => Some(UiMessage::DismissNudge { allow_for_session: false }),
            Hit::NudgeYes => Some(UiMessage::DismissNudge { allow_for_session: true }),
            Hit::CompDone => Some(UiMessage::DismissComplete),
            Hit::Agent(id) => {
                self.agent = Some(id);
                phase(IslandPhase::Agent)
            }
            Hit::AgentDismiss => Some(UiMessage::DismissAgent { id: self.agent.take()? }),
            Hit::Dismiss(id) => Some(UiMessage::DismissAgent { id }),
            Hit::Media(cmd) => Some(UiMessage::Media { cmd }),
            Hit::Menu(page) => {
                self.page = page;
                self.strip = Strip::None;
                self.copied = None;
                (self.pages.editing, self.pages.file_copied) = (false, None);
                if model.phase == IslandPhase::Full { None } else { phase(IslandPhase::Full) }
            }
            Hit::Pin => {
                self.pinned = !self.pinned;
                None
            }
            Hit::Collapse => phase(IslandPhase::Compact),
            Hit::Lock | Hit::LockTile => Some(UiMessage::LockScreen),
            Hit::Screenshot | Hit::ScreenshotTile => Some(UiMessage::Screenshot),
            Hit::Quiet => Some(UiMessage::OpenFocusSettings),
            Hit::Toggle(toggle) => system(match toggle {
                Toggle::Wifi => SystemCmd::ToggleWifi,
                Toggle::Bluetooth => SystemCmd::ToggleBluetooth,
                Toggle::Sound => SystemCmd::ToggleMute,
                Toggle::Mic => SystemCmd::ToggleMic,
                Toggle::Awake => SystemCmd::KeepAwake,
            }),
            Hit::Clip(id) => {
                let done = match &model.clipboard.iter().find(|item| item.id == id)?.content {
                    Content::Text(text) => clipboard::set_text(owner()?, text),
                    Content::Picture(picture) => clipboard::set_picture(owner()?, picture),
                };
                self.copied = done.then_some(id);
                None
            }
            Hit::ClipAs(id, how) => {
                let Content::Text(text) = &model.clipboard.iter().find(|item| item.id == id)?.content else { return None };
                let done = clipboard::set_text(owner()?, &clipboard::transform(text, how)?);
                self.copied = done.then_some(id);
                None
            }
            Hit::ClipOpen(id) => {
                let Content::Text(text) = &model.clipboard.iter().find(|item| item.id == id)?.content else { return None };
                Some(UiMessage::OpenLink { url: text.trim().to_string() })
            }
            Hit::ClipPin(id) => Some(UiMessage::PinClip { id }),
            Hit::ClipRemove(id) => Some(UiMessage::RemoveClip { id }),
            Hit::ClipFilter(filter) => {
                (self.pages.filter, self.pages.clip_scroll) = (filter, 0);
                None
            }
            Hit::ClipSearch => {
                if !self.finding {
                    let task = self.end_edit(true);
                    self.begin_find();
                    return task;
                }
                None
            }
            Hit::ClipScroll(steps) => {
                self.scroll_clips(steps);
                None
            }
            Hit::FileScroll(steps) => {
                self.scroll_files(steps);
                None
            }
            Hit::File(i) => Some(UiMessage::OpenFile { path: file(i).filter(|e| !e.missing)?.path.clone() }),
            Hit::FileShow(i) => Some(UiMessage::ShowFile { path: file(i)?.path.clone() }),
            Hit::FileRemove(i) => {
                self.pages.file_copied = None;
                Some(UiMessage::RemoveFile { path: file(i)?.path.clone() })
            }
            Hit::FileCopy(i) => {
                let entry = file(i).filter(|e| !e.missing)?;
                let done = clipboard::set_files(owner()?, &[&entry.path]);
                self.pages.file_copied = done.then_some(i);
                None
            }
            Hit::ChooseFiles => {
                self.page = Page::Files;
                Some(UiMessage::ChooseFiles)
            }
            Hit::ClearFiles => {
                (self.pages.file_copied, self.pages.file_scroll) = (None, 0);
                Some(UiMessage::ClearFiles)
            }
            Hit::EditHome => {
                self.pages.editing = !self.pages.editing;
                self.page = Page::Home;
                None
            }
            Hit::AddWidget(widget) => {
                let mut list = home::chosen(model);
                list.retain(|w| *w != widget);
                list.push(widget);
                widgets(list)
            }
            Hit::RemoveWidget(widget) => {
                let mut list = home::chosen(model);
                list.retain(|w| *w != widget);
                widgets(list)
            }
            Hit::MoveWidget(widget) => {
                widgets(home::moved_earlier(&home::chosen(model), widget, |l| home::arrange(l).len() == l.len()))
            }
            Hit::Arrange => {
                self.arranging = match self.arranging {
                    // A card taken out of the middle view is left behind on the way out.
                    Some(_) => {
                        if !model.cards().contains(&self.card) {
                            self.card = model.home_card();
                        }
                        None
                    }
                    None => Some(self.card == Card::Mine),
                };
                self.strip = Strip::None;
                None
            }
            Hit::ArrangeTab(mine) => {
                self.arranging = Some(mine);
                None
            }
            Hit::ShowCard(card) => {
                let mut list = model.cards();
                match list.iter().position(|c| *c == card) {
                    // One card always stays.
                    Some(at) if list.len() > 1 => {
                        list.remove(at);
                    }
                    Some(_) => return None,
                    None => list.push(card),
                }
                cards_setting(list)
            }
            Hit::MoveCard(card) => {
                let mut list = model.cards();
                let at = list.iter().position(|c| *c == card)?;
                list.swap(at, at.checked_sub(1)?);
                cards_setting(list)
            }
            Hit::BarArt(i) => {
                let key = usize::from(i).checked_sub(1).and_then(|i| pixel::ART.get(i)).map_or("", |art| art.key);
                set("bar_art", key.into())
            }
            Hit::AddBlock(block) => {
                let mut list = mine::shown(model);
                list.retain(|w| *w != block);
                list.push(block);
                blocks(list)
            }
            Hit::RemoveBlock(block) => {
                let mut list = mine::shown(model);
                list.retain(|w| *w != block);
                blocks(list)
            }
            Hit::MoveBlock(block) => {
                blocks(home::moved_earlier(&mine::shown(model), block, |l| mine::pack(l).len() == l.len()))
            }
            Hit::OpenHome => set("open_home", (!model.settings.open_home).into()),
            Hit::PointerOn => set("pointer_on", (!model.settings.pointer_on).into()),
            Hit::PointerStyle(i) => set("pointer_style", cursor::STYLES.get(usize::from(i))?.0.into()),
            Hit::PointerColor(i) => set("pointer_color", cursor::COLORS.get(usize::from(i))?.0.into()),
            Hit::PointerOutline(0) => set("pointer_outline_auto", true.into()),
            Hit::PointerOutline(i) => set("pointer_outline", cursor::COLORS.get(usize::from(i) - 1)?.0.into()),
            Hit::ClearClips => Some(UiMessage::ClearClipboard),
            Hit::Card(card) => {
                let from = if (card as i32) < (self.card as i32) { -1.0 } else { 1.0 };
                self.show_card(card, from)
            }
            Hit::HomeCard => Some(UiMessage::UpdateSetting { key: "home_card".into(), value: self.card.key().into() }),
            // Nothing happens on a machine the command is not for.
            Hit::KeyboardLight => model.system.keyboard_light.then_some(UiMessage::KeyboardLight),
            Hit::Glass => Some(UiMessage::UpdateSetting { key: "liquid_glass".into(), value: (!model.settings.liquid_glass).into() }),
            Hit::ClipHistory => Some(UiMessage::UpdateSetting {
                key: "clipboard_history".into(),
                value: (!model.settings.clipboard_history).into(),
            }),
            Hit::Day(day) => {
                self.day = Some(day);
                self.month = Some(first_of_month(day));
                None
            }
            Hit::Month(step) => {
                let shown = self.month.unwrap_or_else(|| first_of_month(model.now.date_naive()));
                let months = Months::new(step.unsigned_abs());
                self.month = if step < 0 { shown.checked_sub_months(months) } else { shown.checked_add_months(months) };
                None
            }
            Hit::MonthToday => {
                (self.month, self.day) = (None, None);
                None
            }
            Hit::Join(i) => Some(UiMessage::OpenUrl { url: model.events.events.get(i)?.join.clone()? }),
        }
    }

    fn key(&mut self, index: usize, code: u32, ctrl: bool, shift: bool) -> Option<UiMessage> {
        const BACK: u32 = 0x08;
        const TAB: u32 = 0x09;
        const ENTER: u32 = 0x0D;
        const ESCAPE: u32 = 0x1B;
        const SPACE: u32 = 0x20;
        // Page Up and Down, and the up and down arrows, turn the middle view's cards.
        let turns = self.editing.is_none() && self.arranging.is_none() && self.phase() == IslandPhase::Expanded;
        if turns && matches!(code, 0x21 | 0x22 | 0x26 | 0x28) {
            let steps = if matches!(code, 0x22 | 0x28) { 1 } else { -1 };
            return self.show_card(self.model.as_ref()?.step_card(self.card, steps), steps as f32);
        }
        if let Some((text, selected)) = &mut self.editing {
            match code {
                ENTER if self.prompting => {
                    // With no chat command set, Enter means "Do it".
                    let chat = self.model.as_ref().is_some_and(|m| !m.settings.ai_command.is_empty());
                    return if chat || !self.real_input { self.submit_prompt() } else { self.submit_task() };
                }
                // The box stays open, so the next task can be typed straight away.
                ENTER if self.noting => {
                    if text.trim().is_empty() {
                        return self.end_edit(false);
                    }
                    return self.submit_note();
                }
                ENTER if self.searching => {
                    let query = text.trim().to_string();
                    let _ = self.end_edit(false);
                    return (!query.is_empty()).then(|| UiMessage::Music { query: Some(query) });
                }
                ENTER => return self.end_edit(true),
                ESCAPE => return self.end_edit(false),
                BACK if *selected || ctrl => {
                    if *selected {
                        text.clear();
                    } else {
                        let cut = text.trim_end().rfind(' ').map_or(0, |i| i + 1);
                        text.truncate(cut);
                    }
                    *selected = false;
                }
                BACK => {
                    text.pop();
                }
                0x41 if ctrl => *selected = true,
                _ => {}
            }
            return None;
        }
        match code {
            ESCAPE if self.strip != Strip::None => {
                self.strip = Strip::None;
                None
            }
            ESCAPE if self.arranging.is_some() => self.activate(Hit::Arrange),
            ESCAPE => Some(UiMessage::SetPhase { phase: IslandPhase::Compact }),
            TAB => {
                let controls: Vec<Hit> = self.windows[index]
                    .scene
                    .hits
                    .iter()
                    .map(|(_, h)| h.clone())
                    .filter(|h| !matches!(h, Hit::Surface | Hit::Expand))
                    .collect();
                if !controls.is_empty() {
                    let n = controls.len();
                    let at = self.keyboard.as_ref().and_then(|k| controls.iter().position(|c| c == k));
                    let next = match at {
                        Some(i) if shift => (i + n - 1) % n,
                        Some(i) => (i + 1) % n,
                        None => 0,
                    };
                    self.keyboard = Some(controls[next].clone());
                }
                None
            }
            // Left and right adjust whichever slider or arc has focus.
            0x25 | 0x27 => {
                let direction = if code == 0x27 { 1 } else { -1 };
                match self.keyboard {
                    Some(Hit::Volume) => self.nudge_noise(direction),
                    Some(Hit::SystemVolume) => self.nudge_volume(direction),
                    Some(Hit::Dial) => self.nudge_minutes(direction),
                    Some(Hit::Look(look)) => self.nudge_look(look, direction),
                    Some(Hit::PointerSize) => {
                        let size = self.model.as_ref()?.settings.pointer_size.saturating_add_signed(2 * direction);
                        Some(UiMessage::UpdateSetting { key: "pointer_size".into(), value: size.into() })
                    }
                    _ => None,
                }
            }
            // Nothing is chosen for the user while an agent waits.
            ENTER | SPACE if !self.asks.is_empty() && self.keyboard.is_none() => None,
            ENTER | SPACE => {
                let hit = self.keyboard.clone().unwrap_or(Hit::Cta);
                self.activate(hit)
            }
            _ => None,
        }
    }

    fn type_char(&mut self, unit: u16) {
        let most = if self.prompting { 500 } else if self.noting { 300 } else if self.searching { 80 } else if self.finding { 60 } else { 48 };
        if self.finding {
            self.pages.clip_scroll = 0;
        }
        let Some((text, selected)) = &mut self.editing else { return };
        // Ctrl+V arrives as 0x16; other control codes are handled as keys.
        if unit == 0x16 {
            if let Some(pasted) = clipboard::text() {
                if std::mem::take(selected) {
                    text.clear();
                }
                text.extend(pasted.chars().filter(|c| !c.is_control()));
                *text = text.chars().take(most).collect();
            }
            return;
        }
        if unit < 0x20 || unit == 0x7F {
            return;
        }
        // Surrogate pairs arrive as two messages; BMP text is what a task name needs.
        let Some(c) = char::from_u32(u32::from(unit)) else { return };
        if std::mem::take(selected) {
            text.clear();
        }
        if text.chars().count() < most {
            text.push(c);
        }
    }
}

fn first_of_month(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap_or(day)
}

/// The saved offset of the bar from the top middle of a display.
fn saved_position(model: &Model) -> (i32, i32) {
    if model.notch() { (model.settings.notch_x, 0) } else { (model.settings.pill_x, model.settings.pill_y) }
}

#[cfg(test)]
mod render_tests;
