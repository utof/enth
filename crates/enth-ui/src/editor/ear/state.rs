//! **Owner: lane EUI** (the Ear view, feature `ear`). Pre-declared by lane S0e (R4/R5); lane SKE wrote the minimal seam
//! for freeze point F2e, and lane EUI grew it into the view's state and **the drill player's loop**.
//!
//! The editor's Ear state and the seam to the shell (docs/ear.md, "The session and the Ear view"; docs/editor.md, "The
//! Ear view"): [`EarIntent`] (what the view asks for), `Editor::set_ear` (the session's `EarEdit::ear()` read model and
//! what the shell offers, [`ShellEar`], before each frame), `Editor::apply_ear` (the intents applied to the session's
//! `EarEdit` after the frame, with the shell's clock and a fresh seed) and `Editor::take_ear_records` (what the shell
//! writes to the per-user progress file, [`EarRecord`]).
//!
//! **The drill loop is `enth-learn`'s, run here** (docs/learn.md, "The shell's loop"), so kittest plays the very loop
//! the plugin plays and the shell only does the I/O:
//!
//! - **A workout** is `enth_learn::workout::compose` over the progress the shell handed over, on the shell's day: up to
//!   three segments, each a [`Drill`]. **One more** is `one_more`. **A game picked by hand** is one drill that starts
//!   where its staircase ended (`start_level`: one level below after a break, the warm-up).
//! - **An item is a one-question run of the session** ([`Item::plan`], the one mapping): the staircase names its
//!   level, `ear_start` asks for it, the answer is judged by the session and told to the drill (`Drill::answer`), and
//!   **Next** asks the next item. A Match-it game's item (Dial it in) is a Recreate round the shell starts instead
//!   ([`EarRecord::Match`]) and reports back ([`ShellEar::matched`]).
//! - **A drill that ends**, or is closed with answers, leaves its [`Summary`] for the shell ([`EarRecord::Drill`]:
//!   `Progress::observe_drill`, so bursts move Review's boxes and the day joins the calendar); a workout played to its
//!   end leaves [`EarRecord::WorkoutDone`] (`Progress::finish_workout`: "done for today").
//!
//! **The editor plays no audio, holds no key and touches no file.** A question's key reaches the read model only once
//! it is answered (the session hides it), a clip plays in the shell (`EarEdit::ear_play` asks; the plugin plays it
//! through the Target slot), and the progress file is the shell's. The staircase's run counter stays inside
//! `enth-learn`: nothing here shows a streak.

use std::collections::VecDeque;
use std::sync::Arc;

use enth_learn::Progress;
use enth_learn::drill::{Answer, Drill, DrillSpec, Item, Ladder, Summary, Unit, start_level};
use enth_learn::review::{Day, Skill};
use enth_learn::workout::{Catalog, GameInfo, Segment, Workout, compose, one_more};
use enth_session::ear::{EarAnswer, EarEdit, EarPhase, EarPlan, EarSpec, EarView};

use super::HeaderEar;

/// The Ear column's two pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EarTab {
    /// The workout, the games and the question being asked.
    #[default]
    Practice,
    /// Thresholds per skill and the practised days.
    Progress,
}

/// What the Ear panel asks for. The editor queues them while drawing and applies them after the frame
/// ([`Ear::apply`]); the view's own (open or close the panel, the page) take effect at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EarIntent {
    /// Show or hide the Ear panel (the header's **Ear**, the panel's ×). A game stays as it is.
    Toggle,
    /// Show this page.
    Tab(EarTab),
    /// Start today's workout.
    Workout,
    /// One more game after "done for today".
    OneMore,
    /// Start this game (its id in [`ShellEar::games`]) where its staircase ended.
    Start(u8),
    /// Answer the open question with this option.
    Answer(u8),
    /// Answer the open slider question with this value (its `f32` bits).
    Value(u32),
    /// Move past the judged question: the next item, the next game of the workout, or the end.
    Next,
    /// Play this clip of the open question from the top.
    Play(usize),
    /// Stop playing.
    Stop,
    /// Close the game. The answers given so far are recorded; a workout stops here and is not "done for today".
    Close,
    /// Leave the end page for the games.
    Back,
}

