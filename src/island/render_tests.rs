//! Draws the island states off screen. Set DAYGLASS_RENDER_DIR to also write PNG files.

use std::sync::Arc;

use crate::alerts;
use super::scene::Card;
use crate::usage::{Tokens, Usage, UsageWindow};
use super::render::Renderer;
use super::scene::{Page, Strip, body_size, build, sample};
use crate::agents::AgentCapsule;
use crate::media::MediaInfo;
use crate::model::{ActiveSessionView, AgentState, CompleteView, IslandMode, IslandPhase, NudgeView, SiteRuleAction};

fn crc(bytes: &[u8]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// An uncompressed RGBA PNG.
fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in rgba.chunks(width as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(0xffff).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        z.extend_from_slice(&(block.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        z.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc(&body).to_be_bytes());
    };
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

fn agent(name: &str, state: AgentState, label: &str, detail: &str) -> AgentCapsule {
    AgentCapsule {
        id: name.to_ascii_lowercase(), name: name.into(), project: String::new(), state,
        building: label == "Building", label: label.into(), detail: detail.into(), since: 0,
    }
}

/// A stand-in picture: bands of colour.
fn swatches(width: u32, height: u32) -> crate::picture::Thumb {
    let colours = [[91u8, 138, 255, 255], [172, 216, 90, 255], [123, 123, 255, 255], [240, 240, 244, 255]];
    let pixels = (0..height)
        .flat_map(|y| (0..width).flat_map(move |x| colours[(((x + y) * 6 / (width + height)) % 4) as usize]))
        .collect();
    crate::picture::Thumb::new(width, height, pixels)
}

#[test]
fn every_state_draws() {
    let mut renderer = Renderer::new().expect("Direct2D");
    let dir = std::env::var("DAYGLASS_RENDER_DIR").ok();

    let art: Vec<u8> = (0..64u32 * 64)
        .flat_map(|i| {
            let (x, y) = (i % 64, i / 64);
            [(x * 4) as u8, (y * 3) as u8, 160, 255]
        })
        .collect();
    let art = Arc::new(png(64, 64, &art));
    renderer.set_art(1, Some(&art));
    let song = MediaInfo { title: "Midnight City — a long title that trims".into(), artist: "M83".into(), playing: true, on_bar: true, position_secs: 74, duration_secs: 243, art: Some(art), art_id: 1 };
    let session = ActiveSessionView {
        id: "s".into(), task: "Ship the native island".into(), is_break: false, planned_secs: 1500, remaining_secs: 892,
        elapsed_secs: 608, progress: 0.405, paused: false, ends_at_label: "4:10 PM".into(), distractions: 1, on_task_pct: 96,
    };
    let agents = vec![
        agent("Claude", AgentState::Working, "Building", "cargo build"),
        agent("Antigravity", AgentState::Waiting, "Needs you", "Waiting for your input"),
        agent("Codex", AgentState::Done, "Done", "npm build ended"),
    ];

    type Setup = fn(&mut super::Model, &mut super::scene::View);
    let states: [(&str, IslandPhase, Setup); 70] = [
        ("semi_clock", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Clock;
        }),
        ("semi_size", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Size;
        }),
        ("ask_command", IslandPhase::Compact, |m, v| {
            (m.media, v.more) = (None, 1);
            v.ask = Some(super::ask::tests::command("cargo build --release && copy target\\release\\sundive.exe dist\\"));
        }),
        ("ask_too_long", IslandPhase::Compact, |m, v| {
            m.media = None;
            v.ask = Some(super::ask::tests::command(&"git push --force origin main && echo done\n".repeat(14)));
            v.refused = true;
        }),
        ("ask_question", IslandPhase::Compact, |m, v| {
            m.media = None;
            v.ask = Some(super::ask::tests::question(true));
            v.chosen = vec![1];
        }),
        ("semi_ask", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            m.settings.ai_command = "claude -p".into();
            m.ai = Arc::new(crate::assistant::Talk {
                running: false, asked: "What did I spend the morning on?".into(),
                reply: "Mostly the island: about two hours in the editor, then half an hour of docs. You drifted to video twice, for six minutes in all.".into(),
                failed: false,
                ..Default::default()
            });
            v.card = Card::Ask;
        }),
        ("semi_ask_typing", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            m.settings.ai_command = "claude -p".into();
            (v.draft, v.typing) = ("Start a 45 minute session for the release".into(), true);
            v.card = Card::Ask;
        }),
        ("semi_ask_off", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Ask;
        }),
        ("semi_pilot_both", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            m.settings.ai_command = "claude -p".into();
            (m.settings.pilot_url, m.settings.pilot_model) = ("https://api.anthropic.com/v1".into(), "claude-sonnet-5-6".into());
            v.card = Card::Ask;
        }),
        ("semi_pilot_running", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            (m.settings.pilot_url, m.settings.pilot_model) = ("https://api.anthropic.com/v1".into(), "claude-sonnet-5-6".into());
            m.ai = Arc::new(crate::assistant::Talk {
                running: true,
                asked: "Put the release notes into a new Notepad file".into(),
                reply: "Opening Notepad\nPressing win\nTyping \"notepad\"\nPressing return\nLooking and thinking…".into(),
                failed: false,
                ..Default::default()
            });
            v.card = Card::Ask;
        }),
        ("semi_pilot_listening", IslandPhase::Expanded, |m, v| {
            m.media = None;
            m.settings.pilot_url = "cli:claude".into();
            m.ai = Arc::new(crate::assistant::Talk {
                running: true,
                mic: crate::assistant::Mic::Listening,
                level: 62,
                asked: "Listening… say the task".into(),
                ..Default::default()
            });
            v.card = Card::Ask;
        }),
        ("voice_bar", IslandPhase::Compact, |m, _| {
            m.ai = Arc::new(crate::assistant::Talk {
                mic: crate::assistant::Mic::Listening,
                level: 70,
                again: true,
                ..Default::default()
            });
        }),
        ("voice_bar_writing", IslandPhase::Compact, |m, _| {
            m.media = None;
            m.ai = Arc::new(crate::assistant::Talk { mic: crate::assistant::Mic::Writing, ..Default::default() });
        }),
        ("ask_pilot", IslandPhase::Compact, |m, v| {
            m.media = None;
            let mut ask = Arc::into_inner(super::ask::tests::command("Sends the email to Sam\nClicking")).unwrap();
            ask.request.agent = crate::pilot::NAME.into();
            (ask.request.session, ask.request.project) = (crate::pilot::SESSION.into(), String::new());
            if let crate::approvals::Kind::Permission { title, .. } = &mut ask.request.kind {
                *title = "Let the AI do this?".into();
            }
            v.ask = Some(Arc::new(ask));
        }),
        ("tucked", IslandPhase::Compact, |m, v| {
            (m.media, m.session) = (None, None);
            v.tucked = true;
        }),
        ("bar_clock", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "clock".into();
        }),
        ("bar_controls", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "controls".into();
        }),
        ("bar_calendar", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "calendar".into();
        }),
        ("bar_weather", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "weather".into();
        }),
        ("bar_system", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "system".into();
        }),
        ("bar_clipboard", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "clipboard".into();
        }),
        ("bar_agents", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            (m.media, m.session) = (None, None);
            m.agents.clear();
            m.settings.home_card = "agents".into();
        }),
        ("semi_timer", IslandPhase::Expanded, |m, _| {
            m.media = None;
            m.session = None;
            m.settings.home_card = "timer".into();
        }),
        ("semi_controls", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Controls;
            v.hover = Some(super::scene::Hit::Toggle(super::scene::Toggle::Wifi));
        }),
        ("semi_calendar", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Calendar;
        }),
        ("semi_clipboard", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Clipboard;
        }),
        ("semi_music_search", IslandPhase::Expanded, |m, v| {
            m.media = None;
            m.player = true;
            v.card = super::scene::Card::Music;
            v.query = Some("Midnight City".into());
        }),
        ("semi_music", IslandPhase::Expanded, |m, v| {
            let art = m.media.take().and_then(|a| a.art);
            *m = super::menu::sample();
            if let Some(media) = &mut m.media {
                (media.art, media.art_id) = (art, 1);
            }
            v.card = Card::Music;
        }),
        ("semi_weather", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            m.settings.home_card = "weather".into();
            v.card = Card::Weather;
        }),
        ("semi_system", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::System;
        }),
        ("semi_agents", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            v.card = Card::Agents;
        }),
        ("semi_mine", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            v.card = Card::Mine;
        }),
        ("semi_mine_more", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            m.settings.my_card = ["today", "clipboard", "focus", "system", "files"].map(String::from).to_vec();
            v.card = Card::Mine;
        }),
        ("semi_mine_empty", IslandPhase::Expanded, |m, v| {
            m.settings.my_card.clear();
            v.card = Card::Mine;
        }),
        ("semi_arrange_mine", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            v.card = Card::Mine;
            v.arranging = Some(true);
        }),
        ("semi_arrange_cards", IslandPhase::Expanded, |m, v| {
            *m = super::menu::sample();
            m.media = None;
            m.settings.cards = ["timer", "mine", "music", "weather", "controls", "agents"].map(String::from).to_vec();
            v.card = Card::Mine;
            v.arranging = Some(false);
        }),
        ("compact_mine", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            m.media = None;
            m.agents.clear();
            m.settings.home_card = "mine".into();
        }),
        ("compact_mine_art", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            m.media = None;
            m.agents.clear();
            m.shelf = Default::default();
            m.settings.home_card = "mine".into();
            m.settings.bar_art = "cat".into();
        }),
        ("compact_crab", IslandPhase::Compact, |m, _| {
            *m = super::menu::sample();
            m.media = None;
            m.agents.clear();
            m.settings.home_card = "mine".into();
            m.settings.bar_art = "crab".into();
        }),
        ("card_usage", IslandPhase::Compact, |_, v| {
            let w = UsageWindow { label: "5-hour".into(), percent: 82, resets_at: None };
            v.alert = alerts::usage_crossing("Claude", None, &w).map(Arc::new);
        }),
        ("card_charging", IslandPhase::Compact, |_, v| {
            let mut power = alerts::Power::default();
            power.read(63, false, true, true);
            v.alert = power.read(63, true, true, true).map(Arc::new);
        }),
        ("card_full", IslandPhase::Compact, |m, v| {
            m.settings.island_mode = IslandMode::Pill;
            let mut power = alerts::Power::default();
            power.read(99, true, true, true);
            v.alert = power.read(100, true, true, true).map(Arc::new);
        }),
        ("card_caps", IslandPhase::Compact, |_, v| v.alert = Some(Arc::new(alerts::caps_lock(true)))),
        ("card_notice", IslandPhase::Compact, |m, v| {
            m.settings.liquid_glass = true;
            v.alert = Some(Arc::new(alerts::notification("Mail", "mail", "Sam sent you the launch notes", "Can you look before the review at three?")));
        }),
        ("glass_expanded", IslandPhase::Expanded, |m, _| {
            m.media = None;
            m.settings.liquid_glass = true;
        }),
        ("glass_usage", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            m.settings.liquid_glass = true;
            let w = |label: &str, percent| UsageWindow { label: label.into(), percent, resets_at: Some(m.now.timestamp() + 3600) };
            m.usage = Arc::new(Usage {
                limits: vec![("Claude".into(), vec![w("5-hour", 82), w("Weekly", 41)])],
                tokens: Some(Tokens { input: 1_240_000, output: 88_000, cached: 9_600_000 }),
            });
            v.page = Page::Agents;
        }),
        ("compact", IslandPhase::Compact, |m, _| m.media = None),
        ("live", IslandPhase::Compact, |_, _| {}),
        ("live_pill", IslandPhase::Compact, |m, v| {
            m.settings.island_mode = IslandMode::Pill;
            m.settings.pill_width = 240;
            m.settings.pill_opacity = 0.6;
            v.hover = Some(super::scene::Hit::Agent("claude".into()));
        }),
        ("expanded", IslandPhase::Expanded, |m, _| m.media = None),
        ("expanded_music", IslandPhase::Expanded, |_, v| v.strip = Strip::Sound),
        ("expanded_idle", IslandPhase::Expanded, |m, v| {
            m.media = None;
            m.session = None;
            v.strip = Strip::More;
        }),
        ("task_edit", IslandPhase::Expanded, |m, v| {
            m.media = None;
            m.session = None;
            v.editing = Some(("Write release notes".into(), true));
            v.keyboard = Some(super::scene::Hit::Cta);
        }),
        ("nudge", IslandPhase::Nudge, |_, _| {}),
        ("complete", IslandPhase::Complete, |_, _| {}),
        ("agent", IslandPhase::Agent, |_, v| v.agent = Some("claude".into())),
        ("menu_home", IslandPhase::Full, |m, _| *m = super::menu::sample()),
        ("menu_timer", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::Timer;
        }),
        ("menu_music", IslandPhase::Full, |m, v| {
            let art = m.media.take().and_then(|a| a.art);
            *m = super::menu::sample();
            if let Some(media) = &mut m.media {
                (media.art, media.art_id) = (art, 1);
            }
            v.page = Page::Music;
        }),
        ("menu_calendar", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::Calendar;
        }),
        ("menu_clipboard", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::Clipboard;
            v.copied = m.clipboard.first().map(|item| item.id);
        }),
        ("menu_clipboard_more", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::Clipboard;
            let mut items = m.clipboard.as_ref().clone();
            let shot = crate::clipboard::Picture::sample(640, 360, swatches(320, 180));
            items.insert(0, crate::clipboard::Item::new(crate::clipboard::Content::Picture(shot), m.now.timestamp()));
            items[3].pinned = true;
            m.clipboard = std::sync::Arc::new(items);
            // Past the first three, to the colour and code cards.
            v.pages.clip_scroll = 3;
        }),
        ("menu_files", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::Files;
            let mut shelf = m.shelf.as_ref().clone();
            shelf[0].thumb = Some(std::sync::Arc::new(swatches(110, 150)));
            shelf[2].thumb = Some(std::sync::Arc::new(swatches(160, 100)));
            m.shelf = std::sync::Arc::new(shelf);
        }),
        ("menu_files_empty", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            m.shelf = Default::default();
            v.page = Page::Files;
        }),
        ("menu_pointer", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            m.settings.pointer_on = true;
            v.page = Page::Pointer;
            let config = crate::cursor::config(&m.settings);
            use crate::cursor::Shape::{Arrow, Hand, Move, SizeWe, Text};
            let drawn = [Arrow, Hand, Text, Move, SizeWe].map(|s| std::sync::Arc::new(crate::cursor::preview(config, s, 112)));
            v.pages.pointers = std::sync::Arc::new(drawn.to_vec());
        }),
        ("menu_home_edit", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            m.settings.home_widgets = ["music", "weather", "clock", "controls", "files"].map(String::from).to_vec();
            v.pages.editing = true;
        }),
        ("menu_home_more", IslandPhase::Full, |m, _| {
            *m = super::menu::sample();
            m.settings.home_widgets = ["agents", "today", "clock", "controls", "files", "focus"].map(String::from).to_vec();
        }),
        ("menu_agents", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::Agents;
        }),
        ("menu_system", IslandPhase::Full, |m, v| {
            *m = super::menu::sample();
            v.page = Page::System;
        }),
        ("menu_empty", IslandPhase::Full, |m, _| {
            *m = super::scene::sample::model();
        }),
    ];

    for (name, phase, setup) in states {
        let mut m = sample::model();
        m.media = Some(song.clone());
        m.session = Some(session.clone());
        m.agents = agents.clone();
        m.nudge = Some(NudgeView { app_or_domain: "youtube.com".into(), minutes_drifted: 2, secs_drifted: 130, action: SiteRuleAction::Remind });
        m.complete = Some(CompleteView { task: "x".into(), is_break: false, focused_minutes: 25, on_task_pct: 92, interruptions: 1, streak_days: 3, goal_hit: false });
        m.system = super::menu::sample().system;
        let mut v = sample::view(phase);
        setup(&mut m, &mut v);
        let size = body_size(&m, &v);
        let scene = build(&m, &v, size, &|t, f| renderer.text_width(t, f));
        let scale = 2.0;
        let width = (scene.bounds.w * scale).ceil() as i32;
        let height = (scene.bounds.h * scale).ceil() as i32;
        let bgra = renderer.pixels(&scene, scene.bounds.x, scale, width, height).expect(name);

        let pixel = |x: f32, y: f32| {
            let (px, py) = (((x - scene.bounds.x) * scale) as usize, (y * scale) as usize);
            bgra[(py * width as usize + px) * 4 + 3]
        };
        // The body is painted, and the far bottom corner lets clicks through.
        assert!(pixel(0.0, 6.0) > 0, "{name}: empty body");
        // A hidden bar keeps a barely-there strip below itself to catch the pointer.
        let faint = if v.tucked { 2 } else { 0 };
        assert!(pixel(-size.0 / 2.0 + 0.5, size.1 + 1.5) <= faint, "{name}: paint below the body");

        if let Some(dir) = &dir {
            // Over a mid blue, so transparency shows.
            let rgba: Vec<u8> = bgra
                .chunks(4)
                .flat_map(|p| {
                    let over = |c: u8, back: u32| (u32::from(c) + back * (255 - u32::from(p[3])) / 255).min(255) as u8;
                    [over(p[2], 70), over(p[1], 105), over(p[0], 150), 255]
                })
                .collect();
            std::fs::write(format!("{dir}/{name}.png"), png(width as u32, height as u32, &rgba)).unwrap();
        }
    }
}

