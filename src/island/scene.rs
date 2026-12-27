//! Pure layout: turns the model and view state into shapes and hit regions.
//! Units are logical pixels. x = 0 is the middle of the monitor, y = 0 the top of the island.

use std::sync::Arc;

use chrono::{DateTime, Local, NaiveDate};

use super::{ask, cards, menu};
use crate::picture::Thumb;
use crate::shelf::Shelf;
use crate::alerts::{Alert, Open, Tint};
use crate::assistant::Mic;
use crate::meeting::Stage;
use crate::usage::Usage;
use crate::agents::AgentCapsule;
use crate::clipboard::{History, Transform};
use crate::feeds::{CalendarState, WeatherState};
use crate::media::{MediaCmd, MediaInfo};
use crate::model::{
    ActiveSessionView, AgentState, CompleteView, IslandMode, IslandPhase, NoiseKind, NudgeView, Settings,
    format_duration_short,
};
use crate::system::SystemInfo;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(pub f32, pub f32, pub f32, pub f32);

impl Color {
    pub const fn hex(v: u32) -> Self {
        Self(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0)
    }
    pub const fn alpha(self, a: f32) -> Self {
        Self(self.0, self.1, self.2, a)
    }
}

pub(super) const OBSIDIAN: Color = Color::hex(0x050507);
pub(super) const LABEL: Color = Color::hex(0xffffff);
pub(super) const LABEL2: Color = Color(0.92, 0.92, 0.96, 0.74);
pub(super) const SURFACE: Color = Color(1.0, 1.0, 1.0, 0.08);
pub(super) const SURFACE_HOVER: Color = Color(1.0, 1.0, 1.0, 0.16);
pub(super) const BORDER: Color = Color(1.0, 1.0, 1.0, 0.18);
const SURFACE_PRESSED: Color = Color(1.0, 1.0, 1.0, 0.26);
pub(super) const CREAM: Color = Color::hex(0xf8e8cc);
pub(super) const ON_CREAM: Color = Color::hex(0x14110d);
pub(super) const AMBER: Color = Color::hex(0xf2aa5b);
pub(super) const ON_AMBER: Color = Color::hex(0x1a1208);
pub(super) const CORAL: Color = Color::hex(0xff7b7b);
pub(super) const MINT: Color = Color::hex(0x5ad8ac);
pub(super) const CYAN: Color = Color::hex(0x5ac8fa);
pub(super) const LIME: Color = Color::hex(0xc8e65a);
pub(super) const FOCUS_RING: Color = Color::hex(0x8fd3ff);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    fn union(self, o: Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(x, y, (self.x + self.w).max(o.x + o.w) - x, (self.y + self.h).max(o.y + o.h) - y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Small,
    Label,
    Strong,
    Title,
    Metric,
    Timer,
    /// Fixed width, for commands.
    Mono,
    /// Glyphs from the Windows icon font.
    Icon,
    IconLarge,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// Flat-topped body with concave ears, flush against the screen edge.
    Notch { rect: Rect, radius: f32, ear: f32, color: Color },
    Fill { rect: Rect, radius: f32, color: Color },
    Stroke { rect: Rect, radius: f32, color: Color, width: f32 },
    Dot { x: f32, y: f32, r: f32, color: Color },
    /// Angles in degrees, clockwise from the positive x axis.
    Arc { x: f32, y: f32, r: f32, start: f32, sweep: f32, width: f32, color: Color },
    Line { from: (f32, f32), to: (f32, f32), width: f32, color: Color },
    Triangle { points: [(f32, f32); 3], color: Color },
    Text { rect: Rect, text: String, font: Font, align: Align, color: Color },
    Art { rect: Rect, radius: f32 },
    /// A small picture: a copied image, a file preview or a pointer. `cover` crops it to fill the
    /// rectangle; otherwise all of it is shown inside.
    Picture { thumb: Arc<Thumb>, rect: Rect, radius: f32, cover: bool },
    /// Liquid Glass light: a soft sheen over the body and a bright rim.
    Glass { rect: Rect, radius: f32, notch: bool },
    Clip(Rect),
    Unclip,
}

impl Shape {
    /// Fainter and lower, for content still on its way in. Pictures only move.
    fn fade(&mut self, alpha: f32, down: f32) {
        match self {
            Shape::Notch { rect, color, .. }
            | Shape::Fill { rect, color, .. }
            | Shape::Stroke { rect, color, .. }
            | Shape::Text { rect, color, .. } => {
                rect.y += down;
                color.3 *= alpha;
            }
            Shape::Dot { y, color, .. } | Shape::Arc { y, color, .. } => {
                *y += down;
                color.3 *= alpha;
            }
            Shape::Line { from, to, color, .. } => {
                from.1 += down;
                to.1 += down;
                color.3 *= alpha;
            }
            Shape::Triangle { points, color } => {
                points.iter_mut().for_each(|p| p.1 += down);
                color.3 *= alpha;
            }
            Shape::Art { rect, .. } | Shape::Picture { rect, .. } => rect.y += down,
            Shape::Glass { .. } | Shape::Clip(_) | Shape::Unclip => {}
        }
    }
}

/// How long new content takes to appear, and how long its bars and arcs take to fill.
const APPEAR: f32 = 0.22;
pub const ARRIVE: f32 = 0.6;

/// Fast at first, settling gently; 0 before the start and 1 from the end on.
fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    TodoInput,
    TodoAdd,
    TodoMic,
    TodoToggle(u64),
    TodoRemove(u64),
    TodoClear,
    TodoScroll(i32),
    /// Opens the to-do page.
    TodoAll,
    /// Whether the chosen model reads tasks.
    TodoAi,
    MeetingStart,
    MeetingStop,
    MeetingCopy,
    MeetingFolder,
    MeetingActions,
    MeetingScroll(i32),
    /// Turns answering a meeting's questions on or off.
    MeetingAnswers,
    /// Puts away the answer that dropped down.
    AnswerClose,
    /// Blank island surface: swallows clicks without doing anything.
    Surface,
    Expand,
    Preset(u32),
    Task,
    Sound,
    Noise(NoiseKind),
    Volume,
    Cta,
    Finish,
    More,
    Today,
    Break,
    Mode,
    Settings,
    Quit,
    NudgeBack,
    NudgeYes,
    CompBreak,
    CompAgain,
    CompDone,
    FocusCapsule,
    /// One agent session, by its id.
    Agent(String),
    AgentDismiss,
    Dismiss(String),
    Media(MediaCmd),
    /// A card that dropped down from the bar.
    Alert,
    Glass,
    KeyboardLight,
    /// Shows a card of the middle view.
    Card(Card),
    /// Makes the card on show the one the island opens to.
    HomeCard,
    Style(IslandMode),
    Look(Look),
    ResetLook,
    Switch(Switch),
    AiInput,
    MusicSearch,
    MusicOpen,
    MusicClose,
    AiSend,
    AiDo,
    /// The mic button: listen for a spoken task, or finish listening.
    AiVoice,
    AiStop,
    AiClear,
    AskAllow,
    AskDeny,
    AskElsewhere,
    AskOption(usize),
    AskSend,
    /// The sun and its arc: drag to set the time.
    Dial,
    Toggle(Toggle),
    /// Opens the full menu on a page.
    Menu(Page),
    Pin,
    Collapse,
    Lock,
    Screenshot,
    LockTile,
    ScreenshotTile,
    Quiet,
    SystemVolume,
    /// Copies a remembered item back, by its id.
    Clip(u64),
    ClearClips,
    ClipHistory,
    ClipPin(u64),
    ClipRemove(u64),
    /// Copies an item back in another spelling.
    ClipAs(u64, Transform),
    ClipOpen(u64),
    /// A filter of the clipboard page, by its place in the list.
    ClipFilter(u8),
    ClipSearch,
    ClipScroll(i32),
    /// A file on the shelf, by its place: open it, or drag it out.
    File(usize),
    FileShow(usize),
    FileCopy(usize),
    FileRemove(usize),
    FileScroll(i32),
    ChooseFiles,
    ClearFiles,
    /// Starts or ends choosing the Home page's widgets.
    EditHome,
    AddWidget(Widget),
    RemoveWidget(Widget),
    /// Moves a widget one place towards the start.
    MoveWidget(Widget),
    OpenHome,
    /// Starts or ends customising the middle view.
    Arrange,
    /// Which of the two things is being customised: My card, or the cards.
    ArrangeTab(bool),
    /// Puts a card in the middle view, or takes it out.
    ShowCard(Card),
    MoveCard(Card),
    AddBlock(Widget),
    /// The pixel picture in the closed bar: 0 for none, else one more than its place.
    BarArt(u8),
    RemoveBlock(Widget),
    MoveBlock(Widget),
    PointerOn,
    PointerStyle(u8),
    PointerColor(u8),
    /// 0 picks the outline automatically; the rest are colours.
    PointerOutline(u8),
    PointerSize,
    Day(NaiveDate),
    Month(i32),
    MonthToday,
    /// A meeting, by its place in the calendar.
    Join(usize),
    /// Opens the settings where a city or calendar is entered.
    SetUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    Wifi,
    Bluetooth,
    Sound,
    Mic,
    Awake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    Home,
    Timer,
    Music,
    Calendar,
    Clipboard,
    Files,
    Todo,
    Meeting,
    Pointer,
    Agents,
    System,
}

/// A block of the full menu's Home page. The page is a grid of four columns and two rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Widget {
    Music,
    Weather,
    Today,
    Focus,
    System,
    Clock,
    Clipboard,
    Controls,
    Agents,
    Files,
    Todo,
}

