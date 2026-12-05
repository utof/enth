//! **Owner: lane G4** (Parameters). Pre-declared by lane S0e (R4/R5, freeze point F0e); built 2026-11-29. The
//! reference is docs/ear.md, "The parameter games' ladder (lane G4)", which lists every level's measured distances.
//!
//! The parameter games' ladder (Spot the change, Dial it in, Ear check): per level, the controls an item may move and
//! **how far each moves**, placed by its measured distance under `sound/1` (`cargo xtask ear-check`), never by a
//! shared number of parameter steps: on the games' base (the starter, the held note) one step of the cutoff is about
//! one JND, one step of the resonance a third of one, a semitone 4.6, and a step of the attack, the decay or the
//! sustain none at all.
//!
//! | Table | Holds |
//! | --- | --- |
//! | [`level`] | each game's levels ([`ParamLevel`]): the options, the moves, Dial it in's pass mark |
//! | [`DIAL_TOLERANCE`] | Dial it in's pass tolerance per level, in JND (4 narrowing to 1.5), which the pass marks come from |
//! | [`CHECK_LADDERS`] | Ear check's staircase per control: rungs about one JND apart, with what each means in the control's unit |
//! | [`NOT_MEASURED`] | the *not measured* list: every parameter step `sound/1` cannot rule on, with its reason, and whether a game still asks it (by parameter steps, for a listening review) |
//!
//! **Rules the tables keep** (tested here, measured by `ear-check`):
//!
//! - Level 1 of every game moves only controls `sound/1` hears at 6 JND or more; a harder level never moves a
//!   measured control under 2 JND.
//! - A *not measured* control is never in Dial it in (whose rounds `sound/1` scores) nor in Ear check (whose threshold
//!   is a measured distance); Spot the change asks it from level 3, by parameter steps.
//! - The pools hold only the starter's own Basic-tier parameters: addresses on the frozen template 0, never a
//!   catalogue walk, so a kind added later (S2a's) cannot enter a pool by itself.

use super::params::{DIAL_IT_IN, EAR_CHECK, Move, ParamLevel, SPOT_THE_CHANGE};
use crate::model::DEFAULT_PASS_MARK;

const CUTOFF: &str = "filter1.cutoff";
const RESONANCE: &str = "filter1.resonance";
const MODE: &str = "filter1.mode";
const WAVE: &str = "osc1.wave";
const SEMI: &str = "osc1.semi";
const FINE: &str = "osc1.fine";
const ATTACK: &str = "env1.attack";
const DECAY: &str = "env1.decay";
const SUSTAIN: &str = "env1.sustain";
const RELEASE: &str = "env1.release";

const fn spot(options: u8, distinct_modules: bool, moves: &'static [Move]) -> ParamLevel {
    ParamLevel {
        options,
        moves,
        distinct_modules,
        pass_mark: DEFAULT_PASS_MARK,
    }
}

const fn dial(pass_mark: u8, moves: &'static [Move]) -> ParamLevel {
    ParamLevel {
        options: 1,
        moves,
        distinct_modules: false,
        pass_mark,
    }
}

