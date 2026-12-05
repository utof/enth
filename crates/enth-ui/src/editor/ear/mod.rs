//! **Owner: lane EUI** (the Ear view, feature `ear`; lane SKE writes its minimal panel first, F2e). Pre-declared by lane
//! S0e (R4/R5, freeze point F0e).
//!
//! The Ear view in the editor (docs/ear.md, "The session and the Ear view"; docs/editor.md gets its Ear section from
//! EUI): a **right column like Create's**, so a parameter game keeps its card in view. **The Ear and Create columns are
//! exclusive**, and the column's overflow at 1200 x 800 is reported (an overflow report, like the layouts'). It draws
//! every round type (label choice, clip choice, A/B and odd one out, slider estimate, match it, and tap back after lane
//! TAP), the workout to its end ("done for today", with "one more" optional), the replay of A, B and the answer after
//! each item, thresholds per skill in physical units, the month calendar of practised days and the warm-up after a break.
//! Feedback talks about the sound, never the person: no streaks, no loss messages, no leaderboards, no currency.
//!
//! The seam is copied from Create and Learn (docs/editor.md, "The Recreate hook"): `Editor::set_ear(…)` before the
//! frame (the session's ear read model, `enth-session`'s `ear`, lane SE), `Intent::Ear(EarIntent)` while it runs,
//! `Editor::apply_ear(…)` after, all EUI's. The view repaints only on a worker post while visible: it asks for no frames
//! of its own. Colours, spacing, fonts and sizes come from the theme's tokens only; EUI's size tokens go in
//! `theme/sizes/ear.rs` and nowhere else. **The editor plays no audio**: the shell renders the examples and plays them
//! through the Target slot (lane SKE), and in kittest nothing does.
//!
//! | File | Holds |
//! | --- | --- |
//! | [`header`] | the header's Ear hook (the entry point) and [`HeaderEar`], the part of `HeaderView` it reads |
//! | [`state`] | the editor's Ear state and the drill player's loop: `EarIntent`, `set_ear`, `apply_ear`, `take_ear_records` (the seam) |
//! | [`panel`] | the Ear column: the pages, the workout's entry, the game list, a game and its end |
//! | [`rounds`] | every round type: label and clip buttons, A/B, odd one out, the slider, match it |
//! | [`replay`] | the replay of A, B and the answer after each item, with words about the sound |
//! | [`progress`] | thresholds per skill over time, the practised-days calendar, the warm-up after a break |
//!
//! **As built (lane EUI).** Lane SKE's skeleton (F2e) filled the seam and a minimal panel; lane EUI replaced the panel
//! with the column and put the drill player's loop in [`state`]: a workout or a game picked by hand is `enth-learn`'s
//! `Drill`s, each item a one-question run of the session, and what a drill leaves for the progress file goes to the
//! shell as [`EarRecord`]s (`Editor::take_ear_records`). The reference is docs/editor.md, "The Ear view".

pub mod header;
pub mod panel;
pub mod progress;
pub mod replay;
pub mod rounds;
pub mod state;

pub use header::HeaderEar;
pub use state::{
    Ear, EarEnd, EarGame, EarIntent, EarLadder, EarMatch, EarPlaying, EarRecord, EarTab, ShellEar,
};