impl Widget {
    pub const ALL: [Widget; 11] = [
        Widget::Music,
        Widget::Weather,
        Widget::Today,
        Widget::Focus,
        Widget::Clock,
        Widget::Clipboard,
        Widget::Controls,
        Widget::System,
        Widget::Agents,
        Widget::Files,
        Widget::Todo,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Widget::Music => "Music",
            Widget::Weather => "Weather",
            Widget::Today => "Today",
            Widget::Focus => "Focus",
            Widget::System => "System",
            Widget::Clock => "Clock",
            Widget::Clipboard => "Clipboard",
            Widget::Controls => "Controls",
            Widget::Agents => "AI agents",
            Widget::Files => "Files",
            Widget::Todo => "To-do",
        }
    }

    /// The name it is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Widget::Music => "music",
            Widget::Weather => "weather",
            Widget::Today => "today",
            Widget::Focus => "focus",
            Widget::System => "system",
            Widget::Clock => "clock",
            Widget::Clipboard => "clipboard",
            Widget::Controls => "controls",
            Widget::Agents => "agents",
            Widget::Files => "files",
            Widget::Todo => "todo",
        }
    }

    pub fn from_key(key: &str) -> Option<Widget> {
        Widget::ALL.into_iter().find(|w| w.key() == key)
    }

    /// Columns it takes; every widget is one row tall.
    pub fn columns(self) -> usize {
        match self {
            Widget::Music | Widget::Clipboard | Widget::Controls | Widget::Agents | Widget::Todo => 2,
            _ => 1,
        }
    }
}

/// What the pages of the full menu keep between frames.
#[derive(Debug, Clone, Default)]
pub struct PageState {
    /// The Home page is having its widgets chosen.
    pub editing: bool,
    pub filter: u8,
    pub clip_scroll: usize,
    pub file_scroll: usize,
    /// What the clipboard is being searched for, and whether the box has the keyboard.
    pub search: String,
    pub searching: bool,
    /// The pointers as they would look, in the order the Pointer page shows them.
    pub pointers: Arc<Vec<Arc<Thumb>>>,
    /// The size being dragged, applied when the button is let go.
    pub pointer_size: Option<u32>,
    /// The shelf file just copied.
    pub file_copied: Option<usize>,
    pub todo_scroll: usize,
    pub meeting_scroll: usize,
}

/// The cards of the middle view, in the order the wheel steps through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Card {
    #[default]
    Timer,
    Clock,
    Controls,
    Calendar,
    Clipboard,
    Music,
    Weather,
    System,
    Agents,
    Ask,
    Size,
    /// The user's own card, filled with blocks they choose.
    Mine,
    /// The to-do list.
    Todo,
    /// Recording a meeting and reading its notes.
    Meeting,
}

impl Card {
    pub const ALL: [Card; 14] = [
        Card::Timer,
        Card::Todo,
        Card::Meeting,
        Card::Mine,
        Card::Clock,
        Card::Controls,
        Card::Calendar,
        Card::Clipboard,
        Card::Music,
        Card::Weather,
        Card::System,
        Card::Agents,
        Card::Ask,
        Card::Size,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Card::Timer => "Timer",
            Card::Clock => "Clock",
            Card::Controls => "Controls",
            Card::Calendar => "Calendar",
            Card::Clipboard => "Clipboard",
            Card::Music => "Music",
            Card::Weather => "Weather",
            Card::System => "System",
            Card::Agents => "AI agents",
            Card::Ask => "Ask AI",
            Card::Size => "Size & shape",
            Card::Mine => "My card",
            Card::Todo => "To-do",
            Card::Meeting => "Meeting",
        }
    }

    /// The name the home card is saved under.
    pub fn key(self) -> &'static str {
        match self {
            Card::Timer => "timer",
            Card::Clock => "clock",
            Card::Controls => "controls",
            Card::Calendar => "calendar",
            Card::Clipboard => "clipboard",
            Card::Music => "music",
            Card::Weather => "weather",
            Card::System => "system",
            Card::Agents => "agents",
            Card::Ask => "ask",
            Card::Size => "size",
            Card::Mine => "mine",
            Card::Todo => "todo",
            Card::Meeting => "meeting",
        }
    }

    pub fn from_key(key: &str) -> Option<Card> {
        Card::ALL.into_iter().find(|c| c.key() == key)
    }
}

/// The saved cards of the middle view; all of them if none that is saved is known.
pub fn cards_of(settings: &Settings) -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    for card in settings.cards.iter().filter_map(|k| Card::from_key(k)) {
        if !out.contains(&card) {
            out.push(card);
        }
    }
    if out.is_empty() { Card::ALL.to_vec() } else { out }
}

/// The home card: the saved one, or the first card if it was taken out.
pub fn home_of(settings: &Settings) -> Card {
    let saved = Card::from_key(&settings.home_card).unwrap_or_default();
    let cards = cards_of(settings);
    if cards.contains(&saved) { saved } else { cards[0] }
}

/// An on/off switch on the size card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    Peek,
    AutoHide,
    BlackBar,
}

impl Switch {
    pub const ALL: [Switch; 3] = [Switch::Peek, Switch::AutoHide, Switch::BlackBar];

    pub fn glyph(self) -> char {
        match self {
            Switch::Peek => '\u{E7B3}',
            Switch::AutoHide => '\u{E890}',
            Switch::BlackBar => '\u{E7F4}',
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Switch::Peek => "Peek on hover",
            Switch::AutoHide => "Auto-hide",
            Switch::BlackBar => "Black bar",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Switch::Peek => "hover_peek",
            Switch::AutoHide => "auto_hide",
            Switch::BlackBar => "black_bar",
        }
    }

    pub fn on(self, s: &Settings) -> bool {
        match self {
            Switch::Peek => s.hover_peek,
            Switch::AutoHide => s.auto_hide,
            Switch::BlackBar => s.black_bar,
        }
    }
}

/// A slider on the size card. Each edits the shape in use, notch or pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Size,
    Width,
    Opacity,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Size, Look::Width, Look::Opacity];

    pub fn title(self) -> &'static str {
        match self {
            Look::Size => "Size",
            Look::Width => "Width",
            Look::Opacity => "Opacity",
        }
    }

    /// Lowest, highest and one step.
    fn range(self) -> (f32, f32, f32) {
        match self {
            Look::Size => (crate::model::SCALES.0, crate::model::SCALES.1, 0.05),
            Look::Width => (140.0, 360.0, 4.0),
            Look::Opacity => (0.35, 1.0, 0.05),
        }
    }

    pub fn value(self, s: &Settings, notch: bool) -> f32 {
        match (self, notch) {
            (Look::Size, true) => s.notch_scale,
            (Look::Size, false) => s.pill_scale,
            (Look::Width, true) => s.notch_width as f32,
            (Look::Width, false) => s.pill_width as f32,
            (Look::Opacity, true) => s.notch_opacity,
            (Look::Opacity, false) => s.pill_opacity,
        }
    }

    /// The value `level` of the way along the slider, on a whole step.
    pub fn at(self, level: f32) -> f32 {
        let (low, high, step) = self.range();
        let value = low + (high - low) * level.clamp(0.0, 1.0);
        ((value / step).round() * step).clamp(low, high)
    }

    pub fn nudged(self, value: f32, direction: i32) -> f32 {
        let (low, high, step) = self.range();
        (value + step * direction as f32).clamp(low, high)
    }

    pub fn level(self, value: f32) -> f32 {
        let (low, high, _) = self.range();
        ((value - low) / (high - low)).clamp(0.0, 1.0)
    }

    pub fn text(self, value: f32) -> String {
        match self {
            Look::Width => format!("{value:.0} px"),
            _ => format!("{:.0}%", value * 100.0),
        }
    }

    /// The setting this changes, and its new value as the settings expect it.
    pub fn setting(self, value: f32, notch: bool) -> (String, serde_json::Value) {
        let shape = if notch { "notch" } else { "pill" };
        match self {
            Look::Size => (format!("{shape}_scale"), value.into()),
            Look::Width => (format!("{shape}_width"), (value.round() as u64).into()),
            Look::Opacity => (format!("{shape}_opacity"), value.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Strip {
    #[default]
    None,
    Sound,
    More,
}

#[derive(Debug, Clone)]
pub struct Model {
    pub phase: IslandPhase,
    pub session: Option<ActiveSessionView>,
    pub nudge: Option<NudgeView>,
    pub complete: Option<CompleteView>,
    pub agents: Vec<AgentCapsule>,
    pub media: Option<MediaInfo>,
    pub settings: Settings,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub high_contrast: bool,
    pub fullscreen: bool,
    pub tracked_secs: u64,
    pub productive_secs: u64,
    pub goal_secs: u64,
    pub goal_pct: u8,
    pub system: Arc<SystemInfo>,
    pub clipboard: History,
    pub shelf: Shelf,
    pub todos: std::sync::Arc<Vec<crate::todo::Todo>>,
    pub meeting: std::sync::Arc<crate::meeting::View>,
    /// Lists the chosen model is reading now.
    pub reading: usize,
    pub weather: Arc<WeatherState>,
    pub events: Arc<CalendarState>,
    pub usage: Arc<Usage>,
    pub ai: Arc<crate::assistant::Talk>,
    pub player: bool,
    pub now: DateTime<Local>,
}

impl Model {
    pub fn media(&self) -> Option<&MediaInfo> {
        self.media.as_ref().filter(|_| self.settings.show_media)
    }
    /// The song the closed bar is showing. A paused one stays only in the opened island.
    pub fn bar_media(&self) -> Option<&MediaInfo> {
        self.media().filter(|media| media.on_bar)
    }
    pub fn agents(&self) -> &[AgentCapsule] {
        if self.settings.show_agents { &self.agents } else { &[] }
    }
    pub fn notch(&self) -> bool {
        self.settings.island_mode == IslandMode::Notch
    }
    pub fn user_scale(&self) -> f32 {
        let s = if self.notch() { self.settings.notch_scale } else { self.settings.pill_scale };
        let (low, high) = crate::model::SCALES;
        if s.is_finite() { s.clamp(low, high) } else { crate::model::DEFAULT_SCALE }
    }
    /// Width of the closed bar as it stands.
    pub(super) fn closed_width(&self) -> f32 {
        self.bar_width() + bar_extra(self)
    }
    pub(super) fn bar_width(&self) -> f32 {
        let w = if self.notch() { self.settings.notch_width } else { self.settings.pill_width };
        (w as f32).clamp(140.0, 360.0)
    }
    fn background(&self) -> Color {
        if self.high_contrast {
            return Color(0.0, 0.0, 0.0, 1.0);
        }
        let o = if self.notch() { self.settings.notch_opacity } else { self.settings.pill_opacity };
        let o = if self.reduce_transparency || !o.is_finite() { 1.0 } else { o.clamp(0.35, 1.0) };
        // Glass needs to let the blur through; dark enough that white text still reads.
        OBSIDIAN.alpha(if self.glass() { o * 0.56 } else { o })
    }
    /// The cards of the middle view, in the user's order.
    pub fn cards(&self) -> Vec<Card> {
        cards_of(&self.settings)
    }

    /// The card `steps` along from `card`, going round at either end.
    pub fn step_card(&self, card: Card, steps: i32) -> Card {
        let cards = self.cards();
        let count = cards.len() as i32;
        let at = match cards.iter().position(|&c| c == card) {
            Some(at) => at as i32,
            // From a card that was taken out, forward starts at the first.
            None if steps > 0 => -1,
            None => count,
        };
        cards[(at + steps).rem_euclid(count) as usize]
    }

    pub fn home_card(&self) -> Card {
        home_of(&self.settings)
    }
    pub fn glass(&self) -> bool {
        self.settings.liquid_glass && !self.reduce_transparency && !self.high_contrast
    }
}

/// Everything about one island window that is not part of the app's data.
#[derive(Debug, Clone)]
pub struct View {
    pub phase: IslandPhase,
    pub strip: Strip,
    /// Task name being edited; the flag means the whole text is selected.
    pub editing: Option<(String, bool)>,
    pub selected_minutes: u32,
    pub agent: Option<String>,
    /// What is in the to-do box, and whether the keyboard is in it.
    pub note: String,
    pub noting: bool,
    pub hover: Option<Hit>,
    /// The control the mouse button is down on.
    pub pressed: Option<Hit>,
    pub keyboard: Option<Hit>,
    /// Seconds since the island opened something else, and since that or the card last changed.
    pub opened: f32,
    pub age: f32,
    /// What is being typed into the music search box.
    pub query: Option<String>,
    /// Seconds since start, for animation.
    pub time: f32,
    pub page: Page,
    /// First day of the month the calendar shows, and the day picked in it.
    pub month: NaiveDate,
    pub day: NaiveDate,
    /// The full menu stays open when the pointer leaves.
    pub pinned: bool,
    /// Minutes under the pointer while the sun is being dragged.
    pub dial: Option<u32>,
    /// The clipboard entry that was just copied back.
    /// The clipboard item just copied back.
    pub copied: Option<u64>,
    /// The card to drop down while the island is closed.
    pub alert: Option<Arc<Alert>>,
    /// A meeting's question and its answer, until put away.
    pub answer: Option<Arc<crate::meeting::Answer>>,
    /// The card of the middle view, and how far it still has to slide into place.
    pub card: Card,
    pub slide: f32,
    /// The size being dragged, applied when the button is let go.
    pub sizing: Option<f32>,
    /// The closed bar is out of the way until the pointer comes to it.
    pub tucked: bool,
    /// The agent prompt on show, how far through its questions it is, and how many wait behind.
    pub ask: Option<Arc<crate::approvals::Pending>>,
    pub ask_step: usize,
    pub chosen: Vec<usize>,
    pub more: usize,
    /// A click that did not come from a mouse was just turned down.
    pub refused: bool,
    /// The "Ask AI" box and whether it has the keyboard.
    pub draft: String,
    pub typing: bool,
    pub pages: PageState,
    /// The middle view is being customised: true on My card's tab, false on the cards'.
    pub arranging: Option<bool>,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub shapes: Vec<Shape>,
    pub hits: Vec<(Rect, Hit)>,
    pub bounds: Rect,
    /// Where the draggable arc was drawn: its origin and size factor.
    pub dial: Option<((f32, f32), f32)>,
}

impl Scene {
    pub fn hit(&self, x: f32, y: f32) -> Option<&(Rect, Hit)> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y))
    }
}

