//! **Owner: lane CV3** (the items; lane G4 tunes their ladder in [`super::ladder`]). Pre-declared by lane S0e (R4/R5,
//! freeze point F0e). The reference is docs/ear.md, "The games" and "The ear generator" (the parameter games).
//!
//! The parameter games need the catalogue, which `enth-music` cannot read, so their items are v2 draws built here
//! (games 1 to 3 of an [`EarSpec`]):
//!
//! | Game | Item | Answer | Clips |
//! | --- | --- | --- | --- |
//! | 1 **Spot the change** ([`spot_the_change`]) | 2 to 6 option controls; one moves by the level's distance | the moved option's index (`ear/1`) | A (the base), then B (one control moved) |
//! | 2 **Dial it in** ([`dial_it_in`]) | one control moved; turn it back to match | a patch (`sound/1`): a constrained Recreate round, a v2 [`Challenge`] on a one-item draw, `editable` the control | the target, as any round |
//! | 3 **Ear check** ([`ear_check`]) | one control; three intervals, one moved by the level's distance | the odd interval's position (`ear/1`) | three clips, two the base and one moved |
//!
//! **In parameter space only, as every generator rule is** (design.md §9): the base is template 0 (the starter, "Init
//! saw"), heard through the held one-note phrase (parameter games stay on one note, where `sound/1` can measure them,
//! and hold the pitch fixed while training brightness). A control moves by a whole number of its parameter steps
//! (generator v1's just-noticeable steps, [`crate::priors::jnd`]: cutoff 2 semitones, times × 1.5, levels 3 dB), up or
//! down as the seed says (the other way when the range ends first), to a reachable value (generator v1's quantization).
//! Only observable controls are offered or moved ([`crate::random::observable`] on the base, and the v2 draw's own
//! playability check on the moved patch). The moved value is a one-value set of a v2 [`Draw`], so an item is exactly
//! what a lesson's draw would play.
//!
//! **Keyed streams, as the ear generator's:** item `i` of game `g` at level `l` draws from `derive(seed,
//! fnv1a64("g/i/l"))`, so an item never depends on another, and an Ear check set's one control from `derive(seed,
//! fnv1a64("3/control/l"))`. A bad draw (a control the range stops short of, an unplayable target) draws again at
//! the next attempt, up to 16, as v2's draws do.
//!
//! **Levels are G4's** ([`super::ladder`], since 2026-11-29): [`level`] reads its tables. A level names the controls
//! it may move as [`Move`]s, each with **its own distance** (tenths of a parameter step, up and down apart, or the
//! values a discrete control may take), because one step of one control is not one step of another under `sound/1`:
//! the ladder places every move by its measured distance (docs/ear.md, "The parameter games' ladder"). The
//! parameter games' generator is version 1 ([`PARAMS_GENERATOR`]) and **not yet frozen** (it freezes with ear
//! generator v1, at INT4's friend build): G4's ladder moved level 1 of each game on purpose (the item pin in this
//! file's tests). After the freeze a released level never changes its items, and a rule change is a new version.

use core::fmt;

use enth_dsp::util::rng::{derive, fnv1a64};
use enth_patch::{ParamAddr, Patch};

use crate::model::{AnswerKind, Challenge, ChallengeError, Phrase, PhraseId, ScoringSpec, Start};
use crate::phrases::HELD;
use crate::priors::{Jnd, jnd};
use crate::random::{self, quantize};
use crate::v2::{Draw, DrawAt, DrawItem, DrawValue, DrawValues, MAX_ATTEMPTS, Selector};
use crate::v3::{EarError, EarSpec};

/// Game 1: Spot the change.
pub const SPOT_THE_CHANGE: u8 = 1;
/// Game 2: Dial it in (a constrained Recreate round, never an ear target).
pub const DIAL_IT_IN: u8 = 2;
/// Game 3: Ear check.
pub const EAR_CHECK: u8 = 3;

/// The newest parameter-games generator this build has: version 1.
pub const PARAMS_GENERATOR: u8 = 1;

/// The phrase every parameter-game clip plays: the held one-note phrase.
pub const PARAMS_PHRASE: PhraseId = HELD;

/// The template every parameter-game item starts from: 0, the starter ("Init saw").
pub const PARAMS_TEMPLATE: u8 = 0;

/// How many intervals an Ear check trial plays.
pub const EAR_CHECK_INTERVALS: u8 = 3;

/// Whether `game` is a parameter game (generated here, not by `enth-music`).
pub fn is_params_game(game: u8) -> bool {
    (SPOT_THE_CHANGE..=EAR_CHECK).contains(&game)
}