/// Shows the glass over stripes for a few seconds, so a screen capture can confirm the blur.
#[test]
#[ignore]
fn probe_glass() {
    use windows::Win32::Foundation::{POINT, SIZE};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

    use super::scene::{Color, Rect, Scene, Shape};
    use super::win;

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut renderer = Renderer::new().unwrap();
    let stripes = Scene {
        shapes: (0..40)
            .map(|i| Shape::Fill { rect: Rect::new(i as f32 * 10.0, 0.0, 10.0, 140.0), radius: 0.0, color: if i % 2 == 0 { Color(1.0, 1.0, 1.0, 1.0) } else { Color(0.9, 0.2, 0.2, 1.0) } })
            .collect(),
        ..Scene::default()
    };
    let body = Rect::new(0.0, 0.0, 300.0, 90.0);
    let glass = Scene {
        shapes: vec![
            Shape::Fill { rect: body, radius: 24.0, color: Color(0.02, 0.02, 0.03, 0.56) },
            Shape::Glass { rect: body, radius: 24.0, notch: false },
        ],
        ..Scene::default()
    };
    let behind = win::create_window().unwrap();
    let front = win::create_window().unwrap();
    renderer.present(behind, &stripes, 0.0, 1.0, POINT { x: 100, y: 100 }, SIZE { cx: 400, cy: 140 }).unwrap();
    win::show(behind, true);
    renderer.present(front, &glass, 0.0, 1.0, POINT { x: 150, y: 120 }, SIZE { cx: 300, cy: 90 }).unwrap();
    win::show(front, true);
    let backdrop = win::create_backdrop().unwrap();
    win::place_backdrop(backdrop, front, (150, 120), (300, 90), 24.0, 1.25, false);
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(7) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    for hwnd in [front, backdrop, behind] {
        win::destroy(hwnd);
    }
}