pub const BAR_H: f32 = 34.0;
const EAR: f32 = 12.0;
const MUSIC_EXTRA: f32 = 64.0;

/// Bars that move with the voice, centred in `r`; while the words are being written down a
/// ripple runs along them instead.
pub(super) fn wave(p: &mut Painter, m: &Model, time: f32, r: Rect, count: usize) {
    // A ripple while it is busy rather than listening.
    let writing = m.ai.mic != Mic::Listening;
    let loud = f32::from(m.ai.level) / 100.0;
    let (step, thick) = (r.w / count as f32, (r.w / count as f32 * 0.55).min(4.0));
    let middle = (count as f32 - 1.0) / 2.0;
    for i in 0..count {
        let at = i as f32;
        // Taller in the middle, like a voice.
        let shape = 1.0 - 0.6 * ((at - middle) / middle.max(1.0)).abs();
        let part = if writing {
            let along = if m.reduce_motion { 0.0 } else { (time * 7.0 - at * 0.55).sin().max(0.0) };
            0.12 + 0.45 * along
        } else if m.reduce_motion {
            loud * shape
        } else {
            let own = (time * (6.0 + (at * 1.7) % 4.0) + at * 2.1).sin().abs();
            // Never quite still, so it is seen to be open.
            (loud * shape * (0.45 + 0.55 * own)).max(0.08 * own)
        };
        let height = (part * r.h).clamp(thick.min(r.h), r.h);
        let x = r.x + at * step + (step - thick) / 2.0;
        p.fill(Rect::new(x, r.y + (r.h - height) / 2.0, thick, height), thick / 2.0, CYAN);
    }
}

/// The closed bar while the microphone is in use.
fn voice_bar(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let words = match (m.ai.mic, m.ai.again) {
        (Mic::Writing, _) => "Got it",
        (Mic::Speaking, _) => "Speaking",
        (_, true) => "What next?",
        _ => "Listening",
    };
    p.icon(r.x + 18.0, r.y + r.h / 2.0, '\u{E720}', Font::Icon, CYAN);
    let wide = (r.w * 0.42).min(96.0);
    p.text(Rect::new(r.x + 34.0, r.y, r.w - wide - 50.0, r.h), words, Font::Strong, Align::Left, LABEL);
    wave(p, m, v.time, Rect::new(r.x + r.w - wide - 14.0, r.y + 6.0, wide, r.h - 12.0), 14);
}
/// What is left of a tucked bar: a sliver to see, and a little more to catch the pointer.
const TUCKED_H: f32 = 4.0;
const TUCKED_REACH: f32 = 9.0;

/// Whether the closed bar sums up the home card: nothing live has a better claim to it.
fn glancing(m: &Model) -> bool {
    let says_something = match m.home_card() {
        Card::Timer | Card::Size | Card::Meeting => false,
        // My card has something to say once it holds the clock or the weather.
        Card::Mine => super::mine::glances(m),
        Card::Todo => crate::todo::open(&m.todos) > 0,
        _ => true,
    };
    says_something && m.bar_media().is_none() && m.session.is_none()
}

/// The room a pixel picture takes at the left of the closed bar.
const ART_WIDTH: f32 = 26.0;

/// Whether a pixel picture is on screen and moving: in a closed bar `height` tall, or in the
/// editor, where every one of them is shown to choose from.
pub fn art_moving(m: &Model, v: &View, height: f32) -> bool {
    if m.reduce_motion || v.tucked {
        return false;
    }
    let choosing = v.phase == IslandPhase::Expanded && v.arranging == Some(true);
    let in_bar = height <= BAR_H
        && v.ask.is_none()
        && v.alert.is_none()
        && m.ai.mic == Mic::Off
        && m.bar_media().is_none()
        && super::pixel::from_key(&m.settings.bar_art).is_some();
    choosing || in_bar
}

/// How much wider the closed bar gets for what it has to say.
fn bar_extra(m: &Model) -> f32 {
    let art = match super::pixel::from_key(&m.settings.bar_art) {
        Some(_) if m.ai.mic == Mic::Off && m.bar_media().is_none() && m.meeting.stage == Stage::Idle => ART_WIDTH,
        _ => 0.0,
    };
    art + match m.home_card() {
        _ if m.ai.mic != Mic::Off => MUSIC_EXTRA,
        _ if m.meeting.stage != Stage::Idle => 0.0,
        // A song title needs more room than a timer does.
        _ if m.bar_media().is_some() => MUSIC_EXTRA,
        Card::Calendar | Card::Todo if glancing(m) => MUSIC_EXTRA,
        Card::Weather if glancing(m) => 24.0,
        Card::Mine if glancing(m) => (super::mine::bar_need(m) - m.bar_width()).max(0.0),
        _ => 0.0,
    }
}

/// Target width, height and corner radius of the main body.
pub fn body_size(m: &Model, v: &View) -> (f32, f32, f32) {
    let notch = m.notch();
    let big = |w: f32, h: f32, notch_r: f32, pill_r: f32| (w.max(m.bar_width()), h, if notch { notch_r } else { pill_r });
    // A waiting agent comes before everything else.
    if let Some(a) = &v.ask {
        return big(ask::WIDTH, ask::height(a, v), 24.0, 28.0);
    }
    if let Some(a) = shown_alert(v) {
        return if a.small { big(230.0, 46.0, 18.0, 23.0) } else { big(392.0, 76.0, 22.0, 26.0) };
    }
    if let Some(a) = shown_answer(v) {
        return big(super::meet::ANSWER_WIDTH, super::meet::answer_height(a), 26.0, 28.0);
    }
    if v.tucked {
        return (m.closed_width(), TUCKED_H, 2.0);
    }
    match v.phase {
        // Choosing widgets takes a tray under the grid.
        IslandPhase::Full => {
            let tray = if v.page == Page::Home && v.pages.editing { super::home::TRAY } else { 0.0 };
            big(700.0, 388.0 + tray, 26.0, 28.0)
        }
        IslandPhase::Expanded => {
            // Each card is as tall as what it holds. Only the timer has the music bar and a strip.
            let height = match v.card {
                _ if v.arranging.is_some() => super::mine::editor_height(m, v),
                Card::Timer => {
                    let media = if m.media().is_some() { 60.0 } else { 0.0 };
                    let strip = if v.strip == Strip::None { 0.0 } else { 44.0 };
                    cards::SHORTEST + media + strip
                }
                card => cards::height(m, card),
            };
            big(cards::WIDTH + cards::RAIL, height, 26.0, 28.0)
        }
        IslandPhase::Nudge if m.nudge.is_some() => big(428.0, 76.0, 22.0, 24.0),
        IslandPhase::Complete if m.complete.is_some() => big(388.0, 152.0, 22.0, 24.0),
        IslandPhase::Agent if focused_agent(m, v).is_some() => big(376.0, 74.0, 22.0, 24.0),
        _ => big(m.closed_width(), BAR_H, 15.0, BAR_H / 2.0),
    }
}

