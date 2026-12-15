//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5).
//!
//! The replay after each item (docs/ear.md, "Workouts"): **A, B and the answer**, because practice plus passive
//! exposure was the only regime that learned intervals and transferred to new timbres. Once a question is answered the
//! session opens its key, its words about the sound and the clips that give the answer away:
//!
//! - **the answer in words**, about the sound and never the person: "✓ It was Cutoff" or "~ It was Cutoff" (a near-miss
//!   mark, never a cross), a slider's value in its unit beside the estimate, then what the shell said about the sound
//!   ("Cutoff moved 4 steps up");
//! - **the question's own clips stay enabled** in their row above, so A and B are heard again with the answer known;
//! - **the replay-only clips** (`EarExample::replay`: what the picked option would have sounded like, the right
//!   option's sound) get a row of their own, labelled **Replay**.
//!
//! Nothing plays by itself: a replay is a click.

use egui::Ui;
use enth_session::ear::{EarAnswer, EarKey, EarQuestionView};

use super::panel::{button, line, play_name};
use super::rounds::value_text;
use super::state::EarIntent;
use crate::Theme;
use crate::editor::cards::Intents;
use crate::theme::glyph;

/// The answer of `q` in words, once it is answered: what it was, and for a slider what was set.
pub fn answer_text(q: &EarQuestionView) -> Option<String> {
    let mark = if q.correct == Some(true) {
        glyph::GOOD
    } else {
        glyph::NEAR
    };
    match q.key? {
        EarKey::Choice(key) => {
            let right = q.options.get(usize::from(key)).map_or("", String::as_str);
            Some(format!("{mark} It was {right}"))
        }
        EarKey::Value(key) => {
            let unit = q.slider.as_ref().map_or("", |s| s.unit.as_str());
            let set = q
                .chosen
                .as_ref()
                .and_then(EarAnswer::as_value)
                .map(|v| format!("; the estimate was {}", value_text(f64::from(v), unit)))
                .unwrap_or_default();
            Some(format!(
                "{mark} It was {}{set}",
                value_text(f64::from(key.target()), unit)
            ))
        }
        _ => None,
    }
}

/// Draws the replay of the answered question `q`: the answer in words, the words about the sound and the replay-only
/// clips. Draws nothing while the question is open.
pub fn show(q: &EarQuestionView, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    let Some(text) = answer_text(q) else {
        return;
    };
    let color = if q.correct == Some(true) {
        t.color.score.good
    } else {
        t.color.score.near
    };
    line(ui, t, &text, color);
    if !q.about.is_empty() {
        line(ui, t, &q.about, t.color.text.primary);
    }
    if q.examples.iter().any(|e| e.after_answer) {
        ui.horizontal_wrapped(|ui| {
            line(ui, t, "Replay", t.color.text.label);
            for (i, example) in q.examples.iter().enumerate() {
                if !example.after_answer {
                    continue;
                }
                button(
                    ui,
                    t,
                    &format!("{} {}", glyph::PLAY, example.label),
                    &play_name(&example.label),
                    true,
                    EarIntent::Play(i),
                    out,
                );
            }
        });
    }
}