/// What a level of a game's ladder means in a physical unit ([`EarGame::ladder`]): `enth-learn`'s `Ladder` as plain
/// integers, so the type stays `Eq`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarLadder {
    /// The unit.
    pub unit: Unit,
    /// The difference each level asks the listener to hear, level 1 first, in thousandths of the unit.
    pub milli: Vec<u32>,
}

/// A game the shell can run ([`ShellEar::games`]): the shell reads these from `enth-music` and `enth-challenge`, so
/// the editor names no game of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarGame {
    /// The game's id (`EarSpec::game`).
    pub id: u8,
    /// Its generator version (`EarSpec::generator`; one per family).
    pub generator: u8,
    /// Its title ("Spot the change").
    pub title: String,
    /// How many levels its ladder has in this build.
    pub levels: u8,
    /// How many questions a session of it asks.
    pub items: u8,
    /// The Review skills it can drill for this learner (`svf.cutoff`, `ear.interval.m3`): the workout composer's
    /// catalogue. A game with none is played by hand only.
    pub skills: Vec<String>,
    /// What its levels mean in a physical unit, when it has one: a session that measures one skill then records a
    /// threshold in that unit, else in levels.
    pub ladder: Option<EarLadder>,
    /// Its rounds are Match-it rounds (Dial it in): a constrained Recreate round the shell starts on
    /// [`EarRecord::Match`] and reports through [`ShellEar::matched`], with the Recreate UI unchanged.
    pub matches: bool,
    /// The game is opt-in (note naming; lane EUF): listed apart, with [`note`](Self::note) under it, and never in a
    /// workout.
    pub opt_in: bool,
    /// What the listing says under the game (an opt-in game's honest copy); empty for none.
    pub note: String,
}

/// A Match-it round as the shell reports it ([`ShellEar::matched`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarMatch {
    /// The knob to turn, in the editor's own name ("Filter Cutoff").
    pub control: String,
    /// The Review skill the round trains (empty for none).
    pub skill: String,
    /// Whether the submitted patch passed, once it was submitted.
    pub result: Option<bool>,
    /// Words about the sound, once submitted ("1.2 semitones from the target").
    pub about: String,
}

/// What the shell hands the Ear view beside the session's read model ([`Ear::set_ear`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellEar {
    /// The games it can run, in the order shown.
    pub games: Vec<EarGame>,
    /// What the shell last refused (a clip that cannot play while a round holds the Target slot).
    pub said: Option<String>,
    /// The per-user progress as the shell last read or wrote it: Review's boxes, the `drills` field.
    pub progress: Arc<Progress>,
    /// Today, in days since 1970-01-01 UTC (Review's day).
    pub today: Day,
    /// The Match-it round the shell runs for the view, if any.
    pub matched: Option<EarMatch>,
    /// The pairs of skills that are easily confused (`ear.interval.m3` and `ear.interval.M3`, attack and decay;
    /// lane EUF): the workout composer mixes two of a pair only once each was met alone (`Catalog::confusing`).
    pub confusable: Vec<(String, String)>,
}

impl Default for ShellEar {
    fn default() -> Self {
        ShellEar {
            games: Vec::new(),
            said: None,
            progress: Arc::new(Progress::new()),
            today: 0,
            matched: None,
            confusable: Vec::new(),
        }
    }
}

/// What the view leaves for the shell after [`Ear::apply`] ([`Ear::take_records`]), in order.
#[derive(Clone, Debug, PartialEq)]
pub enum EarRecord {
    /// A drill ended, or was closed with answers: `Progress::observe_drill(&summary, today)`, then write the file.
    Drill(Box<Summary>),
    /// The day's workout was played to its end: `Progress::finish_workout(today)`.
    WorkoutDone,
    /// Start a Match-it round: round `index` of `enth_challenge::ear::params::dial_it_in(&spec, index)`.
    Match {
        /// The one-question spec of the item (its game, level and seed).
        spec: EarSpec,
        /// The item of the spec.
        index: u32,
    },
    /// The Match-it round is over or abandoned: the shell ends it.
    MatchEnd,
}