fn shown_alert(v: &View) -> Option<&Alert> {
    v.alert.as_deref().filter(|_| v.phase == IslandPhase::Compact)
}

fn shown_answer(v: &View) -> Option<&crate::meeting::Answer> {
    v.answer.as_deref().filter(|_| v.phase == IslandPhase::Compact)
}

fn focused_agent<'a>(m: &'a Model, v: &View) -> Option<&'a AgentCapsule> {
    let id = v.agent.as_deref()?;
    m.agents().iter().find(|a| a.id == id)
}

pub(super) struct Painter<'a> {
    pub(super) scene: Scene,
    pub(super) measure: &'a dyn Fn(&str, Font) -> f32,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    keyboard: Option<Hit>,
    high_contrast: bool,
    age: f32,
}

impl Painter<'_> {
    /// How much of the way in is done, for things that fill or sweep.
    pub(super) fn intro(&self) -> f32 {
        ease_out(self.age / ARRIVE)
    }
    /// Brings the shapes drawn since `from` up into place, `delay` seconds after the rest.
    pub(super) fn rise(&mut self, from: usize, delay: f32) {
        self.settle(from, self.age - delay);
    }
    /// Fades the shapes drawn since `from` as they were `age` seconds after appearing.
    fn settle(&mut self, from: usize, age: f32) {
        let t = ease_out(age / APPEAR);
        if t < 1.0 {
            self.scene.shapes[from..].iter_mut().for_each(|shape| shape.fade(t, (1.0 - t) * 8.0));
        }
    }
    pub(super) fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.scene.shapes.push(Shape::Fill { rect, radius, color });
    }
    pub(super) fn text(&mut self, rect: Rect, text: impl Into<String>, font: Font, align: Align, color: Color) {
        let color = if self.high_contrast && color == LABEL2 { LABEL } else { color };
        self.scene.shapes.push(Shape::Text { rect, text: text.into(), font, align, color });
    }
    pub(super) fn dot(&mut self, x: f32, y: f32, r: f32, color: Color) {
        self.scene.shapes.push(Shape::Dot { x, y, r, color });
    }
    pub(super) fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        self.scene.shapes.push(Shape::Line { from, to, width, color });
    }
    pub(super) fn arc(&mut self, x: f32, y: f32, r: f32, start: f32, sweep: f32, width: f32, color: Color) {
        self.scene.shapes.push(Shape::Arc { x, y, r, start, sweep, width, color });
    }
    /// Registers a control and draws its keyboard focus ring.
    pub(super) fn control(&mut self, rect: Rect, radius: f32, hit: Hit) {
        if self.keyboard.as_ref() == Some(&hit) {
            let ring = Rect::new(rect.x - 2.0, rect.y - 2.0, rect.w + 4.0, rect.h + 4.0);
            self.scene.shapes.push(Shape::Stroke { rect: ring, radius: radius + 2.0, color: FOCUS_RING, width: 2.0 });
        }
        self.scene.hits.push((rect, hit));
    }
    pub(super) fn hovered(&self, hit: &Hit) -> bool {
        self.hover.as_ref() == Some(hit)
    }
    /// A pill button; `primary` is a solid fill with its text colour.
    pub(super) fn chip(&mut self, rect: Rect, label: &str, hit: Hit, primary: Option<(Color, Color)>, text: Color) {
        let down = self.held(&hit);
        let face = if down { Rect::new(rect.x + 1.5, rect.y + 1.0, rect.w - 3.0, rect.h - 2.0) } else { rect };
        let radius = face.h / 2.0;
        match primary {
            Some((bg, fg)) => {
                let shade = if down { 0.72 } else if self.hovered(&hit) { 0.86 } else { 1.0 };
                self.fill(face, radius, bg.alpha(shade * bg.3));
                self.text(face, label, Font::Strong, Align::Center, fg);
            }
            None => {
                let fill = if down { SURFACE_PRESSED } else if self.hovered(&hit) { SURFACE_HOVER } else { SURFACE };
                self.fill(face, radius, fill);
                let border = if self.high_contrast { LABEL } else { BORDER };
                self.scene.shapes.push(Shape::Stroke { rect: face, radius, color: border, width: 1.0 });
                self.text(face, label, Font::Label, Align::Center, text);
            }
        }
        self.control(rect, rect.h / 2.0, hit);
    }
    fn held(&self, hit: &Hit) -> bool {
        self.pressed.as_ref() == Some(hit)
    }
    /// One of several options; the chosen one is tinted and outlined.
    pub(super) fn choice(&mut self, rect: Rect, label: &str, hit: Hit, chosen: bool) {
        if !chosen {
            return self.chip(rect, label, hit, None, LABEL);
        }
        let radius = rect.h / 2.0;
        self.fill(rect, radius, CREAM.alpha(if self.hovered(&hit) { 0.24 } else { 0.16 }));
        self.scene.shapes.push(Shape::Stroke { rect, radius, color: CREAM, width: 1.2 });
        self.text(rect, label, Font::Strong, Align::Center, CREAM);
        self.control(rect, radius, hit);
    }
    pub(super) fn round_button(&mut self, x: f32, y: f32, r: f32, hit: Hit) {
        let color = if self.held(&hit) { SURFACE_PRESSED } else if self.hovered(&hit) { SURFACE_HOVER } else { SURFACE };
        self.dot(x, y, if self.held(&hit) { r - 1.0 } else { r }, color);
        self.control(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, hit);
    }
    pub(super) fn triangle(&mut self, x: f32, y: f32, size: f32, direction: f32, color: Color) {
        let points = [(x - size * 0.4 * direction, y - size * 0.55), (x + size * 0.55 * direction, y), (x - size * 0.4 * direction, y + size * 0.55)];
        self.scene.shapes.push(Shape::Triangle { points, color });
    }
    pub(super) fn pause(&mut self, x: f32, y: f32, color: Color) {
        self.fill(Rect::new(x - 4.5, y - 5.0, 3.0, 10.0), 1.0, color);
        self.fill(Rect::new(x + 1.5, y - 5.0, 3.0, 10.0), 1.0, color);
    }
    pub(super) fn icon(&mut self, x: f32, y: f32, glyph: char, font: Font, color: Color) {
        self.scene.shapes.push(Shape::Text { rect: Rect::new(x - 15.0, y - 15.0, 30.0, 30.0), text: glyph.to_string(), font, align: Align::Center, color });
    }
    /// A round button showing a glyph; filled when `on`.
    pub(super) fn icon_button(&mut self, x: f32, y: f32, r: f32, hit: Hit, glyph: char, on: bool, color: Color) {
        let fill = match (on, self.hovered(&hit)) {
            (true, false) => CREAM,
            (true, true) => CREAM.alpha(0.86),
            (false, false) => SURFACE,
            (false, true) => SURFACE_HOVER,
        };
        let (fill, size) = match self.held(&hit) {
            true => (if on { CREAM.alpha(0.72) } else { SURFACE_PRESSED }, r - 1.0),
            false => (fill, r),
        };
        self.dot(x, y, size, fill);
        self.icon(x, y, glyph, Font::Icon, if on { ON_CREAM } else { color });
        self.control(Rect::new(x - r, y - r, r * 2.0, r * 2.0), r, hit);
    }
    fn body(&mut self, rect: Rect, radius: f32, notch: bool, color: Color) {
        if notch {
            self.scene.shapes.push(Shape::Notch { rect, radius, ear: EAR, color });
        } else {
            self.fill(rect, radius, color);
        }
        if self.high_contrast {
            self.scene.shapes.push(Shape::Stroke { rect, radius: if notch { 4.0 } else { radius }, color: LABEL, width: 1.5 });
        }
    }
}

pub fn clock(secs: u32) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

pub fn build(m: &Model, v: &View, size: (f32, f32, f32), measure: &dyn Fn(&str, Font) -> f32) -> Scene {
    let (w, h, radius) = size;
    let mut p = Painter {
        scene: Scene::default(),
        measure,
        hover: v.hover.clone(),
        pressed: v.pressed.clone(),
        keyboard: v.keyboard.clone(),
        high_contrast: m.high_contrast,
        age: v.age,
    };
    let body = Rect::new(-w / 2.0, 0.0, w, h);
    let notch = m.notch();
    if v.tucked && h <= TUCKED_H + 0.5 {
        let reach = Rect::new(body.x, 0.0, body.w, TUCKED_REACH);
        // Windows passes clicks through a fully clear pixel, so the reach is all but clear.
        p.fill(reach, 0.0, Color(0.0, 0.0, 0.0, 0.008));
        p.fill(Rect::new(-36.0, 0.0, 72.0, TUCKED_H), 2.0, Color(0.0, 0.0, 0.0, 0.85));
        p.fill(Rect::new(-28.0, 1.0, 56.0, 2.0), 1.0, Color(1.0, 1.0, 1.0, 0.35));
        p.scene.hits.push((reach, Hit::Expand));
        p.scene.bounds = reach;
        return p.scene;
    }
    p.body(body, radius, notch, m.background());
    let ear = if notch { EAR } else { 0.0 };
    let (tw, th, _) = body_size(m, v);
    let content = Rect::new(-tw / 2.0, 0.0, tw, th);
    let compact = th <= BAR_H;
    if m.glass() {
        p.scene.shapes.push(Shape::Glass { rect: body, radius, notch });
    }
    let whole = match shown_alert(v) {
        _ if v.ask.is_some() => Hit::Surface,
        Some(a) if !a.small => Hit::Alert,
        Some(_) => Hit::Expand,
        None if compact => Hit::Expand,
        None => Hit::Surface,
    };
    p.scene.hits.push((body, whole));
    p.scene.shapes.push(Shape::Clip(body));
    let inside = p.scene.shapes.len();
    match v.phase {
        _ if v.ask.is_some() => ask::card(&mut p, v, content),
        _ if shown_alert(v).is_some() => alert_card(&mut p, v, content),
        _ if shown_answer(v).is_some() => super::meet::answer_card(&mut p, m, v, content),
        _ if compact => bar(&mut p, m, v, content),
        IslandPhase::Full => menu::full(&mut p, m, v, content),
        IslandPhase::Expanded => cards::show(&mut p, m, v, content, |p, r| expanded(p, m, v, r)),
        IslandPhase::Nudge => nudge(&mut p, m, content),
        IslandPhase::Complete => complete(&mut p, m, content),
        _ => agent(&mut p, m, v, content),
    }
    p.settle(inside, v.opened);
    p.scene.shapes.push(Shape::Unclip);

    let mut bounds = Rect::new(body.x - ear, 0.0, body.w + ear * 2.0, body.h);
    // The full menu has its own page for activities.
    if v.phase != IslandPhase::Full {
        for r in capsules(&mut p, m, v, body.x + body.w + ear + 8.0) {
            bounds = bounds.union(r);
        }
    }
    // Room for focus rings and antialiasing.
    p.scene.bounds = Rect::new(bounds.x - 3.0, 0.0, bounds.w + 6.0, bounds.h + 3.0);
    p.scene
}