/// One control a level may move, and how far: G4's ladder places each by its measured distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    /// The control, as a parameter address on the base.
    pub control: &'static str,
    /// How far it moves up, in tenths of its parameter step ([`crate::priors::jnd`]); 0 when it never moves up.
    pub up: u16,
    /// How far it moves down, in tenths of its parameter step; 0 when it never moves down.
    pub down: u16,
    /// For a discrete control (a wave, a filter mode): the values it may move to, as the patch file writes them.
    /// Empty for a number.
    pub to: &'static [&'static str],
}

impl Move {
    /// A number that moves `up` tenths of a step up or `down` tenths down (0: never that way).
    pub const fn number(control: &'static str, up: u16, down: u16) -> Move {
        Move {
            control,
            up,
            down,
            to: &[],
        }
    }

    /// A discrete control that moves to one of `to`.
    pub const fn pick(control: &'static str, to: &'static [&'static str]) -> Move {
        Move {
            control,
            up: 0,
            down: 0,
            to,
        }
    }

    /// The distance one way, in parameter steps (0 when it never moves that way; 1 for a discrete control).
    pub fn steps(&self, up: bool) -> f64 {
        if self.to.is_empty() {
            f64::from(if up { self.up } else { self.down }) / 10.0
        } else {
            DISCRETE_STEPS
        }
    }
}

/// What a discrete control's move counts as, in parameter steps: one (any change of a wave or a mode is a step;
/// [`crate::priors::Jnd::Any`]).
pub const DISCRETE_STEPS: f64 = 1.0;

/// One level of a parameter game: what its items may draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamLevel {
    /// How many option controls Spot the change offers (2 to 6); 1 for Dial it in and Ear check, which move one.
    pub options: u8,
    /// The controls items draw from, each with its own distance.
    pub moves: &'static [Move],
    /// Whether Spot the change's options come from different modules (level 1's "filter against oscillator").
    pub distinct_modules: bool,
    /// Dial it in's pass mark (sound %): docs/ear.md's tolerance in JND units, as G4 maps it
    /// ([`super::ladder::DIAL_TOLERANCE`]).
    pub pass_mark: u8,
}

impl ParamLevel {
    /// The controls the level draws from, as parameter addresses on the base.
    pub fn pool(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.moves.iter().map(|m| m.control)
    }

    /// The level's move of `control`, if it has one.
    pub fn move_of(&self, control: &ParamAddr) -> Option<&'static Move> {
        let text = control.to_string();
        self.moves.iter().find(|m| m.control == text)
    }
}

/// The level `level` of parameter game `game` in this build, or `None` above its top: G4's ladder
/// ([`super::ladder::level`]).
pub fn level(game: u8, level: u8) -> Option<ParamLevel> {
    super::ladder::level(game, level)
}

/// The top level of parameter game `game` in this build.
pub fn top_level(game: u8) -> u8 {
    (1..=u8::MAX)
        .take_while(|&l| level(game, l).is_some())
        .last()
        .unwrap_or(0)
}

/// The answer a parameter game asks for, after checking its generator and level (`code_too_new`).
pub(crate) fn answer_kind(spec: &EarSpec) -> Result<AnswerKind, EarError> {
    if spec.generator > PARAMS_GENERATOR {
        return Err(EarError::GeneratorTooNew {
            game: spec.game,
            generator: spec.generator,
            latest: PARAMS_GENERATOR,
        });
    }
    if level(spec.game, spec.level).is_none() {
        return Err(EarError::LevelTooNew {
            game: spec.game,
            level: spec.level,
            top: top_level(spec.game),
        });
    }
    Ok(if spec.game == DIAL_IT_IN {
        AnswerKind::Patch
    } else {
        AnswerKind::Choice
    })
}

/// Why a parameter game's item cannot be made.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ParamError {
    /// The spec is refused ([`super::validate`]).
    Spec(EarError),
    /// The game is not a parameter game, or not this function's.
    WrongGame {
        /// The game.
        game: u8,
    },
    /// The level's pool has fewer observable controls on the base than the level needs: a ladder bug.
    Pool {
        /// What is missing.
        reason: String,
    },
    /// No attempt gave a playable item (every control stopped short of the distance, or the moved patch was
    /// unplayable): a ladder bug, never a player's.
    NoItem {
        /// The game.
        game: u8,
        /// The item.
        index: u8,
    },
}

impl ParamError {
    /// A stable snake-case code.
    pub fn code(&self) -> &'static str {
        match self {
            ParamError::Spec(e) => e.code(),
            ParamError::WrongGame { .. } => "bad_answer",
            ParamError::Pool { .. } | ParamError::NoItem { .. } => "draw_failed",
        }
    }
}

