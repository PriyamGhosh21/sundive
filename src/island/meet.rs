//! Meeting mode as it is drawn: on its card, on its page and in the closed bar.

use super::clips::pager;
use super::scene::{
    Align, CORAL, CREAM, CYAN, Font, Hit, LABEL, LABEL2, Model, ON_CREAM, Page, Painter, Rect, View, centre_of,
};
use crate::approvals::wrap as broken;
use crate::meeting::{Answer, Notes, Stage};

const LINE: f32 = 19.0;
const PRIVACY: &str = "Hidden from screen sharing. Tell the others you are recording.";

/// "4:07", or "1:04:07".
pub(super) fn elapsed(m: &Model) -> String {
    let secs = (m.now.timestamp() - m.meeting.began).max(0);
    let (h, min, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{min:02}:{s:02}") } else { format!("{min}:{s:02}") }
}

/// `text` broken into lines no wider than `width`.
fn wrap(p: &Painter, text: &str, font: Font, width: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if !line.is_empty() && (p.measure)(&longer, font) > width {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        } else {
            line = longer;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Centred lines from `y` down, `most` of them.
fn centred(p: &mut Painter, area: Rect, y: f32, text: &str, color: super::scene::Color, most: usize) {
    for (i, line) in wrap(p, text, Font::Small, area.w - 20.0).into_iter().take(most).enumerate() {
        p.text(Rect::new(area.x, y + i as f32 * 17.0, area.w, 17.0), line, Font::Small, Align::Center, color);
    }
}

/// The card that drops from the island with an answer.
pub(super) const ANSWER_WIDTH: f32 = 480.0;

/// The question and answer as the lines they are drawn on. Counted in letters, as the card's
/// height is needed before anything can be measured.
fn answer_lines(a: &Answer) -> (Vec<String>, Vec<String>) {
    let mut question = broken(&a.question, 66);
    question.truncate(2);
    let mut answer = broken(&a.answer, 68);
    if answer.len() > 8 {
        answer.truncate(8);
        answer[7].push('…');
    }
    (question, answer)
}

pub(super) fn answer_height(a: &Answer) -> f32 {
    let (question, answer) = answer_lines(a);
    52.0 + question.len() as f32 * 19.0 + 8.0 + answer.len() as f32 * 20.0 + 16.0
}

pub(super) fn answer_card(p: &mut Painter, m: &Model, v: &View, r: Rect) {
    let Some(a) = &v.answer else { return };
    let right = r.x + r.w;
    status(p, m, r.x + 26.0, r.y + 26.0);
    p.chip(Rect::new(right - 162.0, r.y + 13.0, 108.0, 26.0), "All answers", Hit::Menu(Page::Meeting), None, LABEL);
    p.icon_button(right - 32.0, r.y + 26.0, 13.0, Hit::AnswerClose, '\u{E711}', false, LABEL2);
    let (question, answer) = answer_lines(a);
    let mut y = r.y + 50.0;
    for line in question {
        p.text(Rect::new(r.x + 24.0, y, r.w - 44.0, 18.0), line, Font::Strong, Align::Left, CYAN);
        y += 19.0;
    }
    y += 8.0;
    for line in answer {
        p.text(Rect::new(r.x + 24.0, y, r.w - 44.0, 19.0), line, Font::Label, Align::Left, LABEL);
        y += 20.0;
    }
}

/// The dot and words saying a meeting is being recorded, with its middle at `y`.
fn status(p: &mut Painter, m: &Model, x: f32, y: f32) {
    let (color, word) = if m.meeting.thinking { (CYAN, "Answering…") } else { (CORAL, "Meeting") };
    p.dot(x, y, 4.5, color);
    p.text(Rect::new(x + 12.0, y - 9.0, 180.0, 18.0), format!("{word} {}", elapsed(m)), Font::Strong, Align::Left, LABEL2);
}

fn switch(p: &mut Painter, m: &Model, at: Rect) {
    let on = m.settings.meeting_answers;
    let label = if on { "✓ Answer questions" } else { "Answer questions" };
    p.choice(at, label, Hit::MeetingAnswers, on);
}

/// Before the first meeting, and while one is being recorded or written up.
fn live(p: &mut Painter, m: &Model, area: Rect) {
    let cx = centre_of(area);
    let line = |y: f32, h: f32| Rect::new(area.x, area.y + y, area.w, h);
    match m.meeting.stage {
        Stage::Idle => {
            p.icon(cx, area.y + 24.0, '\u{E716}', Font::IconLarge, LABEL2);
            p.text(line(50.0, 20.0), "Record a meeting and get its notes", Font::Label, Align::Center, LABEL);
            p.chip(Rect::new(cx - 175.0, area.y + 88.0, 170.0, 38.0), "Start meeting", Hit::MeetingStart, Some((CREAM, ON_CREAM)), LABEL);
            switch(p, m, Rect::new(cx + 5.0, area.y + 88.0, 170.0, 38.0));
            centred(p, area, area.y + 146.0, PRIVACY, LABEL2, 2);
        }
        Stage::Recording if !m.meeting.answers.is_empty() => latest(p, m, area),
        Stage::Recording => {
            p.text(line(0.0, 40.0), elapsed(m), Font::Timer, Align::Center, LABEL);
            let (color, word) = if m.meeting.thinking { (CYAN, "Answering…") } else { (CORAL, "Recording") };
            p.dot(cx - 36.0, area.y + 58.0, 4.0, color);
            p.text(Rect::new(cx - 26.0, area.y + 49.0, 90.0, 18.0), word, Font::Small, Align::Left, color);
            let heard = if m.meeting.heard.is_empty() { "The words appear here as they are written down" } else { &m.meeting.heard };
            let heard = heard.to_string();
            centred(p, area, area.y + 86.0, &heard, LABEL2, 2);
            p.chip(Rect::new(cx - 175.0, area.y + 140.0, 170.0, 38.0), "Stop and summarise", Hit::MeetingStop, None, CORAL);
            switch(p, m, Rect::new(cx + 5.0, area.y + 140.0, 170.0, 38.0));
        }
        Stage::Writing | Stage::Summarising => {
            p.icon(cx, area.y + 44.0, '\u{E70B}', Font::IconLarge, CYAN);
            let word = if m.meeting.stage == Stage::Writing { "Writing it down…" } else { "Summarising…" };
            p.text(line(76.0, 20.0), word, Font::Strong, Align::Center, LABEL);
            centred(p, area, area.y + 110.0, "You can close the island; you are told when the notes are ready.", LABEL2, 2);
        }
    }
    if !m.meeting.problem.is_empty() {
        centred(p, area, area.y + 184.0, &m.meeting.problem.clone(), CORAL, 2);
    }
}

/// The newest answer on the card, while its meeting is being recorded.
fn latest(p: &mut Painter, m: &Model, area: Rect) {
    let right = area.x + area.w;
    status(p, m, area.x + 6.0, area.y + 15.0);
    p.chip(Rect::new(right - 70.0, area.y + 1.0, 70.0, 28.0), "Stop", Hit::MeetingStop, None, CORAL);
    switch(p, m, Rect::new(right - 244.0, area.y + 1.0, 166.0, 28.0));
    let Some(a) = m.meeting.answers.last() else { return };
    let mut y = area.y + 40.0;
    for line in wrap(p, &a.question, Font::Strong, area.w).into_iter().take(2) {
        p.text(Rect::new(area.x, y, area.w, 18.0), line, Font::Strong, Align::Left, CYAN);
        y += 19.0;
    }
    y += 6.0;
    let room = ((area.y + 204.0 - y) / 19.0) as usize;
    for line in wrap(p, &a.answer, Font::Label, area.w).into_iter().take(room) {
        p.text(Rect::new(area.x, y, area.w, 18.0), line, Font::Label, Align::Left, LABEL);
        y += 19.0;
    }
}

/// How tall the card's content is.
pub(super) const HEIGHT: f32 = 200.0;

pub(super) fn card(p: &mut Painter, m: &Model, area: Rect) {
    match &m.meeting.notes {
        Some(notes) if m.meeting.stage == Stage::Idle && m.meeting.problem.is_empty() => {
            p.text(Rect::new(area.x, area.y + 2.0, area.w, 20.0), notes.title.clone(), Font::Strong, Align::Left, LABEL);
            let mut y = area.y + 36.0;
            for text in &notes.summary {
                for line in wrap(p, text, Font::Small, area.w) {
                    if y > area.y + 130.0 {
                        break;
                    }
                    p.text(Rect::new(area.x, y, area.w, 17.0), line, Font::Small, Align::Left, LABEL2);
                    y += 20.0;
                }
            }
            let half = (area.w - 10.0) / 2.0;
            let row = area.y + 160.0;
            p.chip(Rect::new(area.x, row, half, 38.0), "Read the notes", Hit::Menu(Page::Meeting), None, LABEL);
            p.chip(Rect::new(area.x + half + 10.0, row, half, 38.0), "New meeting", Hit::MeetingStart, Some((CREAM, ON_CREAM)), LABEL);
        }
        _ => live(p, m, area),
    }
}

/// The notes as lines to be scrolled through: a heading is marked.
fn lines(p: &Painter, notes: &Notes, width: f32) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let sections = [
        ("Summary", &notes.summary),
        ("Key findings", &notes.findings),
        ("Decisions", &notes.decisions),
        ("Action items", &notes.actions),
    ];
    for (heading, items) in sections {
        if items.is_empty() {
            continue;
        }
        out.push((true, heading.to_string()));
        for item in items {
            for (i, line) in wrap(p, item, Font::Label, width - 20.0).into_iter().enumerate() {
                out.push((false, format!("{}{line}", if i == 0 { "•  " } else { "    " })));
            }
        }
    }
    out
}

/// The questions and answers of the meeting being recorded, the newest first.
fn answers(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    let right = area.x + area.w;
    status(p, m, area.x + 8.0, area.y + 14.0);
    p.chip(Rect::new(right - 170.0, area.y, 170.0, 28.0), "Stop and summarise", Hit::MeetingStop, None, CORAL);
    switch(p, m, Rect::new(right - 348.0, area.y, 170.0, 28.0));
    let top = area.y + 40.0;
    let note = if m.meeting.problem.is_empty() { None } else { Some(m.meeting.problem.clone()) };
    if let Some(note) = &note {
        p.text(Rect::new(area.x + 4.0, top, area.w, 17.0), note.clone(), Font::Small, Align::Left, CORAL);
    }
    let top = top + if note.is_some() { 20.0 } else { 0.0 };
    if m.meeting.answers.is_empty() {
        let what = if m.settings.meeting_answers {
            "Questions asked in the meeting are answered here."
        } else {
            "Turn on Answer questions to have them answered here."
        };
        p.text(Rect::new(area.x, top + 70.0, area.w, 20.0), what, Font::Label, Align::Center, LABEL);
        let heard = if m.meeting.heard.is_empty() { "The words appear here as they are written down" } else { &m.meeting.heard };
        let heard = heard.to_string();
        centred(p, area, top + 100.0, &heard, LABEL2, 3);
        return;
    }
    let mut all = Vec::new();
    for a in m.meeting.answers.iter().rev() {
        all.extend(wrap(p, &a.question, Font::Strong, area.w - 20.0).into_iter().map(|line| (true, line)));
        all.extend(wrap(p, &a.answer, Font::Label, area.w - 20.0).into_iter().map(|line| (false, line)));
        all.push((false, String::new()));
    }
    all.pop();
    let foot = area.y + area.h - 28.0;
    let (first, shown) = scrolled(p, &all, v, area, top, foot);
    if all.len() > shown {
        pager(p, area, String::new(), first, shown, all.len(), Hit::MeetingScroll);
    }
}

/// Draws the lines from where the page is scrolled to; returns the first and how many fit.
fn scrolled(p: &mut Painter, all: &[(bool, String)], v: &View, area: Rect, top: f32, foot: f32) -> (usize, usize) {
    let shown = (((foot - 6.0 - top) / LINE) as usize).max(1);
    let first = v.pages.meeting_scroll.min(all.len().saturating_sub(shown));
    for (i, (heading, text)) in all.iter().skip(first).take(shown).enumerate() {
        let at = Rect::new(area.x + 4.0, top + i as f32 * LINE, area.w - 8.0, LINE);
        let (font, color) = if *heading { (Font::Strong, CYAN) } else { (Font::Label, LABEL) };
        p.text(at, text.clone(), font, Align::Left, color);
    }
    (first, shown)
}

pub(super) fn page(p: &mut Painter, m: &Model, v: &View, area: Rect) {
    if m.meeting.stage == Stage::Recording {
        return answers(p, m, v, area);
    }
    let Some(notes) = m.meeting.notes.as_ref().filter(|_| m.meeting.stage == Stage::Idle) else {
        return live(p, m, Rect::new(area.x, area.y + 40.0, area.w, area.h - 40.0));
    };
    p.text(Rect::new(area.x + 4.0, area.y, area.w - 160.0, 24.0), notes.title.clone(), Font::Title, Align::Left, LABEL);
    p.chip(Rect::new(area.x + area.w - 130.0, area.y, 130.0, 26.0), "New meeting", Hit::MeetingStart, Some((CREAM, ON_CREAM)), LABEL);

    let top = area.y + 34.0;
    let note = if m.meeting.problem.is_empty() { None } else { Some(m.meeting.problem.clone()) };
    if let Some(note) = &note {
        p.text(Rect::new(area.x + 4.0, top, area.w, 17.0), note.clone(), Font::Small, Align::Left, CORAL);
    }
    let top = top + if note.is_some() { 20.0 } else { 0.0 };
    let foot = area.y + area.h - 28.0;
    let all = lines(p, notes, area.w);
    let (first, shown) = scrolled(p, &all, v, area, top, foot);

    let mut x = area.x + area.w;
    let mut chips = vec![("Folder", Hit::MeetingFolder, 70.0), ("Copy", Hit::MeetingCopy, 66.0)];
    if !notes.actions.is_empty() {
        chips.push(("Add actions to To-do", Hit::MeetingActions, 150.0));
    }
    for (label, hit, width) in chips {
        x -= width;
        p.chip(Rect::new(x, foot, width, 28.0), label, hit, None, LABEL);
        x -= 8.0;
    }
    if all.len() > shown {
        let strip = Rect::new(area.x, area.y, x - area.x, area.h);
        pager(p, strip, String::new(), first, shown, all.len(), Hit::MeetingScroll);
    }
}

/// The closed bar while a meeting is being recorded or written up.
pub(super) fn bar(p: &mut Painter, m: &Model, r: Rect) {
    let mid = r.y + r.h / 2.0;
    let (color, words) = match m.meeting.stage {
        Stage::Recording if m.meeting.thinking => (CYAN, format!("Answering… {}", elapsed(m))),
        Stage::Recording => (CORAL, format!("Meeting {}", elapsed(m))),
        Stage::Writing => (CYAN, "Writing notes…".to_string()),
        _ => (CYAN, "Summarising…".to_string()),
    };
    p.dot(r.x + 19.0, mid, 4.5, color);
    p.text(Rect::new(r.x + 34.0, r.y, r.w - 44.0, r.h), words, Font::Strong, Align::Left, LABEL);
}