/// The main bar: music when something is playing, otherwise the focus timer or today's total.
fn bar(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let mid = r.y + r.h / 2.0;
    let right = r.x + r.w;
    if m.ai.mic != Mic::Off {
        return voice_bar(p, m, v, r);
    }
    // A meeting being recorded is never out of sight.
    if m.meeting.stage != Stage::Idle {
        return super::meet::bar(p, m, r);
    }
    if let Some(media) = m.bar_media() {
        let art = Rect::new(r.x + 9.0, mid - 11.0, 22.0, 22.0);
        artwork(p, media, art, 11.0);
        p.text(Rect::new(r.x + 39.0, r.y, r.w - 39.0 - 40.0, r.h), media.title.clone(), Font::Strong, Align::Left, LABEL);
        let moving = media.playing && !m.reduce_motion;
        for i in 0..4 {
            let speed = [7.3, 9.1, 6.2, 8.4][i];
            let level = if moving {
                4.0 + 11.0 * (v.time * speed + i as f32 * 1.7).sin().abs()
            } else if media.playing {
                [8.0, 14.0, 10.0, 6.0][i]
            } else {
                3.5
            };
            let x = right - 31.0 + i as f32 * 5.0;
            p.fill(Rect::new(x, mid - level / 2.0, 3.0, level), 1.5, LIME);
        }
        return;
    }
    let r = match super::pixel::from_key(&m.settings.bar_art) {
        Some(art) => {
            let time = if m.reduce_motion { 0.0 } else { v.time };
            super::pixel::draw(p, art, r.x + 10.0, mid - 11.0, time);
            Rect::new(r.x + ART_WIDTH, r.y, r.w - ART_WIDTH, r.h)
        }
        None => r,
    };
    if glancing(m) {
        return cards::glance(p, m, r);
    }

    let (dot, primary) = match &m.session {
        Some(s) => (if s.paused { LABEL2 } else { AMBER }, clock(s.remaining_secs)),
        None if m.tracked_secs >= 60 => (MINT, format_duration_short(m.tracked_secs)),
        None => (MINT, "Focus".to_string()),
    };
    p.dot(r.x + 17.0, mid, 3.5, dot);
    p.text(Rect::new(r.x + 28.0, r.y, r.w - 70.0, r.h), primary, Font::Strong, Align::Left, LABEL);
    if !m.shelf.is_empty() {
        p.icon(right - 62.0, mid, '\u{E8B7}', Font::Icon, LABEL2);
        p.text(Rect::new(right - 52.0, r.y, 14.0, r.h), m.shelf.len().to_string(), Font::Small, Align::Left, LABEL2);
    }
    let fraction = m.session.as_ref().map_or_else(|| goal_fraction(m), |s| s.progress);
    p.arc(right - 24.0, mid + 5.0, 11.0, 180.0, 180.0, 2.5, SURFACE_HOVER);
    p.arc(right - 24.0, mid + 5.0, 11.0, 180.0, 180.0 * fraction, 2.5, AMBER);
}

pub(super) fn goal_fraction(m: &Model) -> f32 {
    if m.goal_secs == 0 { 0.0 } else { (m.productive_secs as f32 / m.goal_secs as f32).clamp(0.0, 1.0) }
}

pub(super) fn picture(p: &mut Painter, thumb: &Arc<Thumb>, rect: Rect, radius: f32, cover: bool) {
    p.scene.shapes.push(Shape::Picture { thumb: thumb.clone(), rect, radius, cover });
}

pub(super) fn artwork(p: &mut Painter, media: &MediaInfo, rect: Rect, radius: f32) {
    if media.art.is_some() {
        p.scene.shapes.push(Shape::Art { rect, radius });
    } else {
        p.fill(rect, radius, SURFACE_HOVER);
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        p.dot(x - 2.0, y + 4.0, 2.5, LABEL2);
        p.line((x + 0.2, y + 4.0), (x + 0.2, y - 5.0), 1.4, LABEL2);
        p.line((x + 0.2, y - 5.0), (x + 4.5, y - 3.0), 1.4, LABEL2);
    }
}

/// Activity capsules to the right of the main body.
fn capsules(p: &mut Painter, m: &Model, v: &View, mut x: f32) -> Vec<Rect> {
    const SHOWN: usize = 3;
    let notch = m.notch();
    let (y, h) = if notch { (2.0, BAR_H - 4.0) } else { (0.0, BAR_H) };
    let mut out = Vec::new();
    let background = m.background();
    let mut capsule = |p: &mut Painter, label: &str, hit: Hit, icon: &dyn Fn(&mut Painter, f32, f32)| {
        let text = (p.measure)(label, Font::Strong).ceil().min(230.0);
        let rect = Rect::new(x, y, text + 42.0, h);
        p.body(rect, h / 2.0, false, background);
        if p.hovered(&hit) {
            p.fill(rect, h / 2.0, SURFACE);
        }
        icon(p, rect.x + 17.0, rect.y + h / 2.0);
        p.text(Rect::new(rect.x + 31.0, rect.y, text + 4.0, h), label, Font::Strong, Align::Left, LABEL);
        p.control(rect, h / 2.0, hit);
        out.push(rect);
        x += rect.w + 6.0;
    };

    // The timer gets its own capsule only when music has taken the bar.
    if let (Some(s), Some(_)) = (&m.session, m.bar_media()) {
        let progress = s.progress;
        let color = if s.paused { LABEL2 } else { AMBER };
        capsule(p, &clock(s.remaining_secs), Hit::FocusCapsule, &|p, cx, cy| {
            p.arc(cx, cy, 6.5, 0.0, 360.0, 2.4, SURFACE_HOVER);
            p.arc(cx, cy, 6.5, -90.0, 360.0 * progress.max(0.03), 2.4, color);
        });
    }

    let agents = m.agents();
    for a in agents.iter().take(SHOWN) {
        let hit = Hit::Agent(a.id.clone());
        let twin = !a.project.is_empty() && agents.iter().filter(|o| o.name == a.name).count() > 1;
        let label = if p.hovered(&hit) {
            format!("{} · {}", agent_title(a), a.detail)
        } else if twin {
            format!("{} · {}", short(&a.project, 14), a.label)
        } else {
            a.label.clone()
        };
        let spin = if m.reduce_motion { -90.0 } else { v.time * 300.0 % 360.0 };
        capsule(p, &label, hit, &|p, cx, cy| match a.state {
            AgentState::Working => {
                p.arc(cx, cy, 6.5, 0.0, 360.0, 2.4, SURFACE_HOVER);
                p.arc(cx, cy, 6.5, spin, if a.building { 250.0 } else { 110.0 }, 2.4, CYAN);
            }
            AgentState::Waiting => {
                p.arc(cx, cy, 6.5, 0.0, 360.0, 2.0, AMBER);
                p.dot(cx, cy, 2.8, AMBER);
            }
            AgentState::Done => {
                p.arc(cx, cy, 6.5, 0.0, 360.0, 2.0, MINT);
                p.line((cx - 3.0, cy + 0.2), (cx - 0.8, cy + 2.4), 1.6, MINT);
                p.line((cx - 0.8, cy + 2.4), (cx + 3.2, cy - 2.2), 1.6, MINT);
            }
        });
    }
    if agents.len() > SHOWN {
        let extra = &agents[SHOWN];
        capsule(p, &format!("+{}", agents.len() - SHOWN), Hit::Agent(extra.id.clone()), &|p, cx, cy| {
            p.dot(cx, cy, 3.0, CYAN);
        });
    }
    out
}

pub(super) fn agent_title(a: &AgentCapsule) -> String {
    if a.project.is_empty() { a.name.clone() } else { format!("{} · {}", a.name, a.project) }
}

pub(super) fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max - 1).collect::<String>())
    }
}

/// The longest session the arc can set, in minutes.
pub const DIAL_MINUTES: u32 = 180;

fn horizon_point(origin: (f32, f32), k: f32, t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let x = u * u * 28.0 + 2.0 * u * t * 160.0 + t * t * 292.0;
    let y = u * u * 76.0 + 2.0 * u * t * -22.0 + t * t * 76.0;
    (origin.0 + x * k, origin.1 + y * k)
}

const STEPS: usize = 96;

/// Points along the arc with the distance travelled to reach each.
fn arc_points(origin: (f32, f32), k: f32) -> [(f32, f32, f32); STEPS + 1] {
    let mut points = [(0.0f32, 0.0f32, 0.0f32); STEPS + 1];
    let mut length = 0.0;
    let mut last = horizon_point(origin, k, 0.0);
    for (i, slot) in points.iter_mut().enumerate() {
        let next = horizon_point(origin, k, i as f32 / STEPS as f32);
        length += ((next.0 - last.0).powi(2) + (next.1 - last.1).powi(2)).sqrt();
        *slot = (next.0, next.1, length);
        last = next;
    }
    points
}