impl fmt::Display for ParamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParamError::Spec(e) => write!(f, "{e}"),
            ParamError::WrongGame { game } => write!(f, "game {game} has no such item"),
            ParamError::Pool { reason } => f.write_str(reason),
            ParamError::NoItem { game, index } => {
                write!(f, "game {game} found no playable item {index}")
            }
        }
    }
}

impl std::error::Error for ParamError {}

/// A Spot the change item: the options in the order shown, which one moved, and the draw that moves it.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotItem {
    /// The item's index in its set.
    pub index: u8,
    /// The option controls, in the order shown.
    pub options: Vec<ParamAddr>,
    /// The index of the option that moved.
    pub key: u8,
    /// The one-item draw that moves it over the base (a one-value set).
    pub draw: Draw,
    /// How far it moved, in its parameter steps (measured after quantization).
    pub steps: f64,
}

/// An Ear check trial: three intervals of one control, one moved.
#[derive(Clone, Debug, PartialEq)]
pub struct OddOneOut {
    /// The trial's index in its set.
    pub index: u8,
    /// The control.
    pub control: ParamAddr,
    /// The position of the moved interval, 0 to 2.
    pub position: u8,
    /// The one-item draw that moves it over the base.
    pub draw: Draw,
    /// How far it moved, in its parameter steps.
    pub steps: f64,
}

/// The base every item starts from: template 0's frozen start.
pub fn base() -> Patch {
    random::start(PARAMS_TEMPLATE).expect("template 0 is the frozen starter (tested)")
}

/// The phrase every clip plays.
pub fn phrase() -> &'static Phrase {
    crate::phrases::phrase(PARAMS_PHRASE).expect("the held phrase is in the table")
}

/// What a Spot the change item drew, before any control moves: the options, the key, the direction and the pick of
/// a discrete value, with the draw of the key's move.
struct SpotDraw {
    options: Vec<&'static Move>,
    key: u8,
    up: bool,
    pick: u64,
    draw: Draw,
    steps: f64,
}

/// The first attempt of item `index` whose key moves.
fn spot_draw(spec: &EarSpec, index: u8) -> Result<SpotDraw, ParamError> {
    let lvl = checked(spec, SPOT_THE_CHANGE)?;
    let (base, phrase) = (base(), phrase());
    let pool = observable_pool(&lvl, &base, phrase)?;
    let item = item_stream(spec, index);
    for attempt in 0..MAX_ATTEMPTS {
        let bits = derive(derive(item, fnv1a64(b"spot")), u64::from(attempt));
        let Some(options) = pick_options(&pool, &lvl, derive(bits, fnv1a64(b"options"))) else {
            return Err(ParamError::Pool {
                reason: format!(
                    "Spot the change level {} needs {} options{} from {:?}",
                    spec.level,
                    lvl.options,
                    if lvl.distinct_modules {
                        " from different modules"
                    } else {
                        ""
                    },
                    lvl.pool().collect::<Vec<_>>()
                ),
            });
        };
        let key = (derive(bits, fnv1a64(b"key")) % u64::from(lvl.options)) as u8;
        let up = derive(bits, fnv1a64(b"dir")) & 1 == 1;
        let pick = derive(bits, fnv1a64(b"to"));
        let moved = options[usize::from(key)].1;
        if let Some((draw, steps)) = move_control(&base, phrase, moved, up, pick, spec.seed) {
            return Ok(SpotDraw {
                options: options.into_iter().map(|(_, m)| m).collect(),
                key,
                up,
                pick,
                draw,
                steps,
            });
        }
    }
    Err(ParamError::NoItem {
        game: SPOT_THE_CHANGE,
        index,
    })
}

/// A level's move as an address (the ladder's tables parse: tested).
fn addr_of(m: &Move) -> Result<ParamAddr, ParamError> {
    m.control.parse().map_err(|e| ParamError::Pool {
        reason: format!("{}: {e}", m.control),
    })
}

/// Item `index` of `spec` (game 1): Spot the change.
pub fn spot_the_change(spec: &EarSpec, index: u8) -> Result<SpotItem, ParamError> {
    let d = spot_draw(spec, index)?;
    Ok(SpotItem {
        index,
        options: d
            .options
            .iter()
            .map(|m| addr_of(m))
            .collect::<Result<_, _>>()?,
        key: d.key,
        draw: d.draw,
        steps: d.steps,
    })
}