/// Spot the change: the options grow from 2 to 6 while the closest pair falls about a JND a level, from 7 to the
/// 2-JND floor.
///
/// The distances in the comments are the control's change from the base, in JND under `sound/1`; docs/ear.md has
/// each level's measured closest pairs. Three rules beyond the distances:
///
/// - **A level's distance does not depend on which options an item drew:** from level 2 on, the controls placed at the
///   level's distance are so many that an item without any of them is rare or impossible (`ear-check` reads a level
///   as the median of a small sample of items' closest pairs, and a listener meets single items).
/// - **Semitones and fine tuning never share a level** (a semitone and 87 ct are 0.6 JND apart, and no ear tells the
///   knobs apart): semitones to level 4, fine tuning from level 5.
/// - A value joins only where its closest neighbour is as far as the level's own distance: the notch (2.7 JND from a
///   cutoff 12 steps up) from level 4, the table wave (3.9 from a cutoff 8 steps down) from level 4, the pulse (2.7
///   from a full resonance) from level 6.
const SPOT: [ParamLevel; 7] = [
    // L1: two far options, the filter against the oscillator, 7 JND or more.
    spot(
        2,
        true,
        &[
            Move::number(CUTOFF, 120, 80),           // 7.3 up, 7.4 down
            Move::pick(MODE, &["bp", "hp"]),         // 12, 19
            Move::number(SEMI, 20, 20),              // 9.1, 8.7
            Move::pick(WAVE, &["sine", "triangle"]), // 16, 11
        ],
    ),
    // L2: the cutoff, the mode and the wave, always all three, about 6 JND (the cutoff is in every item, so every
    // item's closest pair is the level's).
    spot(
        3,
        false,
        &[
            Move::number(CUTOFF, 93, 66),
            Move::pick(MODE, &["bp", "hp"]),
            Move::pick(WAVE, &["sine", "triangle"]),
        ],
    ),
    // L3: four options, about 5 JND; the envelope's attack and sustain enter, by parameter steps (not measured).
    spot(
        4,
        false,
        &[
            Move::number(CUTOFF, 74, 55),
            Move::pick(MODE, &["bp", "hp"]),
            Move::number(SEMI, 10, 10), // 4.6
            Move::pick(WAVE, &["sine", "triangle"]),
            Move::number(ATTACK, 80, 0),  // 5 to 153 ms
            Move::number(SUSTAIN, 0, 40), // 70 to 30 %
        ],
    ),
    // L4: five options, about 4 JND; the release, the notch and the table wave enter.
    spot(
        5,
        false,
        &[
            Move::number(CUTOFF, 56, 45),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(SEMI, 10, 10), // 4.6
            Move::pick(WAVE, &["sine", "triangle", "table"]),
            Move::number(RELEASE, 30, 0), // 400 to 1350 ms, 3.9
            Move::number(ATTACK, 70, 0),  // 102 ms
            Move::number(SUSTAIN, 0, 40),
        ],
    ),
    // L5: six options, about 3.2 JND; the resonance enters, and fine tuning takes the semitones' place.
    spot(
        6,
        false,
        &[
            Move::number(CUTOFF, 44, 37),
            Move::number(RESONANCE, 90, 0), // 10 to 100 %, 3.3
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(FINE, 230, 230), // 69 ct
            Move::pick(WAVE, &["sine", "triangle", "table"]),
            Move::number(RELEASE, 30, 0),
            Move::number(ATTACK, 70, 0),
            Move::number(SUSTAIN, 0, 30),
        ],
    ),
    // L6: six options, about 2.3 JND; the pulse enters.
    spot(
        6,
        false,
        &[
            Move::number(CUTOFF, 30, 26),
            Move::number(RESONANCE, 69, 0),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(FINE, 165, 165), // 50 ct
            Move::pick(WAVE, &["sine", "triangle", "pulse", "table"]),
            Move::number(RELEASE, 20, 0), // 901 ms, 2.6
            Move::number(ATTACK, 60, 0),  // 67 ms
            Move::number(SUSTAIN, 0, 30),
        ],
    ),
    // L7: six options at the 2-JND floor.
    spot(
        6,
        false,
        &[
            Move::number(CUTOFF, 28, 25),
            Move::number(RESONANCE, 63, 0),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(FINE, 150, 150), // 45 ct
            Move::pick(WAVE, &["sine", "triangle", "pulse", "table"]),
            Move::number(RELEASE, 0, 60), // 400 to 34 ms, 2.1
            Move::number(ATTACK, 50, 0),  // 45 ms
            Move::number(SUSTAIN, 0, 20),
        ],
    ),
];

/// Dial it in's pass tolerance per level, in JND units under `sound/1`: docs/ear.md's "narrows from 4 to 1.5 JND".
/// A level's pass mark is the sound % of its tolerance on `sound/1`'s curve
/// ([`crate::calibrate::Curve::SOUND_V1`]), rounded (tested).
pub const DIAL_TOLERANCE: [f64; 5] = [4.0, 3.0, 2.5, 2.0, 1.5];