/// The game being played, as the panel reads it ([`Ear::playing`]).
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "a read model: four independent facts the panel draws from"
)]
pub struct EarPlaying {
    /// The game's title.
    pub title: String,
    /// The question's number, from 1.
    pub question: u32,
    /// How many questions the game asks.
    pub items: u32,
    /// The level the staircase put the question at.
    pub level: u8,
    /// Where the game stands in a workout: (this game, of so many), from 1.
    pub part: Option<(u8, u8)>,
    /// The game started one level easier (after a break).
    pub warm_up: bool,
    /// The open item is a Match-it round.
    pub matching: bool,
    /// The open item was answered.
    pub judged: bool,
    /// The item is the game's last and the game the workout's last.
    pub last: bool,
}

/// The end page ([`Ear::end`]): what was played, in words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarEnd {
    /// A workout was played to its end ("done for today").
    pub workout: bool,
    /// One line per game played ("Spot the change: 12 of 16 right, level 2 to 3").
    pub lines: Vec<String>,
    /// Right answers in all.
    pub right: u32,
    /// Answers in all.
    pub items: u32,
}

/// The drill being played and what follows it.
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "four independent facts of the game being played"
)]
struct Play {
    game: EarGame,
    drill: Drill,
    /// The item the session's run asks (or the shell's Match-it round).
    item: Option<Item>,
    judged: bool,
    matching: bool,
    warm_up: bool,
    /// The workout's games after this one.
    rest: VecDeque<Segment>,
    /// (this game, of so many) in a workout.
    part: Option<(u8, u8)>,
    /// Whether the games are the day's composed workout (its end is "done for today").
    workout: bool,
    done: EarEnd,
}

/// The home page's workout, composed when the progress, the day or the games change.
#[derive(Debug)]
struct Home {
    workout: Workout,
    more: bool,
}

/// The editor's Ear state (see the [module docs](self)).
#[derive(Debug, Default)]
pub struct Ear {
    /// The shell hands the editor an ear read model (so the header shows **Ear**).
    available: bool,
    open: bool,
    tab: EarTab,
    view: Option<EarView>,
    shell: ShellEar,
    home: Option<Home>,
    play: Option<Play>,
    end: Option<EarEnd>,
    queued: Vec<EarIntent>,
    records: Vec<EarRecord>,
    /// The last refusal of the session's or the drill's, for the panel.
    said: Option<String>,
}

/// A line of the end page for one drill. When the track turned often enough for a threshold and the game's levels
/// mean something physical (`ladder`; lane EUF), the line says it in that unit: "threshold about 2.0 semitones".
fn summary_line(title: &str, s: &Summary, ladder: Option<&Ladder>) -> String {
    let levels = if s.start_level == s.end_level {
        format!("level {}", s.end_level)
    } else {
        format!("level {} to {}", s.start_level, s.end_level)
    };
    let threshold = s
        .threshold
        .zip(ladder)
        .map(|(level, l)| {
            format!(
                ", threshold about {}",
                super::rounds::value_text(l.value_at(level), l.unit().label())
            )
        })
        .unwrap_or_default();
    format!(
        "{title}: {} of {} right, {levels}{threshold}",
        s.right, s.items
    )
}

impl Ear {
    /// The session's ear run and what the shell offers, before each frame. A shell that calls it says the ear games
    /// are available; a run that appears opens the panel.
    pub fn set_ear(&mut self, view: Option<EarView>, shell: ShellEar) {
        self.available = true;
        if view.is_some() && self.view.is_none() {
            self.open = true;
        }
        self.view = view;
        let stale = self.home.is_none()
            || !Arc::ptr_eq(&self.shell.progress, &shell.progress)
            || self.shell.today != shell.today
            || self.shell.games != shell.games
            || self.shell.confusable != shell.confusable;
        self.shell = shell;
        if stale {
            let catalog = self.catalog();
            let (progress, today) = (&self.shell.progress, self.shell.today);
            self.home = Some(Home {
                workout: compose(progress, &catalog, today),
                more: one_more(progress, &catalog, today).is_some(),
            });
        }
    }