/// How far along the arc a pointer at `x` is, from 0 to 1.
pub fn dial_fraction((origin, k): ((f32, f32), f32), x: f32) -> f32 {
    let points = arc_points(origin, k);
    let length = points[STEPS].2;
    if x <= points[0].0 {
        return 0.0;
    }
    points
        .windows(2)
        .find(|w| x <= w[1].0)
        .map_or(1.0, |w| {
            let t = if w[1].0 > w[0].0 { (x - w[0].0) / (w[1].0 - w[0].0) } else { 0.0 };
            (w[0].2 + (w[1].2 - w[0].2) * t) / length
        })
}

/// Whole minutes below ten, then steps of five.
pub fn dial_minutes(fraction: f32) -> u32 {
    let minutes = (fraction.clamp(0.0, 1.0) * DIAL_MINUTES as f32).round() as u32;
    if minutes < 10 { minutes.max(1) } else { (minutes + 2) / 5 * 5 }
}

/// Dots spaced by real arc length, so "half done" sits half way along the curve.
pub(super) fn horizon(p: &mut Painter, origin: (f32, f32), k: f32, fraction: f32, lit: bool, glow: f32) {
    let fraction = fraction * p.intro();
    let points = arc_points(origin, k);
    let length = points[STEPS].2;
    let at = |s: f32| {
        let i = points.iter().position(|q| q.2 >= s).unwrap_or(STEPS).max(1);
        let (a, b) = (points[i - 1], points[i]);
        let t = if b.2 > a.2 { (s - a.2) / (b.2 - a.2) } else { 0.0 };
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    };
    let mut s = 0.0;
    while s <= length {
        let (x, y) = at(s);
        let bright = lit && s <= fraction * length;
        p.dot(x, y, 1.1, Color(1.0, 0.96, 0.88, if bright { 0.95 } else { 0.28 }));
        s += 6.7;
    }
    let start = horizon_point(origin, k, 0.0);
    p.dot(start.0, start.1, 9.0, AMBER.alpha(0.18));
    p.dot(start.0, start.1, 3.0, LABEL);
    let (x, y) = at(fraction.clamp(0.0, 1.0) * length);
    let grabbed = if p.hovered(&Hit::Dial) { 1.25 } else { 1.0 };
    p.dot(x, y, 11.0 * grabbed + glow, AMBER.alpha(0.2));
    p.dot(x, y, 5.0 * grabbed, CREAM);
    p.dot(x, y, 3.0, OBSIDIAN);
    p.scene.dial = Some((origin, k));
}

/// Minutes the dial stands for, how full the arc is, and whether it is lit.
pub(super) fn dial_state(m: &Model, v: &View) -> (String, f32, bool) {
    match (&m.session, v.dial) {
        (_, Some(minutes)) => (clock(minutes * 60), minutes as f32 / DIAL_MINUTES as f32, true),
        (Some(s), None) => (clock(s.remaining_secs), s.progress, true),
        (None, None) => (clock(v.selected_minutes * 60), v.selected_minutes as f32 / DIAL_MINUTES as f32, true),
    }
}

/// The task name: shown with a pencil, or an input while it is being typed.
pub(super) fn task_row(p: &mut Painter, m: &Model, v: &View, row: Rect) {
    let centre = row.x + row.w / 2.0;
    let task = m.session.as_ref().map_or_else(|| m.settings.last_task.clone(), |s| s.task.clone());
    match &v.editing {
        Some((text, selected)) => {
            p.fill(row, 6.0, SURFACE_HOVER);
            p.scene.shapes.push(Shape::Stroke { rect: row, radius: 6.0, color: FOCUS_RING, width: 1.5 });
            let width = (p.measure)(text, Font::Label).min(row.w - 16.0);
            if *selected {
                p.fill(Rect::new(centre - width / 2.0, row.y + 3.0, width, 16.0), 2.0, FOCUS_RING.alpha(0.35));
            }
            p.text(Rect::new(row.x + 8.0, row.y, row.w - 16.0, row.h), text.clone(), Font::Label, Align::Center, LABEL);
            let caret = centre + width / 2.0 + 1.0;
            p.line((caret, row.y + 4.0), (caret, row.y + row.h - 4.0), 1.2, LABEL);
            p.scene.hits.push((row, Hit::Task));
        }
        None => {
            let width = (p.measure)(&task, Font::Label).min(row.w - 34.0);
            let hit = Rect::new(centre - width / 2.0 - 14.0, row.y, width + 34.0, row.h);
            if p.hovered(&Hit::Task) {
                p.fill(hit, 6.0, SURFACE);
            }
            p.text(Rect::new(centre - width / 2.0 - 8.0, row.y, width + 2.0, row.h), task, Font::Label, Align::Left, LABEL2);
            let x = centre + width / 2.0;
            p.line((x + 1.0, row.y + 15.0), (x + 8.0, row.y + 8.0), 1.8, LABEL2);
            p.control(hit, 6.0, Hit::Task);
        }
    }
}

/// Glyph, name and state of a quick toggle. `None` means Windows offers no such control.
pub(super) fn toggle_look(m: &Model, toggle: Toggle) -> (char, &'static str, Option<bool>) {
    let s = &m.system;
    match toggle {
        Toggle::Wifi => ('\u{E701}', "Wi-Fi", s.wifi),
        Toggle::Bluetooth => ('\u{E702}', "Bluetooth", s.bluetooth),
        Toggle::Sound => {
            let on = s.muted.map(|m| !m);
            (if on == Some(false) { '\u{E74F}' } else { '\u{E767}' }, "Sound", on)
        }
        Toggle::Mic => {
            let on = s.mic_muted.map(|m| !m);
            (if on == Some(false) { '\u{F781}' } else { '\u{E720}' }, "Microphone", on)
        }
        Toggle::Awake => ('\u{EC32}', "Keep awake", Some(s.keep_awake)),
    }
}

fn expanded(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let (left, right, centre) = (r.x, r.x + r.w, r.x + r.w / 2.0);
    const SIDE: f32 = cards::SIDE;
    let mut top = r.y + 18.0;

    if let Some(media) = m.media() {
        artwork(p, media, Rect::new(left + SIDE, top + 2.0, 44.0, 44.0), 12.0);
        let width = r.w - SIDE - 58.0 - 150.0;
        let text = left + SIDE + 58.0;
        p.text(Rect::new(text, top + 5.0, width, 19.0), media.title.clone(), Font::Strong, Align::Left, LABEL);
        p.text(Rect::new(text, top + 26.0, width, 17.0), media.artist.clone(), Font::Small, Align::Left, LABEL2);
        let y = top + 24.0;
        for (i, cmd) in [MediaCmd::Previous, MediaCmd::PlayPause, MediaCmd::Next].into_iter().enumerate() {
            let x = right - SIDE - 98.0 + i as f32 * 41.0;
            p.round_button(x, y, 16.0, Hit::Media(cmd));
            match cmd {
                MediaCmd::PlayPause if media.playing => p.pause(x, y, LABEL),
                MediaCmd::PlayPause => p.triangle(x, y, 11.0, 1.0, LABEL),
                MediaCmd::Previous => {
                    p.fill(Rect::new(x - 6.0, y - 4.5, 2.0, 9.0), 0.5, LABEL);
                    p.triangle(x + 1.0, y, 9.0, -1.0, LABEL);
                }
                MediaCmd::Next => {
                    p.triangle(x - 1.0, y, 9.0, 1.0, LABEL);
                    p.fill(Rect::new(x + 4.0, y - 4.5, 2.0, 9.0), 0.5, LABEL);
                }
            }
        }
        top += 60.0;
    }

    // Hovering a control names it where today's total usually sits.
    let today = cards::hint(m, v).unwrap_or_else(|| format!("{} today", format_duration_short(m.tracked_secs)));
    p.text(Rect::new(left + SIDE, top, 160.0, 18.0), today, Font::Small, Align::Left, LABEL2);
    cards::pencil(p, right - 32.0, top + 9.0, false);
    let goal = format!("{}% of {}", m.goal_pct, format_duration_short(m.goal_secs));
    let goal_width = (p.measure)(&goal, Font::Small);
    p.text(Rect::new(right - 50.0 - 120.0, top, 120.0, 18.0), goal, Font::Small, Align::Right, LABEL2);
    let ring_x = right - 60.0 - goal_width;
    p.arc(ring_x, top + 9.0, 5.5, 0.0, 360.0, 2.0, SURFACE_HOVER);
    p.arc(ring_x, top + 9.0, 5.5, -90.0, 360.0 * goal_fraction(m), 2.0, CREAM);

    // Horizon arc, timer and task
    let stage = top + 26.0;
    let session = m.session.as_ref();
    let (timer, fraction, lit) = dial_state(m, v);
    let breath = match session {
        Some(s) if !s.paused && !m.reduce_motion => 2.0 + 2.0 * (v.time * 2.4).sin(),
        _ => 0.0,
    };
    horizon(p, (centre - 160.0, stage), 1.0, fraction, lit, breath);
    p.control(Rect::new(centre - 146.0, stage + 16.0, 292.0, 64.0), 16.0, Hit::Dial);
    p.text(Rect::new(left, stage + 30.0, r.w, 52.0), timer, Font::Timer, Align::Center, LABEL);
    task_row(p, m, v, Rect::new(centre - 130.0, stage + 84.0, 260.0, 22.0));

    strip(p, m, v, centre, stage + 118.0);

    // Actions
    let y = r.y + r.h - 62.0;
    let cy = y + 20.0;
    p.round_button(left + SIDE + 20.0, cy, 20.0, Hit::Sound);
    for (i, level) in [2.0f32, 8.0, 14.0, 7.0, 2.0].into_iter().enumerate() {
        let x = left + SIDE + 12.0 + i as f32 * 4.0;
        p.fill(Rect::new(x - 0.9, cy - level / 2.0, 1.8, level), 0.9, LABEL);
    }
    if m.settings.ambient_noise != NoiseKind::Off {
        p.dot(left + SIDE + 33.0, cy - 13.0, 3.0, AMBER);
    }
    p.round_button(right - SIDE - 20.0, cy, 20.0, Hit::More);
    for i in -1..=1 {
        p.dot(right - SIDE - 20.0 + i as f32 * 5.5, cy, 1.8, LABEL);
    }
    let finish = session.is_some();
    let cta = Rect::new(left + SIDE + 52.0, y, r.w - SIDE * 2.0 - 104.0 - if finish { 50.0 } else { 0.0 }, 40.0);
    let (label, colors, playing) = match session {
        Some(s) if s.paused => ("Resume", (AMBER, ON_AMBER), false),
        Some(_) => ("Pause", (AMBER, ON_AMBER), true),
        None => ("Start focus", (CREAM, ON_CREAM), false),
    };
    p.chip(cta, "", Hit::Cta, Some(colors), LABEL);
    let width = (p.measure)(label, Font::Strong);
    let icon_x = centre_of(cta) - width / 2.0 - 8.0;
    if playing {
        p.pause(icon_x, cy, colors.1);
    } else {
        p.triangle(icon_x, cy, 10.0, 1.0, colors.1);
    }
    p.text(Rect::new(icon_x + 11.0, y, width + 4.0, 40.0), label, Font::Strong, Align::Left, colors.1);
    if finish {
        p.round_button(right - SIDE - 70.0, cy, 20.0, Hit::Finish);
        p.fill(Rect::new(right - SIDE - 75.0, cy - 5.0, 10.0, 10.0), 2.0, LABEL);
    }
}

