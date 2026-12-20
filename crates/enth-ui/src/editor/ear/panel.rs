//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5); lane SKE wrote a minimal panel
//! for freeze point F2e, and lane EUI replaced it with the Ear column.
//!
//! The Ear column: at the window's right edge (`size.ear.pane`, under the layout's top row, as the Create panel's and
//! the duel card's; the layout places the rest beside it, so a parameter game keeps its card in view). It draws nothing
//! until a shell says the ear games are available ([`Ear::available`]). On `surface.card`, top to bottom, **the
//! controls in rows that never move** (the REAPER `ear` scenario clicks them by position, and `tests/ear.rs` pins the
//! points):
//!
//! 1. **Ear** and **×**;
//! 2. the pages, **Practice** and **Progress** ([`progress`](super::progress));
//! 3. on Practice, one of:
//!    - **home:** "Today's workout" and **Start workout**, or "Done for today" and **One more**, in one row; a line
//!      of what it holds ("2 games, 36 questions (…)", cut short when long); one button per game the shell lists,
//!      the opt-in ones last under their own line, each with its note (note naming's honest copy; lane EUF); the
//!      warm-up's line after a break;
//!    - **a game:** where it stands ("Question 3 of 16, level 2") and **Close game**; the game and its place in the
//!      workout; the round ([`rounds`](super::rounds)); **Next** (**Finish** after the last), in its row from the
//!      start and enabled by the answer; then the replay ([`replay`](super::replay));
//!    - **the end:** "Done for today" after a workout, how many were right, a line per game, **One more** and
//!      **Back to games**;
//! 4. what the shell or the session said.
//!
//! Every control has an accessible name, so kittest drives it by label. **Nothing plays unless a button is pressed.**
//! The panel asks for no frames of its own: the shell's posts wake the editor, and nothing in it animates. No streaks,
//! no loss messages, no count of days missed.

use egui::{
    Align, Button, Label, Layout, Rect, Response, RichText, Role, ScrollArea, Ui, UiBuilder,
    WidgetInfo, vec2,
};
use enth_session::ear::EarPhase;

use super::progress::WARM_UP;
use super::state::{Ear, EarEnd, EarIntent, EarPlaying, EarTab};
use super::{progress, replay, rounds};
use crate::Theme;
use crate::editor::cards::{Intent, Intents};
use crate::theme::glyph;

/// The heading over the opt-in games on the home page.
pub const OPT_IN: &str = "Optional, never in a workout";

/// Names a widget for screen readers and tests with `role`.
pub(super) fn labeled(response: &Response, role: Role, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(role, enabled, label));
}

/// A button with `text`, named `label`, enabled when `enabled`; pushes `intent` when clicked.
pub(super) fn button(
    ui: &mut Ui,
    t: &Theme,
    text: &str,
    label: &str,
    enabled: bool,
    intent: EarIntent,
    out: &mut Intents,
) -> Response {
    let response = ui.add_enabled(
        enabled,
        Button::new(RichText::new(text).font(t.text.body.clone())),
    );
    labeled(&response, Role::Button, label);
    if response.clicked() {
        out.push(Intent::Ear(intent));
    }
    response
}

/// A wrapped line of `text` in the label font; its accessible name is the whole text.
pub(super) fn line(ui: &mut Ui, t: &Theme, text: &str, color: egui::Color32) {
    let shown =
        ui.add(Label::new(RichText::new(text).font(t.text.label.clone()).color(color)).wrap());
    labeled(&shown, Role::Label, text);
}

/// A clip button's accessible name: "Play A", "Play B", and "Play clip" for a question's only clip.
pub fn play_name(label: &str) -> String {
    if label == "Play" {
        "Play clip".to_owned()
    } else {
        format!("Play {label}")
    }
}

