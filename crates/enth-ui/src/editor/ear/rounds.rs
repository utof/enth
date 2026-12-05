//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5).
//!
//! Every round type (docs/ear.md, "Round types"), drawn from the session's question as the shell posted it; the kind is
//! read off the question's shape ([`Round::of`]), so a new game needs nothing here:
//!
//! | Round | The question | Drawn as |
//! | --- | --- | --- |
//! | **Label choice** (interval, chord, band, which knob moved) | clips, and options that are labels | the clips in a row (**▶ A**, **▶ B**, or **▶ Play**), **■ Stop**, then one button per label |
//! | **Clip choice, A/B, odd one out** | options that are the clips themselves (the same labels, in order) | one row per clip: **▶ 1** to hear it, **Pick 1** to answer with it |
//! | **Slider estimate** | a slider ([`EarQuestionView::slider`]) | the clips, a slider in the control's unit (logarithmic for Hz and ms), **Submit estimate** |
//! | **Match it** (Dial it in) | no session question: a constrained Recreate round the shell runs | what to turn, the result once submitted; **the Recreate UI is reused unchanged** |
//! | **Tap back** | lane TAP's (the shell refuses the game until then) | — |
//!
//! Each is driven by label in kittest (`tests/ear_view.rs`). **Nothing plays unless a button is pressed**, and a
//! control keeps its row whatever the answer, so a click point stays where it is. Sizes are `theme/sizes/ear.rs`'s.

use egui::{Slider, Ui};
use enth_learn::drill::game;
use enth_session::ear::{EarQuestionView, EarSlider};

use super::panel::{button, line, play_name};
use super::state::{EarIntent, EarMatch};
use crate::Theme;
use crate::editor::cards::Intents;
use crate::theme::glyph;

/// The kind of round a question is, read off its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    /// Clips, and options that are labels.
    Labels,
    /// Options that are the clips themselves.
    Clips,
    /// A slider.
    Slider,
}

impl Round {
    /// The round `q` is: a slider question; a clip round when the options name the clips one for one; else labels.
    pub fn of(q: &EarQuestionView) -> Round {
        if q.slider.is_some() {
            return Round::Slider;
        }
        let open: Vec<&str> = q
            .examples
            .iter()
            .filter(|e| !e.after_answer)
            .map(|e| e.label.as_str())
            .collect();
        if open.len() >= 2
            && open
                .iter()
                .copied()
                .eq(q.options.iter().map(String::as_str))
        {
            Round::Clips
        } else {
            Round::Labels
        }
    }
}

/// What the round asks, in one line.
pub fn prompt(game_id: u8, round: Round, q: &EarQuestionView) -> String {
    match (round, game_id) {
        (Round::Slider, _) => match &q.slider {
            Some(s) => format!("Where is {}?", s.name),
            None => String::new(),
        },
        (Round::Clips, game::EAR_CHECK) => "Which one is different?".to_owned(),
        (Round::Clips, _) => "Which clip is it?".to_owned(),
        (Round::Labels, game::SPOT_THE_CHANGE) => "Which control moved from A to B?".to_owned(),
        (Round::Labels, _) => "What do you hear?".to_owned(),
    }
}

/// A value in a slider's unit, in words: whole numbers from 100 up, one decimal below.
pub fn value_text(value: f64, unit: &str) -> String {
    let number = if value.abs() >= 100.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    };
    if unit.is_empty() {
        number
    } else {
        format!("{number} {unit}")
    }
}