    /// The workout composer's catalogue, from the games the shell lists (a Match-it game joins it too), **an opt-in game
    /// left out** (note naming; lane EAR, review F5): it is never in a workout because it is opt-in, whatever its id.
    fn catalog(&self) -> Catalog {
        let catalog = Catalog::new(
            self.shell
                .games
                .iter()
                .filter(|g| !g.opt_in)
                .map(|g| {
                    let skills = g.skills.iter().filter_map(|s| Skill::parse(s)).collect();
                    GameInfo::new(g.id, &g.title, g.levels, g.items, skills)
                })
                .collect(),
        );
        // The shell's confusable pairs (lane EUF): two of a pair mix only once each was met alone.
        self.shell
            .confusable
            .iter()
            .filter_map(|(a, b)| Skill::parse(a).zip(Skill::parse(b)))
            .fold(catalog, |c, (a, b)| c.confusing(a, b))
    }

    /// What the header's Ear hook shows.
    pub fn header(&self) -> HeaderEar {
        HeaderEar {
            available: self.available,
        }
    }

    /// Whether the shell says the ear games are available.
    pub fn available(&self) -> bool {
        self.available
    }

    /// Whether the panel is open.
    pub fn panel_open(&self) -> bool {
        self.available && self.open
    }

    /// Close the panel (the Create panel opened: the two columns are exclusive). A game stays as it is.
    pub fn close_panel(&mut self) {
        self.open = false;
    }

    /// The page shown.
    pub fn tab(&self) -> EarTab {
        self.tab
    }

    /// The run's read model, if there is one.
    pub fn view(&self) -> Option<&EarView> {
        self.view.as_ref()
    }

    /// What the shell offers and said.
    pub fn shell(&self) -> &ShellEar {
        &self.shell
    }

    /// Today's workout as the home page shows it (`None` until a shell hands over its games).
    pub fn workout(&self) -> Option<&Workout> {
        self.home.as_ref().map(|h| &h.workout)
    }

    /// Whether "one more" has a game to offer.
    pub fn has_more(&self) -> bool {
        self.home.as_ref().is_some_and(|h| h.more)
    }

    /// The game being played.
    pub fn playing(&self) -> Option<EarPlaying> {
        let p = self.play.as_ref()?;
        let answered = p.drill.answered();
        let items = u32::from(p.drill.spec().items);
        Some(EarPlaying {
            title: p.game.title.clone(),
            question: (answered + u32::from(!p.judged)).clamp(1, items.max(1)),
            items,
            level: p.item.as_ref().map_or(p.drill.level(), |i| i.level),
            part: p.part,
            warm_up: p.warm_up,
            matching: p.matching,
            judged: p.judged,
            last: p.judged && p.drill.is_done() && p.rest.is_empty(),
        })
    }

    /// The end page, after a game or a workout.
    pub fn end(&self) -> Option<&EarEnd> {
        self.end.as_ref()
    }

    /// The last refusal.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    /// Whether intents wait for [`Ear::apply`] (the editor asks for one more frame then).
    pub fn has_queued(&self) -> bool {
        !self.queued.is_empty()
    }

    /// What [`Ear::apply`] left for the shell, oldest first: drills to record, a Match-it round to start.
    pub fn take_records(&mut self) -> Vec<EarRecord> {
        std::mem::take(&mut self.records)
    }

    /// Take an intent: the panel's own take effect at once, the rest wait for [`Ear::apply`].
    pub fn push(&mut self, intent: EarIntent) {
        match intent {
            EarIntent::Toggle => self.open = !self.open,
            EarIntent::Tab(tab) => self.tab = tab,
            EarIntent::Back => self.end = None,
            other => self.queued.push(other),
        }
    }

