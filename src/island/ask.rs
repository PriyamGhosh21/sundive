//! The card an agent's permission prompt or question puts on the island.

use super::scene::{
    AMBER, Align, BORDER, CREAM, CYAN, Color, Font, Hit, LABEL, LABEL2, ON_CREAM, Painter, Rect, SURFACE,
    SURFACE_HOVER, Shape, View,
};
use crate::approvals::{Kind, Pending, Question, wrap};

pub(super) const WIDTH: f32 = 440.0;
const PAD: f32 = 18.0;
const LINE: f32 = 16.0;
/// Characters of the fixed-width font that fit the box, with room to spare.
const COLUMNS: usize = 52;
const MOST_LINES: usize = 10;

struct Detail {
    lines: Vec<String>,
    /// Some of it is not on screen.
    more: bool,
}

fn detail(text: &str, cut: bool) -> Detail {
    let mut lines = wrap(text.trim_end(), COLUMNS);
    let more = cut || lines.len() > MOST_LINES;
    lines.truncate(MOST_LINES);
    Detail { lines, more }
}

fn question_of<'a>(questions: &'a [Question], v: &View) -> Option<&'a Question> {
    questions.get(v.ask_step).or(questions.last())
}

fn question_lines(q: &Question) -> Vec<String> {
    let mut lines = wrap(&q.question, 56);
    lines.truncate(4);
    lines
}

/// Whether the island may offer Allow: never for a command it cannot show in full.
pub(super) fn can_allow(ask: &Pending) -> bool {
    match &ask.request.kind {
        Kind::Permission { detail: text, whole, cut, .. } => !(*whole && detail(text, *cut).more),
        Kind::Question { .. } => false,
    }
}

pub(super) fn height(ask: &Pending, v: &View) -> f32 {
    let body = match &ask.request.kind {
        Kind::Permission { detail: text, cut, .. } => {
            let d = detail(text, *cut);
            62.0 + d.lines.len() as f32 * LINE + 14.0 + if d.more { 20.0 } else { 0.0 }
        }
        Kind::Question { questions } => {
            let Some(q) = question_of(questions, v) else { return 120.0 };
            34.0 + question_lines(q).len() as f32 * 18.0 + 8.0 + q.options.len().min(6) as f32 * 46.0
        }
    };
    // Room for the note about a turned-down click.
    body + 10.0 + 34.0 + 14.0 + if v.refused { 18.0 } else { 0.0 }
}