/// The clips that play while the question is open, in a row, then **■ Stop**.
fn clips_row(q: &EarQuestionView, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    ui.horizontal(|ui| {
        for (i, example) in q.examples.iter().enumerate() {
            if example.after_answer {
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
        stop(ui, t, out);
    });
}

fn stop(ui: &mut Ui, t: &Theme, out: &mut Intents) {
    button(
        ui,
        t,
        &format!("{} Stop", glyph::STOP),
        "Stop playing",
        true,
        EarIntent::Stop,
        out,
    );
}

/// Draws the open question `q` of game `game_id`: its prompt, its clips and its way of answering.
///
/// `run` is the session's run (a slider's handle is kept per run and question).
pub fn show(game_id: u8, run: u64, q: &EarQuestionView, ui: &mut Ui, t: &Theme, out: &mut Intents) {
    let round = Round::of(q);
    let answered = q.key.is_some();
    line(ui, t, &prompt(game_id, round, q), t.color.text.label);
    match round {
        Round::Labels => {
            clips_row(q, ui, t, out);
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
        }
        Round::Clips => {
            // The options are the open clips, one for one ([`Round::of`]): option `i` is the `i`-th open clip.
            let open = q
                .examples
                .iter()
                .enumerate()
                .filter(|(_, e)| !e.after_answer);
            for (option, (clip, example)) in open.enumerate() {
                ui.horizontal(|ui| {
                    button(
                        ui,
                        t,
                        &format!("{} {}", glyph::PLAY, example.label),
                        &play_name(&example.label),
                        true,
                        EarIntent::Play(clip),
                        out,
                    );
                    button(
                        ui,
                        t,
                        &format!("Pick {}", example.label),
                        &format!("Answer {}", example.label),
                        !answered,
                        EarIntent::Answer(option as u8),
                        out,
                    );
                });
            }
            stop(ui, t, out);
        }
        Round::Slider => {
            clips_row(q, ui, t, out);
            if let Some(slider) = &q.slider {
                estimate(run, q, slider, answered, ui, t, out);
            }
        }
    }
}

/// The slider of a value question and **Submit estimate**. The handle's place is the view's own, kept in egui's
/// memory per question; it starts in the middle of the range (the geometric middle of a logarithmic one).
fn estimate(
    run: u64,
    q: &EarQuestionView,
    slider: &EarSlider,
    answered: bool,
    ui: &mut Ui,
    t: &Theme,
    out: &mut Intents,
) {
    let (min, max) = (slider.min(), slider.max());
    let middle = if slider.log {
        (min * max).sqrt()
    } else {
        f32::midpoint(min, max)
    };
    let id = ui
        .scope_id()
        .with(("enth.ear.estimate", run, q.item, &slider.name));
    let mut value = q
        .chosen
        .and_then(|a| a.as_value())
        .unwrap_or_else(|| ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(middle));
    let name = format!("Your estimate of {}", slider.name);
    ui.spacing_mut().slider_width = t.size.ear.slider;
    let unit = slider.unit.clone();
    let shown = ui.add_enabled(
        !answered,
        Slider::new(&mut value, min..=max)
            .logarithmic(slider.log)
            .custom_formatter(move |v, _| value_text(v, &unit)),
    );
    shown.widget_info(|| egui::WidgetInfo::slider(!answered, f64::from(value), &name));
    if shown.changed() && !answered {
        ui.data_mut(|d| d.insert_temp(id, value));
    }
    button(
        ui,
        t,
        "Submit estimate",
        "Submit estimate",
        !answered,
        EarIntent::Value(value.to_bits()),
        out,
    );
}

/// A Match-it round (Dial it in): what to turn and, once the patch was submitted, how close it came. The round itself
/// is a Recreate round: its target, its Submit and its rings are the Recreate UI's, unchanged.
pub fn match_it(matched: Option<&EarMatch>, ui: &mut Ui, t: &Theme) {
    let Some(m) = matched else {
        line(ui, t, "Starting the round…", t.color.text.label);
        return;
    };
    line(
        ui,
        t,
        &format!(
            "Turn {} until your sound matches the target, then Submit in the bar above.",
            m.control
        ),
        t.color.text.primary,
    );
    match m.result {
        None => {}
        Some(true) => line(
            ui,
            t,
            &format!("{} Matched. {}", glyph::GOOD, m.about),
            t.color.score.good,
        ),
        Some(false) => line(
            ui,
            t,
            &format!("{} Not matched yet. {}", glyph::NEAR, m.about),
            t.color.score.near,
        ),
    }
}