/// Dial it in: one knob, measured controls only (`sound/1` scores the round), the target at least 6 JND from the
/// start at level 1 and at least a JND beyond the level's tolerance everywhere, so the start never passes.
const DIAL: [ParamLevel; 5] = [
    // L1: within 4 JND (58 %); the target 7 JND away or more.
    dial(
        58,
        &[
            Move::number(CUTOFF, 120, 80),
            Move::pick(MODE, &["bp", "hp"]),
            Move::number(SEMI, 20, 20),
            Move::pick(WAVE, &["sine", "triangle"]),
        ],
    ),
    // L2: within 3 JND (67 %); the target 4.6 JND away or more.
    dial(
        67,
        &[
            Move::number(CUTOFF, 93, 66),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(SEMI, 10, 10),
            Move::pick(WAVE, &["sine", "triangle", "table"]),
        ],
    ),
    // L3: within 2.5 JND (72 %); the target about 4 JND away or more.
    dial(
        72,
        &[
            Move::number(CUTOFF, 74, 55),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(SEMI, 10, 10),
            Move::number(FINE, 290, 290),
            Move::pick(WAVE, &["sine", "triangle", "table"]),
            Move::number(RELEASE, 30, 0),
        ],
    ),
    // L4: within 2 JND (78 %); the target 3.3 JND away or more.
    dial(
        78,
        &[
            Move::number(CUTOFF, 56, 45),
            Move::number(RESONANCE, 90, 0),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(FINE, 290, 290),
            Move::pick(WAVE, &["sine", "triangle", "pulse", "table"]),
            Move::number(RELEASE, 30, 0),
        ],
    ),
    // L5: within 1.5 JND (84 %); the target 2.6 JND away or more.
    dial(
        84,
        &[
            Move::number(CUTOFF, 40, 34),
            Move::number(RESONANCE, 80, 0),
            Move::pick(MODE, &["bp", "hp", "notch"]),
            Move::number(FINE, 230, 230),
            Move::pick(WAVE, &["sine", "triangle", "pulse", "table"]),
            Move::number(RELEASE, 20, 0),
        ],
    ),
];

/// Ear check as a set (`EarSpec` game 3): one level, the first rung of a staircase, on a control `sound/1` hears at
/// 6 JND or more there. Only the cutoff reaches that on the base; the other controls' staircases
/// ([`CHECK_LADDERS`]) start where their range ends and are played through
/// [`ear_check_rung`](super::params::ear_check_rung).
const CHECK: [ParamLevel; 1] = [ParamLevel {
    options: 1,
    moves: &[Move::number(CUTOFF, 0, 80)],
    distinct_modules: false,
    pass_mark: DEFAULT_PASS_MARK,
}];

/// The level `level` of parameter game `game`, or `None` above its top.
pub fn level(game: u8, level: u8) -> Option<ParamLevel> {
    let table: &[ParamLevel] = match game {
        SPOT_THE_CHANGE => &SPOT,
        DIAL_IT_IN => &DIAL,
        EAR_CHECK => &CHECK,
        _ => return None,
    };
    table.get(usize::from(level).checked_sub(1)?).copied()
}

/// One control's Ear check staircase: rungs about one JND apart under `sound/1`, easiest first, all in one
/// direction (the odd interval is always the darker, the more resonant, the longer or the sharper one, so a
/// threshold is one number in the control's unit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckLadder {
    /// The control, as a parameter address on the base.
    pub control: &'static str,
    /// Whether the odd interval's value is above the base's.
    pub up: bool,
    /// The unit of [`sizes`](Self::sizes): `st` (semitones of cutoff), `%` (points of resonance), `ct` (cents),
    /// `x` (a time's ratio; no ladder uses it yet).
    pub unit: &'static str,
    /// Each rung's distance, in tenths of the control's parameter step.
    pub tenths: &'static [u16],
    /// Each rung's distance in [`unit`](Self::unit): what a threshold at that rung means (the drill player's
    /// `Ladder` takes these).
    pub sizes: &'static [f32],
}

impl CheckLadder {
    /// How many rungs.
    pub fn rungs(&self) -> u8 {
        self.tenths.len() as u8
    }

    /// Rung `rung` (1 is the easiest) as a move, or `None` beyond the ladder.
    pub fn rung_move(&self, rung: u8) -> Option<Move> {
        let t = *self.tenths.get(usize::from(rung).checked_sub(1)?)?;
        Some(if self.up {
            Move::number(self.control, t, 0)
        } else {
            Move::number(self.control, 0, t)
        })
    }
}

