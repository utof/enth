//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5); **lane SKE** wrote this minimal
//! panel for freeze point F2e, and lane EUI replaces it with the Ear column.
//!
//! The minimal Ear panel: a column at the window's right edge (`size.ear.pane`, under the layout's top row, as the
//! Create panel's and the duel card's; the layout places the rest beside it, so a parameter game keeps its card in
//! view). It draws nothing until a shell says the ear games are available ([`Ear::available`]). Top to bottom on
//! `surface.card`, **the controls in rows that never move** (the REAPER `ear` scenario clicks them by position, and
//! `tests/ear.rs` pins the points):
//!
//! 1. **Ear** and **×**;
//! 2. with no run: the level stepper (**−**, "Level N", **+**) and one button per game the shell lists; with a run:
//!    where it stands ("Question 3 of 16", "Preparing…") and **Close game**;
//! 3. the open question's clips (**▶ A**, **▶ B**, or **▶ Play**) and **■ Stop**;
//! 4. its options, one button each, in the order the generator lists them (so a label keeps its place);
//! 5. once answered: the right answer, in words about the sound, and **Next** (or **Finish** after the last);
//! 6. what the shell or the session said, and at the end of a run how many were right.
//!
//! Every control has an accessible name, so kittest drives it by label. **Nothing plays unless a button is pressed.**
//! The panel asks for no frames of its own: the shell's posts wake the editor, and nothing in it animates. No streaks,
//! no loss messages.

use egui::{
    Align, Button, Label, Layout, Rect, Response, RichText, Role, ScrollArea, Ui, UiBuilder,
    WidgetInfo, vec2,
};
use enth_session::ear::{EarKey, EarPhase, EarView};

use super::state::{Ear, EarIntent};
use crate::Theme;
use crate::editor::cards::{Intent, Intents};
use crate::theme::glyph;

/// Names a widget for screen readers and tests with `role`.
fn labeled(response: &Response, role: Role, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(role, enabled, label));
}

/// A button with `text`, named `label`, enabled when `enabled`; pushes `intent` when clicked.
fn button(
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
fn line(ui: &mut Ui, t: &Theme, text: &str, color: egui::Color32) {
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
    match ear.view() {
        None => games(ear, ui, t, out),
        Some(view) => run(view, ui, t, out),
    }
    // 6. What was said.
    for said in [ear.shell().said.as_deref(), ear.said()]
        .into_iter()
        .flatten()
    {
        line(ui, t, &format!("{} {said}", glyph::BAD), t.color.score.bad);
    }
}

/// 2. No run: the level, then a button per game.
fn games(ear: &Ear, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    let level = ear.level();
    ui.horizontal(|ui| {
        button(
            ui,
            t,
            "−",
            "Easier level",
            level > 1,
            EarIntent::Level(level.saturating_sub(1)),
            out,
        );
        let text = format!("Level {level}");
        line(ui, t, &text, t.color.text.primary);
        button(
            ui,
            t,
            glyph::ADD,
            "Harder level",
            level < ear.top_level(),
            EarIntent::Level(level.saturating_add(1)),
            out,
        );
    });
    for game in &ear.shell().games {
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
            "{} questions; {} levels (a level above the last starts at the last)",
            game.items, game.levels
        ));
    }
}

/// 2 to 6 with a run.
fn run(view: &EarView, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    let status = match view.phase {
        EarPhase::Preparing => "Preparing…".to_owned(),
        EarPhase::Asking | EarPhase::Answered => format!(
            "Question {} of {}, level {}",
            view.item.map_or(0, |i| i + 1),
            view.count,
            view.plan.spec.level
        ),
        EarPhase::Done => format!("Done: {} of {} right", view.correct, view.answered),
        _ => "This game could not start".to_owned(),
    };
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
            );
        });
    });
    if let Some(error) = &view.error {
        line(
            ui,
            t,
            &format!("{} {}: {}", glyph::BAD, error.message, error.hint),
            t.color.score.bad,
        );
    }
    let Some(q) = &view.question else {
        return;
    };
    let answered = q.key.is_some();
    // 3. The clips.
    ui.horizontal(|ui| {
        for (i, example) in q.examples.iter().enumerate() {
            button(
                ui,
                t,
                &format!("{} {}", glyph::PLAY, example.label),
                &play_name(&example.label),
                answered || !example.after_answer,
                EarIntent::Play(i),
                out,
            );
        }
        button(
            ui,
            t,
            &format!("{} Stop", glyph::STOP),
            "Stop playing",
            true,
            EarIntent::Stop,
            out,
        );
    });
    // 4. The options.
    ui.horizontal_wrapped(|ui| {
        for (i, option) in q.options.iter().enumerate() {
            button(
                ui,
                t,
                option,
                &format!("Answer {option}"),
                !answered,
                EarIntent::Answer(i as u8),
                out,
            );
        }
    });
    // 5. The answer, and on.
    if let Some(EarKey::Choice(key)) = q.key {
        let right = q.options.get(usize::from(key)).map_or("", String::as_str);
        let (text, color) = if q.correct == Some(true) {
            (
                format!("{} It was {right}", glyph::GOOD),
                t.color.score.good,
            )
        } else {
            (
                format!("{} It was {right}", glyph::NEAR),
                t.color.score.near,
            )
        };
        line(ui, t, &text, color);
        let last = view.item.is_some_and(|i| i + 1 >= view.count);
        button(
            ui,
            t,
            if last { "Finish" } else { "Next" },
            "Next question",
            true,
            EarIntent::Next,
            out,
        );
    }
}