    /// After the frame: the queued intents, applied to the session's ear and the drill. `now_ms` is the shell's clock
    /// (an answer's time), `seed` a fresh seed for a game picked by hand. A refusal is kept for the panel.
    pub fn apply(&mut self, session: &mut dyn EarEdit, now_ms: u64, seed: u64) {
        for intent in std::mem::take(&mut self.queued) {
            let done = match intent {
                EarIntent::Workout => {
                    let segments = self
                        .home
                        .as_ref()
                        .map(|h| h.workout.segments.clone())
                        .unwrap_or_default();
                    self.begin(session, segments.into(), true)
                }
                EarIntent::OneMore => {
                    let more = one_more(&self.shell.progress, &self.catalog(), self.shell.today);
                    self.begin(session, more.into_iter().collect(), false)
                }
                EarIntent::Start(id) => self.start(session, id, seed),
                EarIntent::Answer(option) => {
                    self.answer(session, EarAnswer::Choice(option), now_ms)
                }
                EarIntent::Value(bits) => self.answer(session, EarAnswer::ValueBits(bits), now_ms),
                EarIntent::Next => self.next(session),
                EarIntent::Play(example) => session.ear_play(example).map_err(|e| refusal(&e)),
                EarIntent::Stop => {
                    session.ear_stop();
                    Ok(())
                }
                EarIntent::Close => {
                    self.close(session);
                    Ok(())
                }
                EarIntent::Toggle | EarIntent::Tab(_) | EarIntent::Back => Ok(()),
            };
            self.said = done.err();
        }
    }

    /// A game picked by hand: one drill, from where its staircase ended.
    fn start(&mut self, session: &mut dyn EarEdit, id: u8, seed: u64) -> Result<(), String> {
        let Some(game) = self.shell.games.iter().find(|g| g.id == id) else {
            return Ok(());
        };
        let (level, warm_up) = start_level(
            &self.shell.progress.drills,
            game.id,
            game.levels,
            self.shell.today,
        );
        let segment = Segment {
            game: game.id,
            title: game.title.clone(),
            focus: Vec::new(),
            items: game.items,
            levels: game.levels,
            start_level: level,
            warm_up,
            seed: seed & enth_learn::drill::MAX_SEED,
        };
        self.begin(session, VecDeque::from([segment]), false)
    }

    /// Start the first of `segments`; the rest follow it.
    fn begin(
        &mut self,
        session: &mut dyn EarEdit,
        mut segments: VecDeque<Segment>,
        workout: bool,
    ) -> Result<(), String> {
        let of = segments.len() as u8;
        let Some(first) = segments.pop_front() else {
            return Ok(());
        };
        self.end = None;
        self.tab = EarTab::Practice;
        let part = (workout || of > 1).then_some((1, of));
        self.segment(session, &first, segments, part, workout, EarEnd::default())
    }

    /// Play `segment` as the current drill.
    fn segment(
        &mut self,
        session: &mut dyn EarEdit,
        segment: &Segment,
        rest: VecDeque<Segment>,
        part: Option<(u8, u8)>,
        workout: bool,
        done: EarEnd,
    ) -> Result<(), String> {
        let Some(game) = self.shell.games.iter().find(|g| g.id == segment.game) else {
            return Err(format!(
                "{} is not in this build: pick another game",
                segment.title
            ));
        };
        let spec: DrillSpec = segment.drill_spec(game.generator);
        let drill = Drill::new(spec).map_err(|e| format!("{}: {e}", segment.title))?;
        self.play = Some(Play {
            game: game.clone(),
            drill,
            item: None,
            judged: false,
            matching: false,
            warm_up: segment.warm_up,
            rest,
            part,
            workout,
            done,
        });
        self.ask(session)
    }

    /// Ask the drill's next item: a one-question run of the session, or a Match-it round of the shell's. With no
    /// item left the drill ends.
    fn ask(&mut self, session: &mut dyn EarEdit) -> Result<(), String> {
        let Some(play) = self.play.as_mut() else {
            return Ok(());
        };
        let Some(item) = play.drill.next_item() else {
            return self.finish(session);
        };
        let (spec, first) = item.plan();
        play.item = Some(item);
        play.judged = false;
        if play.game.matches {
            play.matching = true;
            session.ear_clear();
            self.records.push(EarRecord::Match { spec, index: first });
            return Ok(());
        }
        session
            .ear_start(EarPlan::new(spec).starting_at(first))
            .map(|_| ())
            .map_err(|e| refusal(&e))
    }