/// Draws the panel into `rect` from `ear`. Returns how far its content reached past `rect` (it scrolls; the frame
/// report lists it as `ear`).
pub fn show(ear: &mut Ear, ui: &mut Ui, t: &Theme, rect: Rect, out: &mut Intents) -> egui::Vec2 {
    let mut ui = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min))
            .id_salt("enth.ear.panel"),
    );
    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
    ui.painter()
        .rect_filled(rect, t.radius.medium, t.color.surface.card);
    let inner = rect.shrink2(vec2(t.space.gap, t.space.gap));
    let mut col = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
    );
    // The floating bar gets a lane of its own while the column scrolls (the room a solid bar would take), so it never
    // covers the end of a full-width line, as in the Create column (lane UIP); a column that fits reserves nothing.
    let bar = &mut col.spacing_mut().scroll;
    bar.floating_allocated_width = bar.bar_inner_margin + bar.bar_width + bar.bar_outer_margin;
    let shown = ScrollArea::vertical()
        .id_salt("enth.ear.scroll")
        .auto_shrink([false, false])
        .show(&mut col, |ui| {
            ui.spacing_mut().item_spacing = vec2(t.space.gap, t.space.tight);
            body(ear, ui, t, out);
        });
    let over = shown.content_size - shown.inner_rect.size();
    vec2(over.x.max(0.0), over.y.max(0.0))
}

fn body(ear: &Ear, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    // 1. The title and ×.
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Ear")
                .font(t.text.title.clone())
                .color(t.color.text.primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            button(
                ui,
                t,
                glyph::CLOSE,
                "Close ear panel",
                true,
                EarIntent::Toggle,
                out,
            )
            .on_hover_text("Close the panel (a game stays as it is)");
        });
    });
    // 2. The pages.
    ui.horizontal(|ui| {
        for (tab, name, label) in [
            (EarTab::Practice, "Practice", "Practice page"),
            (EarTab::Progress, "Progress", "Progress page"),
        ] {
            let shown = ui.add(
                Button::new(RichText::new(name).font(t.text.body.clone()))
                    .selected(ear.tab() == tab),
            );
            let on = ear.tab() == tab;
            shown.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, label));
            if shown.clicked() {
                out.push(Intent::Ear(EarIntent::Tab(tab)));
            }
        }
    });
    // 3. The page.
    match ear.tab() {
        EarTab::Progress => progress::show(ear, ui, t),
        EarTab::Practice => match (ear.playing(), ear.end()) {
            (Some(playing), _) => game(ear, &playing, ui, t, out),
            (None, Some(end)) => ended(ear, end, ui, t, out),
            (None, None) => home(ear, ui, t, out),
        },
    }
    // 4. What was said.
    for said in [ear.shell().said.as_deref(), ear.said()]
        .into_iter()
        .flatten()
    {
        line(ui, t, &format!("{} {said}", glyph::BAD), t.color.score.bad);
    }
}

/// One line of `text` in the label font, cut short with an ellipsis when it does not fit, so the rows under it never
/// move; its accessible name (and its hover text) is the whole text.
fn short_line(ui: &mut Ui, t: &Theme, text: &str, color: egui::Color32) {
    let shown = ui
        .add(Label::new(RichText::new(text).font(t.text.label.clone()).color(color)).truncate())
        .on_hover_text(text);
    labeled(&shown, Role::Label, text);
}

/// Home: today's workout in two rows of fixed height, then a button per game.
fn home(ear: &Ear, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    let workout = ear.workout();
    let segments = workout.map_or(&[][..], |w| w.segments.as_slice());
    let played =
        workout.is_some_and(|w| w.day > 0 && ear.shell().progress.drills.workout_day == w.day);
    let (title, details) = if !segments.is_empty() {
        let items: u32 = segments.iter().map(|s| u32::from(s.items)).sum();
        let titles: Vec<&str> = segments.iter().map(|s| s.title.as_str()).collect();
        let games = if segments.len() == 1 { "game" } else { "games" };
        (
            "Today's workout",
            format!(
                "Today's workout: {} {games}, {items} questions ({})",
                segments.len(),
                titles.join(", ")
            ),
        )
    } else if played || ear.has_more() {
        (
            "Done for today",
            "Nothing more is due. One more game is optional.".to_owned(),
        )
    } else {
        (
            "No workout yet",
            "Play a game: what it trains comes back here when it is due.".to_owned(),
        )
    };
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(t.text.strong.clone())
                .color(t.color.text.primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if segments.is_empty() {
                button(
                    ui,
                    t,
                    "One more",
                    "One more game",
                    ear.has_more(),
                    EarIntent::OneMore,
                    out,
                )
                .on_hover_text("One extra game on the skills that need it most");
            } else {
                button(
                    ui,
                    t,
                    "Start workout",
                    "Start workout",
                    true,
                    EarIntent::Workout,
                    out,
                )
                .on_hover_text("It ends: after the last game you are done for today");
            }
        });
    });
    short_line(ui, t, &details, t.color.text.label);
    line(ui, t, "Games", t.color.text.label);
    let start = |ui: &mut Ui, game: &super::state::EarGame, out: &mut Intents| {
        button(
            ui,
            t,
            &game.title,
            &format!("Start {}", game.title),
            true,
            EarIntent::Start(game.id),
            out,
        )
        .on_hover_text(format!(
            "{} questions; it starts where you left its {} levels",
            game.items, game.levels
        ));
    };
    let games = &ear.shell().games;
    for game in games.iter().filter(|g| !g.opt_in) {
        start(ui, game, out);
    }
    // The opt-in games (note naming; lane EUF), under the others so their rows never move: each with what it says
    // about itself, and never in a workout.
    if games.iter().any(|g| g.opt_in) {
        line(ui, t, OPT_IN, t.color.text.label);
        for game in games.iter().filter(|g| g.opt_in) {
            start(ui, game, out);
            if !game.note.is_empty() {
                line(ui, t, &game.note, t.color.text.label);
            }
        }
    }
    if workout.is_some_and(|w| w.warm_up) {
        line(ui, t, WARM_UP, t.color.text.label);
    }
}