/// Ear check's staircases, one per control `sound/1` can place rungs for on the base. docs/ear.md lists each rung's
/// measured distance. The release has none: `sound/1` hears it between 1.3 JND (one step up; a smaller move is no
/// draw) and 3.9 (1.35 s, where the phrase's tail ends), and downward it stops at 2.1, which holds two of the five
/// simulated acuities.
pub const CHECK_LADDERS: [CheckLadder; 3] = [
    // 7.4 down to 0.8 JND, about 0.95 a rung.
    CheckLadder {
        control: CUTOFF,
        up: false,
        unit: "st",
        tenths: &[80, 70, 60, 50, 40, 30, 20, 10],
        sizes: &[16.0, 14.0, 12.0, 10.0, 8.0, 6.0, 4.0, 2.0],
    },
    // 3.3 down to 0.6 JND: the range ends at 100 %.
    CheckLadder {
        control: RESONANCE,
        up: true,
        unit: "%",
        tenths: &[90, 70, 30, 10],
        sizes: &[90.0, 70.0, 30.0, 10.0],
    },
    // 4.6 down to 0.6 JND: the range ends at 100 ct.
    CheckLadder {
        control: FINE,
        up: true,
        unit: "ct",
        tenths: &[333, 250, 170, 85, 40],
        sizes: &[100.0, 75.0, 51.0, 25.5, 12.0],
    },
];

/// The Ear check staircase of `control`, if it has one.
pub fn check_ladder(control: &str) -> Option<&'static CheckLadder> {
    CHECK_LADDERS.iter().find(|l| l.control == control)
}

/// **The staircase an Ear check drill plays** (lane EUF): the measured ladder of the control the set's one level moves
/// (the cutoff, the only control whose first rung reaches 6 JND on the base). Level `n` of the drill is rung `n`, and
/// rung 1 is the set's level, so a drill starts where a set is. A threshold on it is one number in the ladder's unit
/// ([`CheckLadder::sizes`]: semitones of cutoff). The resonance's and the fine tuning's staircases are not played by a
/// drill yet: a drill names its game, not a control.
pub fn check_staircase() -> &'static CheckLadder {
    check_ladder(CHECK[0].moves[0].control).expect("the set's control has a staircase (tested)")
}

/// **The pairs of parameters that are easily confused** (docs/ear.md, "The drill player": attack/decay, room/decay),
/// as addresses on the games' base: the workout composer mixes two of a pair only after each was met alone. A pair
/// whose control is in no game's pool yet (the decay, the reverb) is listed all the same, so it holds the moment a
/// ladder asks it.
pub const CONFUSABLE: [(&str, &str); 2] = [(ATTACK, DECAY), ("reverb1.room", "reverb1.decay")];

/// [`CONFUSABLE`] as Review skill keys (`adsr.attack`, `adsr.decay`), which is what the composer's catalogue takes.
pub fn confusable_skills() -> Vec<(String, String)> {
    let base = super::params::base();
    let skill = |control: &str| {
        let addr = control.parse().ok()?;
        super::question::control_skill(&base, &addr)
    };
    CONFUSABLE
        .iter()
        .filter_map(|(a, b)| Some((skill(a)?, skill(b)?)))
        .collect()
}

/// A parameter step `sound/1` cannot rule on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotMeasured {
    /// The control, as a parameter address on the base.
    pub control: &'static str,
    /// Which of its steps, and why `sound/1` cannot say.
    pub reason: &'static str,
    /// Whether Spot the change still asks it, by parameter steps (a listening review judges those items); `false`
    /// when it is in no game.
    pub asked: bool,
}

/// **The *not measured* list:** every step of an observable Basic-tier parameter of the base that `sound/1` cannot
/// rule on through the held note, each with its reason (measured 2026-11-29; docs/ear.md has the numbers).
/// `ear-check` lists pairs with these controls apart and never counts them as audible or inaudible.
pub const NOT_MEASURED: [NotMeasured; 3] = [
    NotMeasured {
        control: ATTACK,
        reason: "an attack: the spectrum pooled over the held note carries no onset shape (0.1 JND at 100 ms, 1.9 at 1.2 s)",
        asked: true,
    },
    NotMeasured {
        control: SUSTAIN,
        reason: "a sustain level: clips are compared at one loudness (under 0.5 JND down to 20 %; only 0 % reads, 4.2)",
        asked: true,
    },
    NotMeasured {
        control: DECAY,
        reason: "a decay time above a 70 % sustain: it shapes 3 dB of level and no spectrum (0.4 JND at most, at any step)",
        asked: false,
    },
];