/// **What item `index` of `spec` (game 1) would have played had option `option` been the one that moved:** the
/// one-item draw of that option's control, moved by its own distance at this level, the way the item's direction
/// draw says (the other way when the level never moves it that way, or the range ends first), with the item's own
/// pick of a discrete value. For the key it is the item's draw. `ear-check` measures every option pair of an item through this, and a
/// replay "with the answer" can show any option's sound.
pub fn spot_option_draw(spec: &EarSpec, index: u8, option: u8) -> Result<Draw, ParamError> {
    let d = spot_draw(spec, index)?;
    if option == d.key {
        return Ok(d.draw);
    }
    let none = ParamError::NoItem {
        game: SPOT_THE_CHANGE,
        index,
    };
    let Some(m) = d.options.get(usize::from(option)) else {
        return Err(none);
    };
    move_control(&base(), phrase(), m, d.up, d.pick, spec.seed)
        .map(|(draw, _)| draw)
        .ok_or(none)
}

/// The control an Ear check set of `spec` (game 3) measures: one for the whole set, drawn from the level's observable
/// pool by `derive(seed, fnv1a64("3/control/level"))`.
pub fn ear_check_control(spec: &EarSpec) -> Result<ParamAddr, ParamError> {
    let lvl = checked(spec, EAR_CHECK)?;
    let pool = observable_pool(&lvl, &base(), phrase())?;
    let bits = derive(
        spec.seed,
        fnv1a64(format!("{EAR_CHECK}/control/{}", spec.level).as_bytes()),
    );
    Ok(pool[(bits % pool.len() as u64) as usize].0.clone())
}

/// Trial `index` of an Ear check set of `spec` (game 3) on its control ([`ear_check_control`]), at the level's own
/// distance for that control: the first rung of the control's staircase ([`super::ladder::check_ladder`]).
pub fn ear_check(spec: &EarSpec, index: u8) -> Result<OddOneOut, ParamError> {
    let lvl = checked(spec, EAR_CHECK)?;
    let control = ear_check_control(spec)?;
    let m = lvl.move_of(&control).ok_or_else(|| ParamError::Pool {
        reason: format!("{control} is not in the level's pool"),
    })?;
    odd_one_out(&control, m, spec, index)
}

/// An Ear check trial on `control` at `steps` whole parameter steps, up or down as the seed says (a free trial: the
/// caller picks the control and the distance, and `spec` keys the trial's stream). The control must be observable on
/// the base. A staircase on a control's measured ladder is [`ear_check_rung`].
pub fn ear_check_on(
    control: &ParamAddr,
    steps: u8,
    spec: &EarSpec,
    index: u8,
) -> Result<OddOneOut, ParamError> {
    let tenths = u16::from(steps) * 10;
    let m = Move {
        control: "",
        up: tenths,
        down: tenths,
        to: &[],
    };
    odd_one_out(control, &m, spec, index)
}

/// **A staircase's trial:** Ear check on `control` at rung `rung` (1 is the easiest) of its measured ladder
/// ([`super::ladder::check_ladder`]), in the ladder's one direction; `spec` keys the trial's stream (the position of
/// the odd interval). `Pool` when the control has no ladder or the ladder no such rung.
pub fn ear_check_rung(
    control: &ParamAddr,
    rung: u8,
    spec: &EarSpec,
    index: u8,
) -> Result<OddOneOut, ParamError> {
    let text = control.to_string();
    let m = super::ladder::check_ladder(&text)
        .and_then(|l| l.rung_move(rung))
        .ok_or_else(|| ParamError::Pool {
            reason: format!("Ear check has no rung {rung} for {text}"),
        })?;
    odd_one_out(control, &m, spec, index)
}

/// An Ear check trial: `control` moved as `m` says (its control name is not read), the odd interval's position from
/// the trial's stream.
fn odd_one_out(
    control: &ParamAddr,
    m: &Move,
    spec: &EarSpec,
    index: u8,
) -> Result<OddOneOut, ParamError> {
    let (base, phrase) = (base(), phrase());
    if !random::observable(&base, phrase).is_observable(control) {
        return Err(ParamError::Pool {
            reason: format!("{control} is not heard on the base"),
        });
    }
    let item = item_stream(spec, index);
    for attempt in 0..MAX_ATTEMPTS {
        let bits = derive(derive(item, fnv1a64(b"check")), u64::from(attempt));
        let position = (derive(bits, fnv1a64(b"position")) % u64::from(EAR_CHECK_INTERVALS)) as u8;
        let up = derive(bits, fnv1a64(b"dir")) & 1 == 1;
        let pick = derive(bits, fnv1a64(b"to"));
        if let Some((draw, measured)) = move_at(&base, phrase, control, m, up, pick, spec.seed) {
            return Ok(OddOneOut {
                index,
                control: control.clone(),
                position,
                draw,
                steps: measured,
            });
        }
    }
    Err(ParamError::NoItem {
        game: EAR_CHECK,
        index,
    })
}