pub(super) fn centre_of(r: Rect) -> f32 {
    r.x + r.w / 2.0
}

fn strip(p: &mut Painter, m: &Model, v: &View, centre: f32, y: f32) {
    let h = 30.0;
    match v.strip {
        Strip::None => {}
        Strip::Sound => {
            let mut x = centre - 172.0;
            for (kind, label) in [(NoiseKind::Off, "Off"), (NoiseKind::Brown, "Brown"), (NoiseKind::Pink, "Pink"), (NoiseKind::Rain, "Rain")] {
                let on = m.settings.ambient_noise == kind;
                p.choice(Rect::new(x, y, 54.0, h), label, Hit::Noise(kind), on);
                x += 60.0;
            }
            let track = Rect::new(x + 8.0, y, 90.0, h);
            let level = m.settings.ambient_volume.clamp(0.0, 1.0);
            p.fill(Rect::new(track.x, y + 13.0, track.w, 4.0), 2.0, SURFACE_HOVER);
            p.fill(Rect::new(track.x, y + 13.0, track.w * level, 4.0), 2.0, CREAM);
            p.dot(track.x + track.w * level, y + 15.0, 6.0, LABEL);
            p.control(track, 6.0, Hit::Volume);
        }
        Strip::More => {
            let mode = if m.notch() { "Use pill" } else { "Use notch" };
            let items = [("Today", Hit::Today, LABEL), ("Break", Hit::Break, LABEL), (mode, Hit::Mode, LABEL), ("Settings", Hit::Settings, LABEL), ("Quit", Hit::Quit, CORAL)];
            let mut x = centre - 167.0;
            for (label, hit, color) in items {
                let width = match hit {
                    Hit::Today => 56.0,
                    Hit::Break => 52.0,
                    Hit::Quit => 48.0,
                    _ => 76.0,
                };
                p.chip(Rect::new(x, y, width, h), label, hit, None, color);
                x += width + 7.0;
            }
        }
    }
}

fn nudge(p: &mut Painter, m: &Model, r: Rect) {
    let Some(n) = &m.nudge else { return };
    let right = r.x + r.w;
    p.dot(r.x + 22.0, r.y + 25.0, 4.0, CORAL);
    p.text(Rect::new(r.x + 32.0, r.y + 15.0, 140.0, 20.0), "Still working?", Font::Strong, Align::Left, LABEL);
    let drifted = if n.minutes_drifted >= 1 { format!("{} min", n.minutes_drifted) } else { format!("{} sec", n.secs_drifted) };
    let detail = format!("{drifted} on {}", n.app_or_domain);
    p.text(Rect::new(r.x + 18.0, r.y + 40.0, r.w - 236.0, 18.0), detail, Font::Small, Align::Left, LABEL2);
    let y = r.y + 22.0;
    p.chip(Rect::new(right - 116.0, y, 100.0, 32.0), "I’m working", Hit::NudgeYes, None, LABEL);
    p.chip(Rect::new(right - 208.0, y, 84.0, 32.0), "Back to it", Hit::NudgeBack, Some((CREAM, ON_CREAM)), LABEL);
}

fn complete(p: &mut Painter, m: &Model, r: Rect) {
    let Some(c) = &m.complete else { return };
    let title = if c.goal_hit { "Goal hit" } else if c.is_break { "Break complete" } else { "Session complete" };
    p.dot(r.x + 24.0, r.y + 26.0, 4.0, AMBER);
    p.text(Rect::new(r.x + 36.0, r.y + 15.0, r.w - 54.0, 22.0), title, Font::Strong, Align::Left, LABEL);
    let metrics = [
        (format!("{}%", c.on_task_pct), "on task"),
        (c.interruptions.to_string(), "interruptions"),
        (format!("{}m", c.focused_minutes), "focused"),
    ];
    let column = (r.w - 36.0) / 3.0;
    for (i, (value, label)) in metrics.into_iter().enumerate() {
        let x = r.x + 18.0 + column * i as f32;
        p.text(Rect::new(x, r.y + 46.0, column, 26.0), value, Font::Metric, Align::Center, LABEL);
        p.text(Rect::new(x, r.y + 72.0, column, 18.0), label, Font::Small, Align::Center, LABEL2);
    }
    let y = r.y + 104.0;
    let left = r.x + r.w / 2.0 - 162.0;
    p.chip(Rect::new(left, y, 106.0, 32.0), "Take a break", Hit::CompBreak, None, LABEL);
    p.chip(Rect::new(left + 114.0, y, 120.0, 32.0), "Another round", Hit::CompAgain, None, LABEL);
    p.chip(Rect::new(left + 242.0, y, 82.0, 32.0), "Done", Hit::CompDone, Some((CREAM, ON_CREAM)), LABEL);
}

fn alert_card(p: &mut Painter, v: &View, r: Rect) {
    let Some(a) = shown_alert(v) else { return };
    let color = match a.tint {
        Tint::Amber => AMBER,
        Tint::Mint => MINT,
        Tint::Coral => CORAL,
        Tint::Cyan => CYAN,
        Tint::Plain => LABEL,
    };
    let mid = r.y + r.h / 2.0;
    if a.small {
        let width = (p.measure)(&a.title, Font::Strong).ceil();
        let x = r.x + (r.w - width - 28.0) / 2.0;
        p.icon(x + 8.0, mid, a.glyph, Font::Icon, color);
        p.text(Rect::new(x + 26.0, r.y, width + 8.0, r.h), a.title.clone(), Font::Strong, Align::Left, LABEL);
        return;
    }
    let x = r.x + 38.0;
    p.dot(x, mid, 22.0, color.alpha(0.18));
    if let Some(level) = a.level {
        p.arc(x, mid, 20.5, -90.0, 360.0 * level.clamp(0.02, 1.0), 2.6, color);
    }
    p.icon(x, mid, a.glyph, Font::IconLarge, color);
    p.text(Rect::new(r.x + 72.0, mid - 21.0, r.w - 112.0, 21.0), a.title.clone(), Font::Title, Align::Left, LABEL);
    p.text(Rect::new(r.x + 72.0, mid + 2.0, r.w - 112.0, 18.0), a.detail.clone(), Font::Small, Align::Left, LABEL2);
    if a.open != Open::Nothing {
        p.icon(r.x + r.w - 24.0, mid, '\u{E76C}', Font::Icon, LABEL2);
        if p.hovered(&Hit::Alert) {
            p.fill(r, 22.0, Color(1.0, 1.0, 1.0, 0.05));
        }
    }
}

fn agent(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let Some(a) = focused_agent(m, v) else { return };
    let color = match a.state {
        AgentState::Working => CYAN,
        AgentState::Waiting => AMBER,
        AgentState::Done => MINT,
    };
    p.dot(r.x + 22.0, r.y + 25.0, 4.0, color);
    p.text(Rect::new(r.x + 32.0, r.y + 15.0, r.w - 150.0, 20.0), format!("{} · {}", agent_title(a), a.label), Font::Strong, Align::Left, LABEL);
    p.text(Rect::new(r.x + 18.0, r.y + 40.0, r.w - 136.0, 18.0), a.detail.clone(), Font::Small, Align::Left, LABEL2);
    p.chip(Rect::new(r.x + r.w - 100.0, r.y + 21.0, 84.0, 32.0), "Dismiss", Hit::AgentDismiss, None, LABEL);
}

#[cfg(test)]
pub mod sample {
    use chrono::TimeZone;

    use super::*;

    pub fn model() -> Model {
        Model {
            phase: IslandPhase::Compact,
            session: None,
            nudge: None,
            complete: None,
            agents: Vec::new(),
            media: None,
            settings: Settings::default(),
            reduce_motion: false,
            reduce_transparency: false,
            high_contrast: false,
            fullscreen: false,
            tracked_secs: 4800,
            productive_secs: 2700,
            goal_secs: 14400,
            goal_pct: 19,
            system: Arc::default(),
            clipboard: Arc::default(),
            shelf: Arc::default(),
            todos: Arc::default(),
            meeting: Arc::default(),
            reading: 0,
            weather: Arc::default(),
            events: Arc::default(),
            usage: Arc::default(),
            ai: Arc::default(),
            player: false,
            now: Local.with_ymd_and_hms(2026, 12, 25, 14, 15, 0).unwrap(),
        }
    }

