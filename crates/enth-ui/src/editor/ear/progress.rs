//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5).
//!
//! Progress as the player sees it (docs/ear.md, "Workouts"), read from the per-user progress file's `drills` field
//! (`enth-learn`, lane DRL) as the shell handed it over:
//!
//! - **thresholds per skill over time**, in semitones, ms, cents, dB or whatever unit the measure was taken in
//!   ("Filter Cutoff: 2.4 semitones, from 4.0"): the latest measure beside the first, a trend and not a score
//!   (40 answers place a threshold within about a level);
//! - **each game's level** on its ladder, with the highest reached;
//! - **a calendar of the practised days**, the 30 days ending today in weeks from Monday: cumulative, so a day once
//!   practised stays, and nothing counts a gap. No streak, no "you missed N days";
//! - **the warm-up after a break** is said where it happens, on the workout and on the game ([`WARM_UP`]).

use egui::{Sense, Ui, vec2};
use enth_learn::drill::Drills;
use enth_learn::review::Day;

use super::panel::{labeled, line};
use super::rounds::value_text;
use super::state::Ear;
use crate::Theme;

/// What the view says when a game starts one level easier after a break. No count of days.
pub const WARM_UP: &str = "Warm-up: the first questions are one level easier.";

/// The days the calendar shows, ending today.
pub const CALENDAR_DAYS: u32 = 30;

const WEEK: u32 = 7;

/// The threshold lines, one per measured skill in the file's order: the latest measure, and the first when there are
/// two or more.
pub fn threshold_lines(drills: &Drills) -> Vec<String> {
    drills
        .skills
        .iter()
        .filter_map(|(skill, d)| {
            let (_, latest) = d.latest()?;
            let now = value_text(latest.value(), latest.unit.label());
            let first = d
                .thresholds
                .values()
                .next()
                .filter(|p| d.thresholds.len() > 1 && p.unit == latest.unit);
            Some(match first {
                Some(first) => format!(
                    "{}: {now}, from {}",
                    skill.label(),
                    value_text(first.value(), "")
                ),
                None => format!("{}: {now}", skill.label()),
            })
        })
        .collect()
}

/// The calendar's summary line.
pub fn calendar_text(drills: &Drills, today: Day) -> String {
    format!(
        "Practised on {} of the last {CALENDAR_DAYS} days",
        drills.month(today).len()
    )
}

/// The weekday of `day` (days since 1970-01-01, a Thursday), Monday = 0.
fn weekday(day: Day) -> u32 {
    (day + 3) % WEEK
}

/// Draws the Progress page.
pub fn show(ear: &Ear, ui: &mut Ui, t: &Theme) {
    let shell = ear.shell();
    let drills = &shell.progress.drills;
    heading(ui, t, "Thresholds");
    let lines = threshold_lines(drills);
    if lines.is_empty() {
        line(
            ui,
            t,
            "No thresholds yet. A game that stays on one skill measures one.",
            t.color.text.label,
        );
    }
    for text in &lines {
        line(ui, t, text, t.color.text.primary);
    }
    heading(ui, t, "Levels");
    let mut played = false;
    for game in &shell.games {
        let g = drills.game(game.id);
        if g.sessions == 0 {
            continue;
        }
        played = true;
        let text = format!(
            "{}: level {} of {}, highest {}",
            game.title, g.level, game.levels, g.best
        );
        line(ui, t, &text, t.color.text.primary);
    }
    if !played {
        line(ui, t, "No game played yet.", t.color.text.label);
    }
    heading(ui, t, "Practised days");
    line(
        ui,
        t,
        &calendar_text(drills, shell.today),
        t.color.text.primary,
    );
    calendar(drills, shell.today, ui, t);
}

fn heading(ui: &mut Ui, t: &Theme, text: &str) {
    ui.add_space(t.space.gap);
    ui.label(
        egui::RichText::new(text)
            .font(t.text.strong.clone())
            .color(t.color.text.primary),
    );
}

/// The grid: one cell a day, weeks from Monday, the last cell today. A practised day is filled with the value accent.
fn calendar(drills: &Drills, today: Day, ui: &mut Ui, t: &Theme) {
    let first = today.saturating_sub(CALENDAR_DAYS - 1);
    let lead = weekday(first);
    let cells = lead + (today - first + 1);
    let rows = cells.div_ceil(WEEK);
    let (cell, gap) = (t.size.ear.day, t.space.tight);
    let size = vec2(
        WEEK as f32 * (cell + gap) - gap,
        rows as f32 * (cell + gap) - gap,
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    labeled(&response, egui::Role::Image, "Practised days calendar");
    let painter = ui.painter();
    for day in first..=today {
        let at = lead + (day - first);
        let min = rect.min
            + vec2(
                (at % WEEK) as f32 * (cell + gap),
                (at / WEEK) as f32 * (cell + gap),
            );
        let color = if drills.practised(day) {
            t.color.accent.value
        } else {
            t.color.surface.recessed
        };
        painter.rect_filled(
            egui::Rect::from_min_size(min, vec2(cell, cell)),
            t.radius.small,
            color,
        );
    }
}