/// Round `index` of a Dial it in set of `spec` (game 2): a v2 challenge on a one-item draw over the base, the control
/// `editable` (the round's one knob), heard through the held phrase, scored by this build's Recreate scorers at the
/// level's pass mark. Validated; it writes `enth.challenge/2`.
pub fn dial_it_in(spec: &EarSpec, index: u8) -> Result<Challenge, ParamError> {
    let lvl = checked(spec, DIAL_IT_IN)?;
    let (base, phrase) = (base(), phrase());
    let pool = observable_pool(&lvl, &base, phrase)?;
    let item = item_stream(spec, index);
    for attempt in 0..MAX_ATTEMPTS {
        let bits = derive(derive(item, fnv1a64(b"dial")), u64::from(attempt));
        let (control, m) = &pool[(derive(bits, fnv1a64(b"control")) % pool.len() as u64) as usize];
        let up = derive(bits, fnv1a64(b"dir")) & 1 == 1;
        let pick = derive(bits, fnv1a64(b"to"));
        let Some((draw, _)) = move_at(&base, phrase, control, m, up, pick, spec.seed) else {
            continue;
        };
        let mut scoring = ScoringSpec::recreate(0);
        scoring.pass_mark = lvl.pass_mark;
        let mut c = Challenge::new(
            crate::model::Target::Draw(draw),
            Start::Template {
                template: PARAMS_TEMPLATE,
            },
            PARAMS_PHRASE,
            scoring,
        );
        c.constraints.editable = vec![Selector::Param(control.clone())];
        if c.validate().is_ok() {
            return Ok(c);
        }
    }
    Err(ParamError::NoItem {
        game: DIAL_IT_IN,
        index,
    })
}

/// The level of `spec`, after checking it is `game`'s and this build plays it.
fn checked(spec: &EarSpec, game: u8) -> Result<ParamLevel, ParamError> {
    if spec.game != game {
        return Err(ParamError::WrongGame { game: spec.game });
    }
    super::validate(spec).map_err(ParamError::Spec)?;
    level(spec.game, spec.level).ok_or(ParamError::Spec(EarError::LevelTooNew {
        game: spec.game,
        level: spec.level,
        top: top_level(spec.game),
    }))
}

/// Item `index`'s stream: `derive(seed, fnv1a64("game/index/level"))`.
fn item_stream(spec: &EarSpec, index: u8) -> u64 {
    derive(
        spec.seed,
        fnv1a64(format!("{}/{index}/{}", spec.game, spec.level).as_bytes()),
    )
}

/// The level's moves whose controls are observable on the base through the phrase, in the level's order.
fn observable_pool(
    lvl: &ParamLevel,
    base: &Patch,
    phrase: &Phrase,
) -> Result<Vec<(ParamAddr, &'static Move)>, ParamError> {
    let mask = random::observable(base, phrase);
    let mut out = Vec::with_capacity(lvl.moves.len());
    for m in lvl.moves {
        let addr = addr_of(m)?;
        if base.spec(&addr).is_some() && mask.is_observable(&addr) {
            out.push((addr, m));
        }
    }
    if out.len() < usize::from(lvl.options.max(1)) {
        return Err(ParamError::Pool {
            reason: format!(
                "{} observable controls in {:?}, {} needed",
                out.len(),
                lvl.pool().collect::<Vec<_>>(),
                lvl.options
            ),
        });
    }
    Ok(out)
}