/// A game: where it stands, the round, **Next** (in its row from the start, enabled by the answer), then the replay.
fn game(ear: &Ear, playing: &EarPlaying, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    let status = format!(
        "Question {} of {}, level {}",
        playing.question, playing.items, playing.level
    );
    ui.horizontal(|ui| {
        line(ui, t, &status, t.color.text.primary);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            button(
                ui,
                t,
                "Close game",
                "Close game",
                true,
                EarIntent::Close,
                out,
            )
            .on_hover_text("The answers so far are kept");
        });
    });
    let place = match playing.part {
        Some((n, of)) => format!("{}, game {n} of {of} of the workout", playing.title),
        None => playing.title.clone(),
    };
    short_line(ui, t, &place, t.color.text.label);
    let next = |ui: &mut Ui, enabled: bool, out: &mut Intents| {
        button(
            ui,
            t,
            if playing.last { "Finish" } else { "Next" },
            "Next question",
            enabled,
            EarIntent::Next,
            out,
        );
    };
    if playing.matching {
        let matched = ear.shell().matched.as_ref();
        next(ui, matched.is_some_and(|m| m.result.is_some()), out);
        rounds::match_it(matched, ui, t);
    } else if let Some(view) = ear.view() {
        match view.phase {
            EarPhase::Preparing => line(ui, t, "Preparing…", t.color.text.label),
            EarPhase::Asking | EarPhase::Answered | EarPhase::Done => {}
            _ => line(ui, t, "This question could not start", t.color.text.primary),
        }
        if let Some(error) = &view.error {
            line(
                ui,
                t,
                &format!("{} {}: {}", glyph::BAD, error.message, error.hint),
                t.color.score.bad,
            );
        }
        if let Some(q) = &view.question {
            rounds::show(view.plan.spec.game, view.id.0, q, ui, t, out);
            next(ui, view.phase == EarPhase::Answered, out);
            replay::show(q, ui, t, out);
        }
    }
    if playing.warm_up {
        line(ui, t, WARM_UP, t.color.text.label);
    }
}

/// The end: what was played, **One more** and **Back to games**.
fn ended(ear: &Ear, end: &EarEnd, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    if end.workout {
        ui.label(
            RichText::new("Done for today")
                .font(t.text.strong.clone())
                .color(t.color.text.primary),
        );
    }
    let done = format!("Done: {} of {} right", end.right, end.items);
    line(ui, t, &done, t.color.text.primary);
    for text in &end.lines {
        line(ui, t, text, t.color.text.label);
    }
    ui.horizontal(|ui| {
        button(
            ui,
            t,
            "Back to games",
            "Back to games",
            true,
            EarIntent::Back,
            out,
        );
        button(
            ui,
            t,
            "One more",
            "One more game",
            ear.has_more(),
            EarIntent::OneMore,
            out,
        )
        .on_hover_text("Optional: one extra game on the skills that need it most");
    });
}