    pub fn view(phase: IslandPhase) -> View {
        View {
            phase,
            strip: Strip::None,
            editing: None,
            selected_minutes: 50,
            agent: None,
            hover: None,
            pressed: None,
            keyboard: None,
            opened: 10.0,
            age: 10.0,
            query: None,
            note: String::new(),
            noting: false,
            time: 0.3,
            page: Page::Home,
            month: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            day: NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
            pinned: false,
            dial: None,
            copied: None,
            alert: None,
            answer: None,
            card: Card::Timer,
            slide: 0.0,
            sizing: None,
            tucked: false,
            ask: None,
            ask_step: 0,
            chosen: Vec::new(),
            more: 0,
            refused: false,
            draft: String::new(),
            typing: false,
            pages: PageState::default(),
            arranging: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(text: &str, _: Font) -> f32 {
        text.chars().count() as f32 * 7.0
    }

    fn check(scene: &Scene, size: (f32, f32, f32), what: &str) {
        let controls: Vec<_> = scene.hits.iter().filter(|(_, h)| *h != Hit::Surface).collect();
        for (i, (a, name)) in controls.iter().enumerate() {
            assert!(a.x >= -size.0 / 2.0 && a.x + a.w <= size.0 / 2.0 && a.y + a.h <= size.1, "{what} {name:?} {a:?}");
            for (b, other) in &controls[i + 1..] {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{what}: {name:?} overlaps {other:?}");
            }
        }
    }

    #[test]
    fn controls_stay_inside_the_body_and_do_not_overlap() {
        let mut m = sample::model();
        m.media = Some(MediaInfo { title: "Song".into(), artist: "Band".into(), playing: true, on_bar: true, position_secs: 0, duration_secs: 0, art: None, art_id: 0 });
        for strip in [Strip::None, Strip::Sound, Strip::More] {
            let mut v = sample::view(IslandPhase::Expanded);
            v.strip = strip;
            let size = body_size(&m, &v);
            check(&build(&m, &v, size, &measure), size, &format!("{strip:?}"));
        }
    }

    #[test]
    fn the_music_search_and_player_buttons_sit_apart() {
        let mut v = sample::view(IslandPhase::Expanded);
        v.card = Card::Music;
        for player in [false, true] {
            let mut m = sample::model();
            m.player = player;
            let size = body_size(&m, &v);
            let scene = build(&m, &v, size, &measure);
            check(&scene, size, "music");
            assert!(scene.hits.iter().any(|(_, h)| *h == Hit::MusicSearch));
            assert_eq!(scene.hits.iter().any(|(_, h)| *h == Hit::MusicClose), player);
        }
    }

    #[test]
    fn every_card_keeps_its_controls_apart() {
        for card in Card::ALL {
            for with_media in [false, true] {
                let mut m = menu::sample();
                if !with_media {
                    m.media = None;
                }
                let mut v = sample::view(IslandPhase::Expanded);
                v.card = card;
                // And with nothing set up or copied yet.
                for model in [&m, &sample::model()] {
                    let size = body_size(model, &v);
                    let mut scene = build(model, &v, size, &measure);
                    // Capsules sit beside the body, outside what this checks.
                    scene.hits.retain(|(r, _)| r.x < size.0 / 2.0);
                    check(&scene, size, card.title());
                }
            }
        }
    }

    #[test]
    fn the_ask_card_keeps_its_controls_apart_with_a_reply() {
        let mut m = menu::sample();
        m.media = None;
        m.settings.ai_command = "claude -p".into();
        m.ai = Arc::new(crate::assistant::Talk { asked: "tidy up".into(), reply: "done ".repeat(200), ..Default::default() });
        let mut v = sample::view(IslandPhase::Expanded);
        v.card = Card::Ask;
        for running in [false, true] {
            Arc::make_mut(&mut m.ai).running = running;
            let size = body_size(&m, &v);
            let mut scene = build(&m, &v, size, &measure);
            // Agent capsules sit beside the body, outside what this checks.
            scene.hits.retain(|(r, _)| r.x < size.0 / 2.0);
            assert!(scene.hits.iter().any(|(_, h)| *h == Hit::AiInput));
            assert!(scene.hits.iter().any(|(_, h)| *h == if running { Hit::AiStop } else { Hit::AiSend }));
            check(&scene, size, "ask with a reply");
        }
    }

    #[test]
    fn auto_hide_leaves_a_sliver_that_opens_the_island() {
        let m = sample::model();
        let mut v = sample::view(IslandPhase::Compact);
        v.tucked = true;
        let size = body_size(&m, &v);
        assert!(size.1 <= TUCKED_H);
        let scene = build(&m, &v, size, &measure);
        assert!(scene.hits.iter().any(|(r, h)| *h == Hit::Expand && r.h > size.1));
    }

    #[test]
    fn cards_go_round_and_keep_their_names() {
        let mut m = sample::model();
        assert_eq!(m.step_card(Card::Timer, -1), Card::Size);
        assert_eq!(m.step_card(Card::Size, 1), Card::Timer);
        assert_eq!(m.step_card(Card::Timer, 4), Card::Clock);
        // Only chosen cards are stepped through, and the home card is one of them.
        m.settings.cards = vec!["music".into(), "weather".into(), "nonsense".into(), "music".into()];
        assert_eq!(m.cards(), [Card::Music, Card::Weather]);
        assert_eq!(m.step_card(Card::Weather, 1), Card::Music);
        assert_eq!(m.step_card(Card::Timer, 1), Card::Music);
        assert_eq!(m.step_card(Card::Timer, -1), Card::Weather);
        assert_eq!(m.home_card(), Card::Music);
        for card in Card::ALL {
            assert_eq!(Card::from_key(card.key()), Some(card));
        }
        assert_eq!(Card::from_key("nothing"), None);
    }

    #[test]
    fn size_sliders_stay_in_range_and_name_the_shape_in_use() {
        for look in Look::ALL {
            assert_eq!(look.level(look.at(-1.0)), 0.0);
            assert_eq!(look.level(look.at(2.0)), 1.0);
        }
        assert_eq!(Look::Width.setting(Look::Width.at(1.0), false), ("pill_width".to_string(), 360.into()));
        assert_eq!(Look::Size.setting(1.0, true).0, "notch_scale");
        assert_eq!(Look::Size.text(1.25), "125%");
    }

    #[test]
    fn the_closed_bar_sums_up_the_home_card() {
        let texts = |m: &Model| {
            let v = sample::view(IslandPhase::Compact);
            let scene = build(m, &v, body_size(m, &v), &measure);
            scene.shapes.iter().filter_map(|s| match s {
                Shape::Text { text, .. } => Some(text.clone()),
                _ => None,
            }).collect::<Vec<_>>().join("|")
        };
        let mut m = menu::sample();
        m.media = None;
        m.agents.clear();
        m.settings.home_card = "weather".into();
        assert!(texts(&m).contains("24°"));
        // Copied text is counted, never shown.
        m.settings.home_card = "clipboard".into();
        assert!(texts(&m).contains("5 copied items") && !texts(&m).contains("cargo"));
        // Music and a running session still come first.
        m.media = menu::sample().media;
        assert!(texts(&m).contains("Midnight City"));
        // My card as the home card puts its clock and weather in the bar.
        m.media = None;
        m.settings.home_card = "mine".into();
        let bar = texts(&m);
        assert!(bar.contains("24°") && bar.contains("2:15") && bar.contains("Fri"), "{bar}");
        m.settings.my_card = vec!["music".into()];
        assert!(!texts(&m).contains("24°"));
        m.settings.home_card = "clipboard".into();
        m.media = menu::sample().media;
        // A stopped song gives the bar back, though the opened island still has it.
        let song = m.media.as_mut().unwrap();
        (song.playing, song.on_bar) = (false, false);
        assert!(!texts(&m).contains("Midnight City") && texts(&m).contains("5 copied items"));
        assert!(m.media().is_some());
        m.media = None;
        m.session = Some(ActiveSessionView {
            id: "s".into(), task: "t".into(), is_break: false, planned_secs: 1500, remaining_secs: 892,
            elapsed_secs: 608, progress: 0.4, paused: false, ends_at_label: String::new(), distractions: 0, on_task_pct: 100,
        });
        assert!(texts(&m).contains("14:52"));
    }

    #[test]
    fn every_menu_page_keeps_its_controls_apart() {
        let m = menu::sample();
        for (page, _, _) in menu::PAGES {
            for editing in [false, true] {
                for model in [&m, &sample::model()] {
                    let mut v = sample::view(IslandPhase::Full);
                    v.page = page;
                    v.pages.editing = editing;
                    let size = body_size(model, &v);
                    check(&build(model, &v, size, &measure), size, &format!("{page:?}"));
                }
            }
        }
    }

    #[test]
    fn dragging_the_sun_maps_to_minutes() {
        let m = sample::model();
        let v = sample::view(IslandPhase::Expanded);
        let scene = build(&m, &v, body_size(&m, &v), &measure);
        let dial = scene.dial.unwrap();
        // The arc is centred in what is left of the dots.
        let middle = -cards::RAIL / 2.0;
        assert_eq!(dial_minutes(dial_fraction(dial, -500.0)), 1);
        assert_eq!(dial_minutes(dial_fraction(dial, 500.0)), DIAL_MINUTES);
        assert_eq!(dial_minutes(dial_fraction(dial, middle)), 90);
        let mut last = 0;
        for x in -132..=132 {
            let minutes = dial_minutes(dial_fraction(dial, x as f32));
            assert!(minutes >= last && (minutes < 10 || minutes % 5 == 0));
            last = minutes;
        }
    }

    #[test]
    fn capsules_sit_beside_the_bar_one_per_session() {
        let mut m = sample::model();
        let session = |id: &str, project: &str| AgentCapsule {
            id: id.into(), name: "Claude".into(), project: project.into(), state: AgentState::Working,
            building: true, label: "Building".into(), detail: "cargo build".into(), since: 0,
        };
        m.agents = vec![session("claude/a", "alpha"), session("claude/b", "beta")];
        let v = sample::view(IslandPhase::Compact);
        let scene = build(&m, &v, body_size(&m, &v), &measure);
        let capsules: Vec<_> = scene.hits.iter().filter(|(_, h)| matches!(h, Hit::Agent(_))).collect();
        assert_eq!(capsules.len(), 2);
        assert!(capsules[0].0.x > 98.0);
        assert!(scene.bounds.x + scene.bounds.w >= capsules[1].0.x + capsules[1].0.w);
        let texts: Vec<_> = scene.shapes.iter().filter_map(|s| match s {
            Shape::Text { text, .. } => Some(text.as_str()),
            _ => None,
        }).collect();
        assert!(texts.contains(&"alpha · Building") && texts.contains(&"beta · Building"));
    }
}