pub(super) fn card(p: &mut Painter, v: &View, r: Rect) {
    let Some(ask) = &v.ask else { return };
    let (left, width) = (r.x + PAD, r.w - PAD * 2.0);
    let request = &ask.request;
    let from = if request.project.is_empty() { request.agent.clone() } else { format!("{} · {}", request.agent, request.project) };
    p.dot(left + 4.0, r.y + 21.0, 4.0, AMBER);
    p.text(Rect::new(left + 16.0, r.y + 12.0, width - 130.0, 18.0), from, Font::Small, Align::Left, LABEL2);
    let mut corner = Vec::new();
    if let Kind::Question { questions } = &request.kind
        && questions.len() > 1
    {
        corner.push(format!("{} of {}", v.ask_step + 1, questions.len()));
    }
    if v.more > 0 {
        corner.push(format!("+{} waiting", v.more));
    }
    p.text(Rect::new(left + width - 110.0, r.y + 12.0, 110.0, 18.0), corner.join(" · "), Font::Small, Align::Right, AMBER);

    let foot = r.y + r.h - 48.0;
    match &request.kind {
        Kind::Permission { title, detail: text, whole, cut } => {
            p.text(Rect::new(left, r.y + 34.0, width, 22.0), title.clone(), Font::Title, Align::Left, LABEL);
            let d = detail(text, *cut);
            let box_ = Rect::new(left, r.y + 62.0, width, d.lines.len() as f32 * LINE + 14.0);
            p.fill(box_, 10.0, SURFACE);
            for (i, line) in d.lines.into_iter().enumerate() {
                p.text(Rect::new(left + 10.0, box_.y + 7.0 + i as f32 * LINE, width - 16.0, LINE), line, Font::Mono, Align::Left, LABEL);
            }
            let hidden = d.more && *whole;
            if d.more {
                let note = if hidden { "Too long to show here, so read it in the terminal" } else { "Only the first part is shown" };
                p.text(Rect::new(left, box_.y + box_.h + 4.0, width, 16.0), note, Font::Small, Align::Left, AMBER);
            }
            if !hidden {
                p.chip(Rect::new(left + width - 130.0, foot, 130.0, 34.0), "Allow", Hit::AskAllow, Some((CREAM, ON_CREAM)), LABEL);
            }
            let deny = if hidden { left + width - 110.0 } else { left + width - 248.0 };
            p.chip(Rect::new(deny, foot, 110.0, 34.0), "Deny", Hit::AskDeny, None, LABEL);
        }
        Kind::Question { questions } => {
            let Some(q) = question_of(questions, v) else { return };
            let lines = question_lines(q);
            let mut y = r.y + 34.0;
            for line in lines {
                p.text(Rect::new(left, y, width, 18.0), line, Font::Strong, Align::Left, LABEL);
                y += 18.0;
            }
            y += 8.0;
            for (i, option) in q.options.iter().take(6).enumerate() {
                let row = Rect::new(left, y, width, 40.0);
                let hit = Hit::AskOption(i);
                let chosen = v.chosen.contains(&i);
                p.fill(row, 12.0, if p.hovered(&hit) { SURFACE_HOVER } else { SURFACE });
                let border = if chosen { CREAM } else { BORDER };
                p.scene.shapes.push(Shape::Stroke { rect: row, radius: 12.0, color: border, width: if chosen { 1.4 } else { 1.0 } });
                let text_width = width - 24.0 - if q.multi { 26.0 } else { 0.0 };
                let label = wrap(&option.label, 200).join(" ");
                let about = wrap(&option.description, 400).join(" ");
                let top = if about.is_empty() { y + 11.0 } else { y + 3.0 };
                p.text(Rect::new(left + 12.0, top, text_width, 18.0), label, Font::Strong, Align::Left, LABEL);
                if !about.is_empty() {
                    p.text(Rect::new(left + 12.0, y + 21.0, text_width, 16.0), about, Font::Small, Align::Left, LABEL2);
                }
                if chosen {
                    p.icon(left + width - 20.0, y + 20.0, '\u{E73E}', Font::Icon, CREAM);
                }
                p.control(row, 12.0, hit);
                y += 46.0;
            }
            if q.multi && !v.chosen.is_empty() {
                p.chip(Rect::new(left + width - 130.0, foot, 130.0, 34.0), "Send", Hit::AskSend, Some((CREAM, ON_CREAM)), LABEL);
            } else if q.multi {
                p.text(Rect::new(left + width - 200.0, foot, 200.0, 34.0), "Choose one or more", Font::Small, Align::Right, LABEL2);
            }
        }
    }
    // For the AI working the screen there is no terminal: the other way out is to stop it.
    let other = if request.session == crate::pilot::SESSION { "Stop task" } else { "Use terminal" };
    p.chip(Rect::new(left, foot, 110.0, 34.0), other, Hit::AskElsewhere, None, Color(CYAN.0, CYAN.1, CYAN.2, 1.0));
    if v.refused {
        let note = "Ignored a click sent by software";
        p.text(Rect::new(left, foot - 20.0, width, 16.0), note, Font::Small, Align::Right, AMBER);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::approvals::{Choice, Request};
    use crate::island::scene::{body_size, build, sample};
    use crate::model::IslandPhase;

    pub fn pending(kind: Kind) -> Arc<Pending> {
        let request = Request { agent: "Claude Code".into(), session: "s".into(), project: "website".into(), key: "k".into(), kind };
        Arc::new(Pending { id: 1, request })
    }

    pub fn command(text: &str) -> Arc<Pending> {
        pending(Kind::Permission { title: "Run a command?".into(), detail: text.into(), whole: true, cut: false })
    }

    pub fn question(multi: bool) -> Arc<Pending> {
        let option = |label: &str, about: &str| Choice { label: label.into(), description: about.into() };
        pending(Kind::Question {
            questions: vec![Question {
                question: "Which parts should the release notes cover, and in how much detail?".into(),
                header: "Notes".into(),
                options: vec![option("New features", "Everything added since May"), option("Fixes", ""), option("Both", "Long")],
                multi,
            }],
        })
    }

    fn hits(ask: Arc<Pending>, chosen: Vec<usize>) -> Vec<Hit> {
        let m = sample::model();
        // Even a closed island opens up for it.
        let mut v = sample::view(IslandPhase::Compact);
        (v.ask, v.chosen, v.more) = (Some(ask), chosen, 2);
        let size = body_size(&m, &v);
        let scene = build(&m, &v, size, &|t, _| t.len() as f32 * 7.0);
        let controls: Vec<_> = scene.hits.iter().filter(|(_, h)| *h != Hit::Surface).collect();
        for (i, (a, name)) in controls.iter().enumerate() {
            assert!(a.x >= -size.0 / 2.0 && a.x + a.w <= size.0 / 2.0 && a.y + a.h <= size.1, "{name:?} {a:?}");
            for (b, other) in &controls[i + 1..] {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(apart, "{name:?} overlaps {other:?}");
            }
        }
        controls.into_iter().map(|(_, h)| h.clone()).collect()
    }

    #[test]
    fn a_command_too_long_to_show_cannot_be_allowed() {
        let short = hits(command("cargo build"), Vec::new());
        assert!(short.contains(&Hit::AskAllow) && short.contains(&Hit::AskDeny) && short.contains(&Hit::AskElsewhere));
        // Twelve lines: the tail would be out of sight.
        let long = command(&"echo hello\n".repeat(12));
        assert!(!can_allow(&long));
        let shown = hits(long, Vec::new());
        assert!(!shown.contains(&Hit::AskAllow) && shown.contains(&Hit::AskDeny));
    }

    #[test]
    fn a_question_lists_its_options_and_never_offers_allow() {
        let single = hits(question(false), Vec::new());
        assert!(single.contains(&Hit::AskOption(2)) && !single.contains(&Hit::AskAllow) && !single.contains(&Hit::AskSend));
        assert!(!hits(question(true), Vec::new()).contains(&Hit::AskSend));
        assert!(hits(question(true), vec![0, 1]).contains(&Hit::AskSend));
    }
}