/// `options` controls from the pool, shuffled by `bits` (Fisher-Yates over keyed draws), taking the first from each
/// module when the level asks for different modules; `None` when the pool cannot give that many.
fn pick_options(
    pool: &[(ParamAddr, &'static Move)],
    lvl: &ParamLevel,
    bits: u64,
) -> Option<Vec<(ParamAddr, &'static Move)>> {
    let mut order: Vec<&(ParamAddr, &'static Move)> = pool.iter().collect();
    for i in (1..order.len()).rev() {
        let j = (derive(bits, i as u64) % (i as u64 + 1)) as usize;
        order.swap(i, j);
    }
    let mut out: Vec<(ParamAddr, &'static Move)> = Vec::with_capacity(usize::from(lvl.options));
    for entry in order {
        if out.len() == usize::from(lvl.options) {
            break;
        }
        if lvl.distinct_modules && out.iter().any(|o| o.0.target() == entry.0.target()) {
            continue;
        }
        out.push(entry.clone());
    }
    (out.len() == usize::from(lvl.options)).then_some(out)
}

/// [`move_at`] on the move's own control.
fn move_control(
    base: &Patch,
    phrase: &Phrase,
    m: &Move,
    up: bool,
    pick: u64,
    seed: u64,
) -> Option<(Draw, f64)> {
    move_at(base, phrase, &addr_of(m).ok()?, m, up, pick, seed)
}

/// `control` moved from the base as `m` says: a number by `m`'s distance up or down (`up` first, the other way when
/// the level never moves it that way or the range stops it first), quantized; a discrete control to the value `pick`
/// chooses among `m.to`. The one-item draw that sets it, and the parameter steps it measures. `None` when no way
/// reaches the distance or the moved patch is unplayable through the phrase.
fn move_at(
    base: &Patch,
    phrase: &Phrase,
    control: &ParamAddr,
    m: &Move,
    up: bool,
    pick: u64,
    seed: u64,
) -> Option<(Draw, f64)> {
    let spec = base.spec(control)?;
    let from = base.value(control)?;
    let draw_of = |value: DrawValue| Draw {
        seed: seed & crate::spec::MAX_SEED,
        items: vec![DrawItem {
            at: DrawAt::Param(control.clone()),
            values: DrawValues::Set(vec![value]),
        }],
    };
    if !m.to.is_empty() {
        let draw = draw_of(DrawValue::Text(
            m.to[(pick % m.to.len() as u64) as usize].to_owned(),
        ));
        return match draw.draw(base, phrase) {
            Ok(d) if !d.forced && d.patch.value(control).is_some_and(|v| v != from) => {
                Some((draw, DISCRETE_STEPS))
            }
            _ => None,
        };
    }
    let step = jnd(spec);
    for dir_up in [up, !up] {
        let want = m.steps(dir_up);
        if want <= 0.0 {
            continue;
        }
        let to = quantize(spec, moved(step, from, if dir_up { want } else { -want }));
        let measured = step.steps(from, to);
        // Quantization to three significant digits may shave a little off; a tenth of a step is the most it may.
        if !measured.is_finite() || measured < want - 0.1 {
            continue;
        }
        let draw = draw_of(DrawValue::Number(to));
        if let Ok(d) = draw.draw(base, phrase)
            && !d.forced
            && d.patch.value(control) == Some(to)
        {
            return Some((draw, measured));
        }
    }
    None
}

/// `from` moved by `k` steps (signed) of `step`, before quantization: the inverse of [`Jnd::steps`].
fn moved(step: Jnd, from: f32, k: f64) -> f32 {
    let a = f64::from(from);
    let v = match step {
        Jnd::Any => a,
        Jnd::Abs(s) => a + k * f64::from(s),
        Jnd::Ratio { factor, floor } => {
            let f = f64::from(floor);
            (a + f) * libm::pow(f64::from(factor), k) - f
        }
        Jnd::Semitones(st) => a * libm::pow(2.0, k * f64::from(st) / 12.0),
        Jnd::Db { db, floor } => {
            let f = f64::from(floor);
            (a + f) * libm::pow(10.0, k * f64::from(db) / 20.0) - f
        }
    };
    v as f32
}

/// The challenge error of a parameter item that cannot be made, for callers that prepare a set.
pub(crate) fn as_challenge_error(e: ParamError) -> ChallengeError {
    match e {
        ParamError::Spec(e) => ChallengeError::Ear(e),
        other => ChallengeError::BadChallenge {
            message: other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    fn spec(game: u8, seed: u64, count: u8) -> EarSpec {
        EarSpec {
            game,
            generator: 1,
            level: 1,
            seed,
            count,
        }
    }

    #[test]
    fn level_1_is_playable() {
        for game in [SPOT_THE_CHANGE, DIAL_IT_IN, EAR_CHECK] {
            assert!(top_level(game) >= 1);
            let lvl = level(game, 1).unwrap();
            let pool = observable_pool(&lvl, &base(), phrase()).unwrap();
            assert_eq!(
                pool.len(),
                lvl.moves.len(),
                "every level-1 control is heard"
            );
        }
        assert_eq!(level(SPOT_THE_CHANGE, top_level(SPOT_THE_CHANGE) + 1), None);
        assert_eq!(
            super::super::validate(&spec(SPOT_THE_CHANGE, 1, 1)),
            Ok(AnswerKind::Choice)
        );
        assert_eq!(
            super::super::validate(&spec(EAR_CHECK, 1, 1)),
            Ok(AnswerKind::Choice)
        );
        assert_eq!(
            super::super::validate(&spec(DIAL_IT_IN, 1, 1)),
            Ok(AnswerKind::Patch)
        );
    }

    #[test]
    fn a_spot_item_moves_one_option_by_its_own_distance() {
        let base = base();
        let lvl = level(SPOT_THE_CHANGE, 1).unwrap();
        for seed in 0..200 {
            let s = spec(SPOT_THE_CHANGE, seed, 16);
            for index in 0..4 {
                let item = spot_the_change(&s, index).unwrap();
                assert_eq!(item.options.len(), 2);
                assert_ne!(
                    item.options[0].target(),
                    item.options[1].target(),
                    "filter against oscillator"
                );
                let moved = &item.options[usize::from(item.key)];
                assert_eq!(item.draw.items.len(), 1);
                assert_eq!(item.draw.items[0].at, DrawAt::Param(moved.clone()));
                let b = item.draw.draw(&base, phrase()).unwrap().patch;
                let m = lvl.move_of(moved).unwrap();
                let up = b.value(moved).unwrap() > base.value(moved).unwrap();
                assert!(
                    item.steps >= m.steps(up) - 0.1 && item.steps <= m.steps(up) + 0.1,
                    "{seed}/{index}: {} steps of {moved}",
                    item.steps
                );
                // B differs from A in the moved control only.
                for addr in &item.options {
                    let differs = b.value(addr) != base.value(addr);
                    assert_eq!(differs, addr == moved, "{seed}/{index} {addr}");
                }
                assert_eq!(enth_patch::ops_between(&base, &b).map(|o| o.len()), Some(1));
            }
        }
    }

    /// The counterfactual of the key is the item's draw; of another option, that option's control moved alone, by
    /// its own distance at the level.
    #[test]
    fn every_option_has_its_counterfactual() {
        let base = base();
        for level_no in 1..=top_level(SPOT_THE_CHANGE) {
            let lvl = level(SPOT_THE_CHANGE, level_no).unwrap();
            for seed in 0..30 {
                let s = EarSpec {
                    level: level_no,
                    ..spec(SPOT_THE_CHANGE, seed, 4)
                };
                let item = spot_the_change(&s, 0).unwrap();
                for (o, addr) in item.options.iter().enumerate() {
                    let draw = spot_option_draw(&s, 0, o as u8).unwrap();
                    assert_eq!(draw == item.draw, o == usize::from(item.key));
                    assert_eq!(draw, spot_option_draw(&s, 0, o as u8).unwrap());
                    let p = draw.draw(&base, phrase()).unwrap().patch;
                    assert_eq!(enth_patch::ops_between(&base, &p).map(|x| x.len()), Some(1));
                    let (from, to) = (base.value(addr).unwrap(), p.value(addr).unwrap());
                    assert_ne!(from, to, "L{level_no} {seed}: {addr} moved");
                    let m = lvl.move_of(addr).unwrap();
                    if m.to.is_empty() {
                        let spec = base.spec(addr).unwrap();
                        let steps = jnd(spec).steps(from, to);
                        let want = m.steps(to > from);
                        assert!(
                            want > 0.0 && (steps - want).abs() <= 0.1,
                            "L{level_no} {seed}: {addr} moved {steps} steps, the level says {want}"
                        );
                    }
                }
                assert!(spot_option_draw(&s, 0, item.options.len() as u8).is_err());
            }
        }
    }

    #[test]
    fn items_are_deterministic_and_keyed() {
        let s = spec(SPOT_THE_CHANGE, 42, 16);
        assert_eq!(spot_the_change(&s, 3), spot_the_change(&s, 3));
        // An item's stream is its own: another count or another item does not move it.
        let more = EarSpec { count: 40, ..s };
        assert_eq!(spot_the_change(&s, 3), spot_the_change(&more, 3));
    }

    #[test]
    fn no_position_leaks_the_key() {
        // Over many items the moved option sits in each position about as often, and moves up and down.
        let (mut first, mut up, mut n) = (0u32, 0u32, 0u32);
        let base = base();
        for seed in 0..500 {
            let item = spot_the_change(&spec(SPOT_THE_CHANGE, seed, 1), 0).unwrap();
            first += u32::from(item.key == 0);
            let moved = &item.options[usize::from(item.key)];
            let to = item
                .draw
                .draw(&base, phrase())
                .unwrap()
                .patch
                .value(moved)
                .unwrap();
            up += u32::from(to > base.value(moved).unwrap());
            n += 1;
        }
        assert!((200..=300).contains(&first), "first {first} of {n}");
        assert!((150..=350).contains(&up), "up {up} of {n}");
    }

    #[test]
    fn an_ear_check_set_measures_one_control() {
        let s = spec(EAR_CHECK, 9, 40);
        let control = ear_check_control(&s).unwrap();
        let mut positions = [0u32; 3];
        for index in 0..40 {
            let t = ear_check(&s, index).unwrap();
            assert_eq!(t.control, control);
            assert!(t.steps >= 7.9, "{}", t.steps);
            positions[usize::from(t.position)] += 1;
        }
        assert!(positions.iter().all(|&p| p >= 5), "{positions:?}");
        // A free trial on a chosen control and distance.
        let cutoff: ParamAddr = "filter1.cutoff".parse().unwrap();
        let t = ear_check_on(&cutoff, 2, &s, 0).unwrap();
        assert!(t.steps >= 1.9 && t.steps < 2.5, "{}", t.steps);
        let unheard: ParamAddr = "env2.decay".parse().unwrap();
        assert_eq!(
            ear_check_on(&unheard, 2, &s, 0).unwrap_err().code(),
            "draw_failed"
        );
    }

    #[test]
    fn dial_it_in_is_a_v2_draw_round() {
        for seed in 0..20 {
            let c = dial_it_in(&spec(DIAL_IT_IN, seed, 8), 0).unwrap();
            assert_eq!(c.version(), 2);
            assert_eq!(c.answer, AnswerKind::Patch);
            assert_eq!(c.constraints.editable.len(), 1);
            assert_eq!(Challenge::from_json(&c.to_json()), Ok(c.clone()));
        }
        assert_eq!(
            dial_it_in(&spec(SPOT_THE_CHANGE, 1, 8), 0)
                .unwrap_err()
                .code(),
            "bad_answer"
        );
    }

    #[test]
    fn a_newer_level_or_generator_is_refused() {
        let s = EarSpec {
            level: top_level(SPOT_THE_CHANGE) + 1,
            ..spec(SPOT_THE_CHANGE, 1, 1)
        };
        assert_eq!(spot_the_change(&s, 0).unwrap_err().code(), "code_too_new");
        let s = EarSpec {
            level: 2,
            ..spec(EAR_CHECK, 1, 1)
        };
        assert_eq!(ear_check(&s, 0).unwrap_err().code(), "code_too_new");
        let s = EarSpec {
            generator: 2,
            ..spec(SPOT_THE_CHANGE, 1, 1)
        };
        assert_eq!(spot_the_change(&s, 0).unwrap_err().code(), "code_too_new");
    }

    /// The items are pinned: 100 seeds × 4 items of every level of each game hash to one value. A change here is a
    /// change of what a released spec plays; until G4's ladder freezes with ear generator v1 (INT4's friend build),
    /// a deliberate change updates this pin and the commit names the games and why. (2026-11-29, lane G4: the ladder
    /// landed; level 1 of each game moved on purpose and the pin now covers every level.)
    #[test]
    fn the_items_are_pinned() {
        let mut h = Sha256::new();
        let at = |game: u8, level: u8, seed: u64| EarSpec {
            level,
            ..spec(game, seed, 4)
        };
        for seed in 0..100u64 {
            let seed = (seed * 0x9E37_79B9) & crate::spec::MAX_SEED;
            for index in 0..4 {
                for l in 1..=top_level(SPOT_THE_CHANGE) {
                    let s = spot_the_change(&at(SPOT_THE_CHANGE, l, seed), index).unwrap();
                    h.update(format!("{:?}|{}|", s.options, s.key));
                    h.update(serde_json::to_string(&s.draw).unwrap());
                }
                for l in 1..=top_level(EAR_CHECK) {
                    let e = ear_check(&at(EAR_CHECK, l, seed), index).unwrap();
                    h.update(format!("{}|{}|", e.control, e.position));
                    h.update(serde_json::to_string(&e.draw).unwrap());
                }
                for l in 1..=top_level(DIAL_IT_IN) {
                    let d = dial_it_in(&at(DIAL_IT_IN, l, seed), index).unwrap();
                    h.update(d.to_json());
                }
            }
        }
        let hex = h.finalize().iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
        assert_eq!(hex, PARAMS_ITEMS_V1);
    }

    /// [`the_items_are_pinned`]'s hash.
    const PARAMS_ITEMS_V1: &str =
        "88cebd474144ac9b68c1276433e6ea5ada2b149247c1347c671ebb3d217aa15a";
}