/// Why `sound/1` cannot rule on `control`'s steps, if it cannot.
pub fn not_measured(control: &str) -> Option<&'static NotMeasured> {
    NOT_MEASURED.iter().find(|n| n.control == control)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calibrate::Curve;
    use crate::ear::params::{self, top_level};
    use crate::priors::jnd;
    use enth_patch::ParamAddr;

    fn levels(game: u8) -> Vec<ParamLevel> {
        (1..=top_level(game))
            .map(|l| level(game, l).unwrap())
            .collect()
    }

    #[test]
    fn the_ladders_have_their_levels() {
        assert_eq!(top_level(SPOT_THE_CHANGE), 7);
        assert_eq!(top_level(DIAL_IT_IN), 5);
        assert_eq!(top_level(EAR_CHECK), 1);
        assert_eq!(level(SPOT_THE_CHANGE, 0), None);
        assert_eq!(level(SPOT_THE_CHANGE, 8), None);
        assert_eq!(level(4, 1), None);
    }

    /// Every move names an observable control of the base, a number moves a way that stays in range by its whole
    /// distance, and a discrete control's values are its own and not the base's.
    #[test]
    fn every_move_is_playable_on_the_base() {
        let base = params::base();
        let mask = crate::random::observable(&base, params::phrase());
        for game in [SPOT_THE_CHANGE, DIAL_IT_IN, EAR_CHECK] {
            for (i, lvl) in levels(game).iter().enumerate() {
                let at = format!("game {game} level {}", i + 1);
                assert!(lvl.moves.len() >= usize::from(lvl.options), "{at}");
                for m in lvl.moves {
                    let addr: ParamAddr = m.control.parse().unwrap();
                    let spec = base
                        .spec(&addr)
                        .unwrap_or_else(|| panic!("{at}: {}", m.control));
                    assert!(mask.is_observable(&addr), "{at}: {} is heard", m.control);
                    assert_eq!(
                        lvl.moves.iter().filter(|o| o.control == m.control).count(),
                        1,
                        "{at}: {} once",
                        m.control
                    );
                    if spec.is_discrete() {
                        assert!(
                            !m.to.is_empty() && m.up == 0 && m.down == 0,
                            "{at}: {}",
                            m.control
                        );
                    } else {
                        assert!(m.to.is_empty() && m.up + m.down > 0, "{at}: {}", m.control);
                        // At least one parameter step: a v2 draw forces a smaller one away.
                        for t in [m.up, m.down] {
                            assert!(t == 0 || t >= 10, "{at}: {} moves {t} tenths", m.control);
                        }
                        let _ = jnd(spec);
                    }
                }
            }
        }
    }

    /// Every item of every level draws, for many seeds, and every option of a Spot the change item has its
    /// counterfactual.
    #[test]
    fn every_level_draws() {
        for game in [SPOT_THE_CHANGE, DIAL_IT_IN, EAR_CHECK] {
            for l in 1..=top_level(game) {
                for seed in 0..40_u64 {
                    let spec = crate::v3::EarSpec {
                        game,
                        generator: 1,
                        level: l,
                        seed: seed * 7919,
                        count: 4,
                    };
                    for index in 0..4 {
                        match game {
                            SPOT_THE_CHANGE => {
                                let item = params::spot_the_change(&spec, index).unwrap();
                                for o in 0..item.options.len() as u8 {
                                    let d = params::spot_option_draw(&spec, index, o)
                                        .unwrap_or_else(|e| {
                                            panic!("L{l} seed {seed} item {index} option {o}: {e}")
                                        });
                                    assert_eq!(o == item.key, d == item.draw);
                                }
                            }
                            DIAL_IT_IN => {
                                params::dial_it_in(&spec, index).unwrap();
                            }
                            _ => {
                                params::ear_check(&spec, index).unwrap();
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dial_it_in_pass_marks_are_the_tolerances_on_the_curve() {
        let marks: Vec<u8> = levels(DIAL_IT_IN).iter().map(|l| l.pass_mark).collect();
        let want: Vec<u8> = DIAL_TOLERANCE
            .iter()
            .map(|z| Curve::SOUND_V1.percent(*z).round() as u8)
            .collect();
        assert_eq!(marks, want);
        assert!(DIAL_TOLERANCE.windows(2).all(|w| w[1] < w[0]), "it narrows");
    }

    /// The *not measured* controls: never in Dial it in or Ear check, in Spot the change only from level 3 and only
    /// when the list says they are asked; level 1 of every game moves measured controls only.
    #[test]
    fn not_measured_controls_stay_out_of_the_scored_games() {
        for n in &NOT_MEASURED {
            for game in [DIAL_IT_IN, EAR_CHECK] {
                assert!(
                    levels(game)
                        .iter()
                        .all(|l| l.pool().all(|c| c != n.control)),
                    "{} in game {game}",
                    n.control
                );
            }
            assert!(check_ladder(n.control).is_none(), "{}", n.control);
            let asked: Vec<usize> = levels(SPOT_THE_CHANGE)
                .iter()
                .enumerate()
                .filter(|(_, l)| l.pool().any(|c| c == n.control))
                .map(|(i, _)| i + 1)
                .collect();
            assert_eq!(!asked.is_empty(), n.asked, "{}", n.control);
            assert!(asked.iter().all(|l| *l >= 3), "{}: {asked:?}", n.control);
        }
    }

    /// Coverage (GR4): every observable Basic-tier parameter of the base is in a pool of game 1 or 2, or on the
    /// *not measured* list. The pools are the starter's own parameters: nothing of a kind the starter lacks.
    #[test]
    fn every_observable_basic_parameter_is_in_a_pool_or_listed() {
        let base = params::base();
        let mask = crate::random::observable(&base, params::phrase());
        let pooled: Vec<&str> = [SPOT_THE_CHANGE, DIAL_IT_IN]
            .iter()
            .flat_map(|g| levels(*g))
            .flat_map(|l| l.moves.iter().map(|m| m.control))
            .collect();
        let mut seen = 0;
        for (_, inst) in base.modules() {
            for spec in inst.kind.params() {
                if spec.learn.tier != enth_params::Tier::Basic {
                    continue;
                }
                let text = format!("{}.{}", inst.id, spec.key);
                let addr: ParamAddr = text.parse().unwrap();
                if !mask.is_observable(&addr) {
                    continue;
                }
                seen += 1;
                assert!(
                    pooled.contains(&text.as_str()) || not_measured(&text).is_some(),
                    "{text} is in no pool and not listed"
                );
            }
        }
        assert_eq!(seen, 10, "the starter's observable Basic-tier parameters");
        for c in pooled {
            let addr: ParamAddr = c.parse().unwrap();
            assert_eq!(
                base.spec(&addr).map(|s| s.learn.tier),
                Some(enth_params::Tier::Basic),
                "{c} is a Basic-tier parameter of the starter"
            );
        }
    }

    #[test]
    fn check_ladders_are_rungs_in_one_direction() {
        let base = params::base();
        for l in &CHECK_LADDERS {
            assert!(l.rungs() >= 4, "{}: at least four rungs", l.control);
            assert_eq!(l.tenths.len(), l.sizes.len(), "{}", l.control);
            assert!(l.tenths.windows(2).all(|w| w[1] < w[0]), "{}", l.control);
            assert!(l.sizes.windows(2).all(|w| w[1] < w[0]), "{}", l.control);
            assert!(
                *l.tenths.last().unwrap() >= 10,
                "{}: a step at least",
                l.control
            );
            let addr: ParamAddr = l.control.parse().unwrap();
            let spec = crate::v3::EarSpec {
                game: EAR_CHECK,
                generator: 1,
                level: 1,
                seed: 3,
                count: 1,
            };
            let from = base.value(&addr).unwrap();
            for rung in 1..=l.rungs() {
                let t = params::ear_check_rung(&addr, rung, &spec, 0)
                    .unwrap_or_else(|e| panic!("{} rung {rung}: {e}", l.control));
                let to = t
                    .draw
                    .draw(&base, params::phrase())
                    .unwrap()
                    .patch
                    .value(&addr)
                    .unwrap();
                assert_eq!(to > from, l.up, "{} rung {rung}", l.control);
                let want = f64::from(l.tenths[usize::from(rung) - 1]) / 10.0;
                assert!(
                    (t.steps - want).abs() <= 0.1,
                    "{} rung {rung}: {}",
                    l.control,
                    t.steps
                );
            }
            assert!(params::ear_check_rung(&addr, l.rungs() + 1, &spec, 0).is_err());
            assert!(params::ear_check_rung(&addr, 0, &spec, 0).is_err());
        }
        // Ear check's one level starts on the first rung of its control's ladder.
        let start = level(EAR_CHECK, 1).unwrap().moves[0];
        let ladder = check_ladder(start.control).unwrap();
        assert_eq!(Some(start), ladder.rung_move(1));
    }
}