    /// Answer the open question; the session judges it and the drill takes the judged answer.
    fn answer(
        &mut self,
        session: &mut dyn EarEdit,
        answer: EarAnswer,
        now_ms: u64,
    ) -> Result<(), String> {
        let Some(open) = session
            .ear()
            .filter(|v| v.phase == EarPhase::Asking)
            .and_then(|v| v.item)
        else {
            return Ok(());
        };
        let judged = session
            .ear_answer(open, answer, now_ms)
            .map_err(|e| refusal(&e))?;
        self.judge(&judged.skill, judged.correct)
    }

    /// Tell the drill how the open item was answered.
    fn judge(&mut self, skill: &str, correct: bool) -> Result<(), String> {
        let Some(play) = self.play.as_mut().filter(|p| !p.judged) else {
            return Ok(());
        };
        let Some(item) = play.item.as_ref() else {
            return Ok(());
        };
        play.drill
            .answer(Answer::new(item.index, Skill::parse(skill), correct))
            .map_err(|e| e.to_string())?;
        play.judged = true;
        Ok(())
    }

    /// Past the judged question: the next item, the next game, or the end. A Match-it round is judged here, from
    /// what the shell reported.
    fn next(&mut self, session: &mut dyn EarEdit) -> Result<(), String> {
        let Some(play) = self.play.as_ref() else {
            return Ok(());
        };
        if play.matching && !play.judged {
            let Some((skill, result)) = self
                .shell
                .matched
                .as_ref()
                .and_then(|m| m.result.map(|r| (m.skill.clone(), r)))
            else {
                return Ok(());
            };
            self.judge(&skill, result)?;
        }
        if !self.play.as_ref().is_some_and(|p| p.judged) {
            return Ok(());
        }
        session.ear_stop();
        self.ask(session)
    }

    /// The drill is over: its summary goes to the shell, then the workout's next game starts or the end page shows.
    fn finish(&mut self, session: &mut dyn EarEdit) -> Result<(), String> {
        let Some(mut play) = self.play.take() else {
            return Ok(());
        };
        self.record(&mut play);
        session.ear_clear();
        if let Some(next) = play.rest.pop_front() {
            let part = play.part.map(|(n, of)| (n + 1, of));
            return self.segment(session, &next, play.rest, part, play.workout, play.done);
        }
        if play.workout {
            self.records.push(EarRecord::WorkoutDone);
        }
        play.done.workout = play.workout;
        self.end = Some(play.done);
        Ok(())
    }

    /// Leave `play`'s drill for the shell, if it has an answer, and add its line to the end page. A drill that
    /// measured one skill records its threshold in the game's unit.
    fn record(&mut self, play: &mut Play) {
        if play.matching {
            self.records.push(EarRecord::MatchEnd);
        }
        let mut summary = play.drill.summary();
        if summary.items == 0 {
            return;
        }
        // The game's levels in its physical unit, when the shell gave one (the ladders' own definitions).
        let physical = play.game.ladder.as_ref().and_then(|l| {
            let per_unit = f64::from(MILLI);
            Ladder::new(
                l.unit,
                l.milli.iter().map(|m| f64::from(*m) / per_unit).collect(),
            )
        });
        if summary.skills.len() == 1
            && let Some(skill) = summary.skills.keys().next().cloned()
        {
            let ladder = physical
                .clone()
                .unwrap_or_else(|| Ladder::levels(play.game.levels));
            summary = summary.measuring(skill, &ladder);
        }
        play.done
            .lines
            .push(summary_line(&play.game.title, &summary, physical.as_ref()));
        play.done.right += summary.right;
        play.done.items += summary.items;
        self.records.push(EarRecord::Drill(Box::new(summary)));
    }

    /// Close the game: what was answered is recorded, and the rest of a workout is dropped.
    fn close(&mut self, session: &mut dyn EarEdit) {
        if let Some(mut play) = self.play.take() {
            self.record(&mut play);
        }
        session.ear_clear();
        self.end = None;
    }
}

/// Thousandths per unit ([`EarLadder::milli`]).
const MILLI: u16 = 1000;

/// A session refusal in words, with what to do about it.
fn refusal(e: &enth_session::ear::EarError) -> String {
    format!("{e}: {}", e.hint())
}
