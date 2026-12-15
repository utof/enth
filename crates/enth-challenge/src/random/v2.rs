//! **Owner: lane PRI** (S2b, freeze F1b; docs/phase-s2b.md). Template 1 and the priors v2 table: what the `ds2`
//! sampler draws for the next sound-to-patch model, and so what layout 2 labels.
//!
//! Nothing here draws, renders or is wired into a challenge code. Generator v1, its table, template 0 and
//! [`start`](super::start) are untouched: `start(1)` still fails, and a [`RandomSpec`](crate::spec::RandomSpec)
//! cannot name template 1. This module is **a table and a start patch**; lane DS2's sampler
//! (`tools/datagen/src/ds2/`) executes the draws and lane LAY's layout 2 reads the lists.
//!
//! # What is here
//!
//! - **Template 1** ([`template`], `starter-v2.patch.json`): template 0's ten modules, value for value, plus seven
//!   S2a modules: `wt1`, `comb1`, `formant1`, `dist1`, `ott1` and `chorus1` switched off, and `mseg1` on and
//!   unrouted (as `env2` and the LFOs are in template 0). The chains are `filter1` → `comb1` → `formant1` →
//!   `dist1` and `ott1` → `chorus1` → `comp1` → `reverb1`. Every new parameter sits at its catalogue default,
//!   except `mseg1.sync`, which is off: the data has no tempo, so the MSEG's length is `length` in milliseconds.
//! - **The kinds' rates** ([`KINDS`]): how often each new module is on in the sampler's `v2` source.
//! - **The drawn parameters** ([`PARAMS`]): for each, the range the `uniform` source covers, the prior of the `v2`
//!   source, the gate under which it is drawn, and the reason. **The label space is exactly these addresses**, the
//!   route cells ([`CELLS`], [`AUDIO_CELLS`]) and the six structure switches, after generator v1's own.
//! - **The gauges** ([`GAUGES`]): parameters fixed at the template's value so that one sound has one label.
//! - **The cross-parameter rules** ([`RULES`]): what a draw must also obey (an OTT's two amounts, a formant pair,
//!   the MSEG's shape, an LFO's start phase, the key-dependent caps).
//! - **The tempo grid** ([`TEMPOS`], [`Division`], [`grid_hz`], [`grid_ms`]) and **the MSEG shapes** ([`FAMILIES`],
//!   [`mseg_shape`]).
//!
//! The whole table as text is `priors-v2.txt` ([`table_text`]), and what it reads from the catalogue is
//! `catalogue-v2.txt`; both are pinned by this module's tests. **After F3m a change to either is `ds2` version 2 or
//! layout 3**, never an edit of the pin.
//!
//! # How the rates were set
//!
//! The training pool is about half `ds1` (every new module off) and half `ds2`, and `ds2` is 60 % `v2`, 25 %
//! perturbed anchors and 15 % uniform (each switch 50 %). So for a rate `w` wanted over the whole pool, `ds2` needs
//! `2w`, and the `v2` source needs `p = (2w − 0.25·a − 0.15·0.5) / 0.6`, where `a` is the share of the 15 anchors
//! that have the kind ([`Kind::anchors`] of 15). [`Kind::percent`] is that `p`, rounded (for `mseg1`, which has no
//! switch, the uniform source's term is 0.15·0.59: `ds1`'s 12 % per route cell routes it in about 59 %). The six
//! switches are drawn
//! independently, each from its own keyed stream, and are **not** reshaped to a count table: the `ds1` half
//! already supplies the samples with no new module, and independent streams keep one kind's draw from moving
//! another's.

use enth_patch::Patch;

/// Template 1's id: what layout 2's first line names (`generator 2 template 1`).
pub const TEMPLATE: u8 = 1;

/// The priors v2 table's id ("generator 2"): the draw table, not a playable generator.
pub const GENERATOR: u16 = 2;

/// Template 1, frozen at F1b. A separate file from `starter-v1.patch.json`, which stays byte for byte.
const STARTER_V2: &str = include_str!("starter-v2.patch.json");

/// Template 1's start patch.
///
/// # Panics
/// If the frozen file does not load (`template_1_is_pinned_and_valid` fails first).
pub fn template() -> Patch {
    enth_patch::file::load(STARTER_V2)
        .expect("the frozen template 1 loads (tested)")
        .patch
}

/// The modules template 1 adds to template 0, in file order.
pub const NEW_MODULES: [&str; 7] = [
    "wt1", "comb1", "formant1", "dist1", "ott1", "chorus1", "mseg1",
];

// ---------------------------------------------------------------------------------------------------------------
// The kinds' rates
// ---------------------------------------------------------------------------------------------------------------

/// One new kind's rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    /// The module in template 1.
    pub id: &'static str,
    /// Whether the rate is the module's switch (`false`: `mseg1`, which is always on and counts when routed).
    pub switch: bool,
    /// The rate wanted over the whole training pool, in percent.
    pub wanted: u8,
    /// How many of the 15 anchors have the kind (an estimate until `ds2 anchors` runs).
    pub anchors: u8,
    /// The rate in the sampler's `v2` source, in percent (see the [module docs](self)).
    pub percent: u8,
    /// Why this rate.
    pub reason: &'static str,
}

/// The rate of each new kind. The `uniform` source draws every switch at 50 %.
pub const KINDS: [Kind; 7] = [
    Kind {
        id: "dist1",
        switch: true,
        wanted: 22,
        anchors: 4,
        percent: 50,
        reason: "the commonest S2a module: nine of report 04's ten sketches and all four create templates distort",
    },
    Kind {
        id: "wt1",
        switch: true,
        wanted: 20,
        anchors: 2,
        percent: 48,
        reason: "the only source of FM, AM, warps and unison; it carries 29 entries and four audio cells, the most to learn",
    },
    Kind {
        id: "ott1",
        switch: true,
        wanted: 16,
        anchors: 2,
        percent: 35,
        reason: "six of the ten sketches end in OTT; rarer than distortion outside bass music",
    },
    Kind {
        id: "mseg1",
        switch: false,
        wanted: 14,
        anchors: 1,
        percent: 29,
        reason: "33 entries behind one source; routed often enough to learn shapes, less often than an LFO or env2",
    },
    Kind {
        id: "chorus1",
        switch: true,
        wanted: 13,
        anchors: 0,
        percent: 31,
        reason: "one or two sketches; heard in a mono clip only through its comb and pitch wobble. Raised from 18 % (wanted 10, one anchor estimated; `ds2 anchors` counts none) after the F3m bench: with the audibility flag on both measures only a third of the drawn choruses are heard (6.4 % kept and heard against 20 % wanted), so the rate rises and its mix and depth priors keep to the audible part (the F3m judge's S3)",
    },
    Kind {
        id: "comb1",
        switch: true,
        wanted: 9,
        anchors: 0,
        percent: 18,
        reason: "two sketches; no anchor has it, so the v2 source carries all of it",
    },
    Kind {
        id: "formant1",
        switch: true,
        wanted: 9,
        anchors: 1,
        percent: 15,
        reason: "two sketches; a vowel filter is easily confused with a band-pass, so it stays the rarest",
    },
];

// ---------------------------------------------------------------------------------------------------------------
// The tempo grid
// ---------------------------------------------------------------------------------------------------------------

/// The tempos a grid speed is drawn at, with weights (they sum to 100). The render itself has no tempo: every
/// `sync` is off and the engine's default 140 BPM is read by nothing.
pub const TEMPOS: [(u16, u32); 10] = [
    (140, 20),
    (174, 15),
    (128, 15),
    (120, 12),
    (100, 8),
    (150, 8),
    (110, 6),
    (160, 6),
    (70, 5),
    (87, 5),
];

/// A note division: its key (the catalogue's `Beats` key) and its length in sixths of a sixteenth note (a
/// quarter is 24), so dotted and triplet lengths are whole numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Division {
    /// The catalogue's `Beats` key for this length.
    pub key: &'static str,
    /// Its length; a quarter note is 24.
    pub ticks: u16,
}

const fn division(key: &'static str, ticks: u16) -> Division {
    Division { key, ticks }
}

/// The divisions an LFO's cycle or an MSEG's length takes, a sixteenth triplet to a bar, weighted towards
/// quarters, eighths and sixteenths (the weights sum to 100).
pub const DIVISIONS: [(Division, u32); 10] = [
    (division("eighth", 12), 22),
    (division("quarter", 24), 22),
    (division("sixteenth", 6), 18),
    (division("half", 48), 8),
    (division("bar", 96), 8),
    (division("eighth_triplet", 8), 6),
    (division("eighth_dotted", 18), 5),
    (division("quarter_triplet", 16), 4),
    (division("quarter_dotted", 36), 4),
    (division("sixteenth_triplet", 4), 3),
];

/// The divisions a chorus sweep takes: slower, a quarter to four bars (the weights sum to 100).
pub const SLOW_DIVISIONS: [(Division, u32); 6] = [
    (division("bar", 96), 30),
    (division("two_bars", 192), 25),
    (division("half", 48), 20),
    (division("four_bars", 384), 10),
    (division("quarter", 24), 10),
    (division("bar_dotted", 144), 5),
];

/// The length of one `division` at `bpm`, in milliseconds: `60 000 / bpm · ticks / 24`, in `f64`.
pub fn grid_ms(bpm: u16, division: Division) -> f64 {
    60_000.0 / f64::from(bpm) * f64::from(division.ticks) / 24.0
}

/// The speed of one cycle per `division` at `bpm`, in Hz: `1000 /` [`grid_ms`]. An eighth at 140 BPM is 4.667 Hz.
pub fn grid_hz(bpm: u16, division: Division) -> f64 {
    1000.0 / grid_ms(bpm, division)
}

/// Which divisions a [`Prior::Grid`] draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grid {
    /// [`DIVISIONS`], as a speed in Hz ([`grid_hz`]).
    Hz,
    /// [`SLOW_DIVISIONS`], as a speed in Hz.
    SlowHz,
    /// [`DIVISIONS`], as a length in ms ([`grid_ms`]).
    Ms,
}

// ---------------------------------------------------------------------------------------------------------------
// The drawn parameters
// ---------------------------------------------------------------------------------------------------------------

/// What the `uniform` source covers, and the bounds no draw leaves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    /// Between two plain values, uniform in the parameter's normalised scale.
    Span(f32, f32),
    /// Whole numbers between two plain values, each equally likely (semitones, the unison count, the points).
    Whole(i16, i16),
    /// One of these plain values, each equally likely (enum item indices, toggles, quarter turns in degrees).
    Values(&'static [f32]),
}

/// The prior of the `v2` source: how a value is drawn when the draw is "musical". Every value a prior gives lies
/// inside the entry's [`Range`] (tested).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prior {
    /// Uniform between two plain values, in plain units.
    Linear(f32, f32),
    /// Log-uniform between two plain values.
    Log(f32, f32),
    /// A weighted choice of plain values (the weights sum to 100).
    Pick(&'static [(f32, u32)]),
    /// Exactly `value` with `percent` %, otherwise `otherwise`.
    Mostly {
        /// The usual value (the neutral setting).
        value: f32,
        /// How often, in percent.
        percent: u8,
        /// The draw the rest of the time.
        otherwise: &'static Prior,
    },
    /// A magnitude with a sign: negative with `negative` %.
    Signed {
        /// How often the value is negative, in percent.
        negative: u8,
        /// The magnitude's draw.
        magnitude: &'static Prior,
    },
    /// A grid speed with `percent` %: a tempo from [`TEMPOS`] and a division from the grid's list, by their
    /// weights. Otherwise, or when the grid value falls outside the entry's range, `otherwise`.
    Grid {
        /// Which divisions, and Hz or ms.
        grid: Grid,
        /// How often the grid is used, in percent.
        percent: u8,
        /// The free draw.
        otherwise: &'static Prior,
    },
    /// A draw that depends on another parameter's current value (an enum item index): the first matching case.
    By {
        /// The parameter looked at.
        addr: &'static str,
        /// (item index, the draw) pairs.
        cases: &'static [(f32, Prior)],
        /// The draw for any other item.
        otherwise: &'static Prior,
    },
    /// One of [`VOWELS`], equally likely, this formant (0 or 1) moved by a log-uniform factor within ±2 semitones.
    Vowel(usize),
    /// From the MSEG's shape ([`FAMILIES`], [`mseg_shape`]): the points, their times, levels and curves are one
    /// draw.
    Shape,
    /// Generator v1's own prior for this address (`priors::v1`), unchanged.
    V1,
}

/// When a parameter is drawn. Outside its gate it keeps the template's value, and lane MSK's mask hides it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gate {
    /// Whenever its module is on.
    On,
    /// When its module is on and the parameter at `addr` is one of `items`.
    Item {
        /// The parameter looked at.
        addr: &'static str,
        /// The item indices (or whole values) that open the gate.
        items: &'static [f32],
    },
    /// When its module is on and the whole-number parameter at `addr` is at least `min`.
    AtLeast {
        /// The parameter looked at.
        addr: &'static str,
        /// The least value that opens the gate.
        min: i16,
    },
    /// When an audio route ends on `dst`.
    AudioInto(&'static str),
    /// When a modulation route leaves this parameter's module (an MSEG or an LFO that does something).
    Routed,
    /// When `src` has an audio route into `dst`: an old parameter redrawn because its module is now an FM operator.
    Operator {
        /// The source generator.
        src: &'static str,
        /// The audio destination.
        dst: &'static str,
    },
}

/// A lower ceiling on high notes: when the sounding pitch (the played key plus `wt1.semi`) is above MIDI
/// `above`, no draw exceeds `max`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cap {
    /// The MIDI pitch above which the cap holds (72 is C5).
    pub above: u8,
    /// The ceiling there.
    pub max: f32,
}

/// One drawn parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Param {
    /// Its address in template 1.
    pub addr: &'static str,
    /// Whether generator v1 already draws it (then layout 1 has its entry, and this row only changes its prior
    /// under [`Param::gate`]); `false` for the appended label space.
    pub old: bool,
    /// The `uniform` source's range and every draw's bounds.
    pub range: Range,
    /// The `v2` source's prior.
    pub prior: Prior,
    /// When it is drawn.
    pub gate: Gate,
    /// A key-dependent ceiling.
    pub cap: Option<Cap>,
    /// Why this range and this prior.
    pub reason: &'static str,
}

const fn param(
    addr: &'static str,
    range: Range,
    prior: Prior,
    gate: Gate,
    reason: &'static str,
) -> Param {
    Param {
        addr,
        old: false,
        range,
        prior,
        gate,
        cap: None,
        reason,
    }
}

impl Param {
    const fn capped(mut self, above: u8, max: f32) -> Param {
        self.cap = Some(Cap { above, max });
        self
    }

    const fn old(mut self) -> Param {
        self.old = true;
        self
    }
}

/// Report 04's vowel table (docs/dsp/formant.md, "Peaks on report 04's vowels"): F1 and F2 in Hz for i, e, a, ɑ, o
/// and u.
pub const VOWELS: [(&str, [f32; 2]); 6] = [
    ("i", [240.0, 2400.0]),
    ("e", [390.0, 2300.0]),
    ("a", [850.0, 1610.0]),
    ("open_a", [750.0, 940.0]),
    ("o", [360.0, 640.0]),
    ("u", [250.0, 595.0]),
];

/// The semitone range of the vowel jitter (each formant moves by a log-uniform factor within ± this).
pub const VOWEL_JITTER_ST: f32 = 2.0;

// Shared pieces of the priors.
const MIX_RANGE: Range = Range::Span(20.0, 100.0);
const MIX_REASON: &str = "below 20 % the module is nearly off and its other labels are noise";
const OPEN_HALF: Prior = Prior::Linear(40.0, 100.0);
const PITCH_ITEMS: &[(f32, u32)] = &[
    (0.0, 55),
    (-12.0, 15),
    (12.0, 12),
    (7.0, 6),
    (19.0, 4),
    (24.0, 4),
    (-24.0, 4),
];
const COMB_ITEMS: &[(f32, u32)] = &[
    (0.0, 40),
    (12.0, 20),
    (19.0, 18),
    (7.0, 10),
    (24.0, 7),
    (5.0, 5),
];
/// The FM ratios of a modulator, as semitones above the carrier: 1:1, 2:1, 3:1, 4:1, 1:2 and 3:2.
const RATIO_ITEMS: &[(f32, u32)] = &[
    (0.0, 40),
    (12.0, 25),
    (19.0, 12),
    (24.0, 10),
    (-12.0, 8),
    (7.0, 5),
];
const FINE_OFF: Prior = Prior::Signed {
    negative: 50,
    magnitude: &Prior::Linear(3.0, 20.0),
};
const AM_REST: Prior = Prior::Mostly {
    value: 0.0,
    percent: 60,
    otherwise: &Prior::Linear(0.0, 100.0),
};
const WARP_SIGNED: Prior = Prior::Signed {
    negative: 40,
    magnitude: &Prior::Linear(15.0, 90.0),
};
const WARP_UNSIGNED: Prior = Prior::Linear(15.0, 90.0);
const QUIET_FEEDBACK: Prior = Prior::Mostly {
    value: 0.0,
    percent: 80,
    otherwise: &Prior::Linear(5.0, 40.0),
};
const FLANGE_FEEDBACK: Prior = Prior::Signed {
    negative: 30,
    magnitude: &Prior::Linear(30.0, 80.0),
};
const PHASE_HALF: Prior = Prior::Pick(&[(0.0, 65), (90.0, 35)]);
const PHASE_FULL: Prior = Prior::Pick(&[(0.0, 55), (90.0, 15), (180.0, 15), (270.0, 15)]);
const PHASES: Range = Range::Values(&[0.0, 90.0, 180.0, 270.0]);
const PHASE_REASON: &str = "where in the cycle a note starts decides a wobble (the Wobble Machine anchor moved 0.775 nepers in ds1 for lack of it); quarter turns make it a choice, so no circular loss; a sine, triangle or square draws only 0 and 90 degrees, because 180 and 270 are the same sound as a negated depth (rule lfo-phase)";
const ONE_SHOT_REASON: &str =
    "an LFO that plays one cycle is an envelope shape; rare in presets, so 10 %";
const LFO_RATE_REASON: &str = "half on the tempo grid, because a synced LFO and a free one at the same speed are one sound and the model predicts Hz; otherwise generator v1's draw by destination. The range is v1's";
const POINT_REASON: &str =
    "drawn with the MSEG's shape (rule mseg-shape); beyond `points` it keeps the template's value";

macro_rules! point {
    ($time:literal, $level:literal, $curve:literal, $n:literal) => {
        [
            param(
                $time,
                Range::Span(0.0, 100.0),
                Prior::Shape,
                Gate::AtLeast {
                    addr: "mseg1.points",
                    min: $n,
                },
                POINT_REASON,
            ),
            param(
                $level,
                Range::Span(0.0, 100.0),
                Prior::Shape,
                Gate::AtLeast {
                    addr: "mseg1.points",
                    min: $n,
                },
                POINT_REASON,
            ),
            param(
                $curve,
                Range::Span(-100.0, 100.0),
                Prior::Shape,
                Gate::AtLeast {
                    addr: "mseg1.points",
                    min: $n + 1,
                },
                "the bend of the segment leaving this point; the last live point's curve bends nothing and is not drawn",
            ),
        ]
    };
}

/// Point 1 is live in every shape (the fewest points are 2), and its time is a gauge at 0.
const POINT_1: [Param; 2] = [
    param(
        "mseg1.level1",
        Range::Span(0.0, 100.0),
        Prior::Shape,
        Gate::Routed,
        POINT_REASON,
    ),
    param(
        "mseg1.curve1",
        Range::Span(-100.0, 100.0),
        Prior::Shape,
        Gate::Routed,
        "the bend of the first segment, drawn with the MSEG's shape (rule mseg-shape)",
    ),
];

const POINTS: [[Param; 3]; 7] = [
    point!("mseg1.time2", "mseg1.level2", "mseg1.curve2", 2),
    point!("mseg1.time3", "mseg1.level3", "mseg1.curve3", 3),
    point!("mseg1.time4", "mseg1.level4", "mseg1.curve4", 4),
    point!("mseg1.time5", "mseg1.level5", "mseg1.curve5", 5),
    point!("mseg1.time6", "mseg1.level6", "mseg1.curve6", 6),
    point!("mseg1.time7", "mseg1.level7", "mseg1.curve7", 7),
    point!("mseg1.time8", "mseg1.level8", "mseg1.curve8", 8),
];

/// Every parameter the priors v2 table draws beyond generator v1's own table, and the old ones it redraws
/// ([`Param::old`]): 59 continuous entries and 11 choices appended to layout 1, and five old rows. `mseg1.time1`
/// and `mseg1.curve8` are not here: they are never drawn ([gauges](GAUGES)).
pub const PARAMS: [Param; 75] = [
    // --- wt1: 10 continuous, 3 choices ---
    param(
        "wt1.table",
        Range::Values(&[0.0, 1.0, 2.0, 3.0, 4.0]),
        Prior::Pick(&[(0.0, 40), (1.0, 20), (3.0, 15), (4.0, 15), (2.0, 10)]),
        Gate::On,
        "basic first: its first frame is the sine an FM carrier wants, and it is the osc's own table; the others share the rest",
    ),
    param(
        "wt1.position",
        Range::Span(0.0, 100.0),
        Prior::Linear(0.0, 100.0),
        Gate::On,
        "every frame of a table is a usable timbre, so the prior is flat, as generator v1's osc position is",
    ),
    param(
        "wt1.warp",
        Range::Values(&[0.0, 1.0, 2.0, 3.0, 4.0, 5.0]),
        Prior::Pick(&[(0.0, 70), (1.0, 8), (4.0, 7), (2.0, 6), (3.0, 5), (5.0, 4)]),
        Gate::On,
        "a warp is a special effect: on in 30 %, as the S2b note proposed; sync and bend are the commonest in bass patches",
    ),
    param(
        "wt1.warp_amount",
        Range::Span(-100.0, 100.0),
        Prior::By {
            addr: "wt1.warp",
            cases: &[(4.0, WARP_UNSIGNED), (5.0, WARP_UNSIGNED)],
            otherwise: &WARP_SIGNED,
        },
        Gate::Item {
            addr: "wt1.warp",
            items: &[1.0, 2.0, 3.0, 4.0, 5.0],
        },
        "at 0 every warp is the identity, so a warp that is on is drawn at least 10 % away (rule warp-amount); sync and quantize read only the magnitude, so their sign is a gauge and stays positive",
    ),
    param(
        "wt1.semi",
        Range::Whole(-24, 24),
        Prior::Pick(PITCH_ITEMS),
        Gate::On,
        "whole semitones only, within two octaves: the search research found pitch axes need discrete, bounded values (octave errors on 17 of 30 targets); intervals as generator v1's oscillators. It joins the told-key rule",
    ),
    param(
        "wt1.fine",
        Range::Span(-50.0, 50.0),
        Prior::Mostly {
            value: 0.0,
            percent: 60,
            otherwise: &FINE_OFF,
        },
        Gate::On,
        "within half a semitone, so a pitch has one (semi, fine) label; a few cents against osc1 or an FM modulator is the slow churn, and 0 is the commonest",
    ),
    param(
        "wt1.level",
        Range::Span(5.0, 100.0),
        Prior::Linear(40.0, 100.0),
        Gate::On,
        "a carrier that is on is meant to be heard; the floor is generator v1's level floor",
    ),
    param(
        "wt1.pm_index",
        Range::Span(0.0, 6.0),
        Prior::Linear(0.5, 4.0),
        Gate::AudioInto("wt1.pm"),
        "the FM amount: 1 is gentle, 5 a growl; above 6 everything is noise. Without a PM route it does nothing and is not drawn. Above C5 an index over 2.5 aliases (docs/dsp/wt.md, Limitations)",
    )
    .capped(72, 2.5),
    param(
        "wt1.am",
        Range::Span(0.0, 100.0),
        Prior::Mostly {
            value: 100.0,
            percent: 50,
            otherwise: &AM_REST,
        },
        Gate::AudioInto("wt1.am"),
        "100 is AM and 0 is ring modulation, the two named settings; without an AM route it is a second level knob, so it is a gauge and not drawn",
    ),
    param(
        "wt1.feedback",
        Range::Span(0.0, 70.0),
        Prior::Mostly {
            value: 0.0,
            percent: 70,
            otherwise: &Prior::Linear(10.0, 60.0),
        },
        Gate::On,
        "on in 30 %; above 70 % it is a noisy edge, and above C5 more than 50 % aliases (docs/dsp/wt.md, Limitations)",
    )
    .capped(72, 50.0),
    param(
        "wt1.unison",
        Range::Whole(1, 8),
        Prior::Pick(&[
            (1.0, 70),
            (2.0, 8),
            (3.0, 8),
            (4.0, 6),
            (7.0, 5),
            (5.0, 2),
            (8.0, 1),
        ]),
        Gate::On,
        "more than one copy in 30 %, weighted to 2, 3, 4 and 7 (a reese, a three-voice bass, a supersaw), as the S2b note proposed",
    ),
    param(
        "wt1.detune",
        Range::Span(5.0, 50.0),
        Prior::Linear(8.0, 35.0),
        Gate::AtLeast {
            addr: "wt1.unison",
            min: 2,
        },
        "under 5 ct the copies do not beat inside a 2 s clip; over 50 ct they are a chord. With one copy it does nothing",
    ),
    param(
        "wt1.blend",
        Range::Span(0.0, 100.0),
        Prior::Linear(50.0, 100.0),
        Gate::AtLeast {
            addr: "wt1.unison",
            min: 3,
        },
        "the side copies' level; it does nothing with one or two copies (docs/dsp/wt.md, Limitations)",
    ),
    // --- dist1: 7 continuous, 1 choice ---
    param(
        "dist1.mode",
        Range::Values(&[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
        Prior::Pick(&[
            (0.0, 30),
            (1.0, 20),
            (2.0, 15),
            (3.0, 10),
            (5.0, 10),
            (6.0, 10),
            (4.0, 5),
        ]),
        Gate::On,
        "soft and hard clipping are in most recipes; the folds and the two digital modes are colours",
    ),
    param(
        "dist1.drive",
        Range::Span(0.0, 36.0),
        Prior::Linear(3.0, 24.0),
        Gate::On,
        "the top 12 dB of the catalogue's 48 all sound like a square; the templates use 8 to 18 dB",
    ),
    param(
        "dist1.bias",
        Range::Span(-60.0, 60.0),
        Prior::Mostly {
            value: 0.0,
            percent: 55,
            otherwise: &Prior::Signed {
                negative: 50,
                magnitude: &Prior::Linear(10.0, 60.0),
            },
        },
        Gate::On,
        "beyond 60 % the signal sits on one rail and thins out; most patches leave it at 0",
    ),
    param(
        "dist1.bits",
        Range::Span(2.0, 12.0),
        Prior::Linear(3.0, 10.0),
        Gate::Item {
            addr: "dist1.mode",
            items: &[5.0],
        },
        "only the bitcrusher reads it; above 12 bits it is clean, below 2 a buzz",
    ),
    param(
        "dist1.rate",
        Range::Span(500.0, 12_000.0),
        Prior::Log(1_000.0, 10_000.0),
        Gate::Item {
            addr: "dist1.mode",
            items: &[6.0],
        },
        "only the downsampler reads it; at or above the render's rate it is the identity, and the lowest render rate is 16 kHz, so the range stops at 12 kHz (the S2b note's 24 kHz would be unheard there)",
    ),
    param(
        "dist1.tone",
        Range::Span(1_000.0, 20_000.0),
        Prior::Mostly {
            value: 20_000.0,
            percent: 50,
            otherwise: &Prior::Log(1_500.0, 12_000.0),
        },
        Gate::On,
        "open (20 kHz) in half; below 1 kHz it is a second filter1",
    ),
    param(
        "dist1.keep_lows",
        Range::Span(20.0, 300.0),
        Prior::Mostly {
            value: 20.0,
            percent: 50,
            otherwise: &Prior::Log(60.0, 250.0),
        },
        Gate::On,
        "off (20 Hz) in half; the templates spare the sub at 120 and 200 Hz, and above 300 Hz little is left to distort on a bass",
    ),
    param(
        "dist1.mix",
        MIX_RANGE,
        Prior::Mostly {
            value: 100.0,
            percent: 60,
            otherwise: &Prior::Linear(30.0, 100.0),
        },
        Gate::On,
        MIX_REASON,
    ),
    // --- comb1: 4 continuous ---
    param(
        "comb1.semi",
        Range::Whole(-24, 24),
        Prior::Pick(COMB_ITEMS),
        Gate::On,
        "whole semitones from the played key (keytrack is fixed at 100 %): the teeth sit on harmonics at 0, 12, 19 and 24, which is where the search research puts a comb's basins. -12 is not a spike: with positive feedback its teeth fall on every harmonic, as 0's do, and it sounds like 0 (model input 0.006 nepers apart; the F3m judge's M5), so its weight went to 19",
    ),
    param(
        "comb1.feedback",
        Range::Span(-90.0, 90.0),
        Prior::Signed {
            negative: 25,
            magnitude: &Prior::Linear(40.0, 85.0),
        },
        Gate::On,
        "above 90 % the ring outlasts the clip; a comb that is on rings (the sketches use 60 and 70 %), and negative is the hollow variant",
    ),
    param(
        "comb1.damping",
        Range::Span(1_000.0, 20_000.0),
        Prior::Log(3_000.0, 16_000.0),
        Gate::On,
        "below 1 kHz the teeth are gone and the comb is a dull delay",
    ),
    param("comb1.mix", MIX_RANGE, OPEN_HALF, Gate::On, MIX_REASON),
    // --- formant1: 4 continuous ---
    param(
        "formant1.f1",
        Range::Span(100.0, 1_000.0),
        Prior::Vowel(0),
        Gate::On,
        "the catalogue's full range; the prior is report 04's vowel table with a little jitter, so vowels and the plane between them are both seen",
    ),
    param(
        "formant1.f2",
        Range::Span(400.0, 4_000.0),
        Prior::Vowel(1),
        Gate::On,
        "as f1; f2 is kept at least 1.2 times f1 (rule formant-order), as in every vowel",
    ),
    param(
        "formant1.resonance",
        Range::Span(10.0, 100.0),
        Prior::Linear(30.0, 80.0),
        Gate::On,
        "below about 25 % the peaks are humps that pull together (docs/dsp/formant.md); the floor keeps two peaks to label",
    ),
    param("formant1.mix", MIX_RANGE, OPEN_HALF, Gate::On, MIX_REASON),
    // --- ott1: 6 continuous ---
    param(
        "ott1.depth",
        Range::Span(10.0, 100.0),
        Prior::Linear(20.0, 80.0),
        Gate::On,
        "the intensity; under 10 % it is a band split and nothing else. The templates use 30 and 50 %",
    ),
    param(
        "ott1.time",
        Range::Span(30.0, 300.0),
        Prior::Mostly {
            value: 100.0,
            percent: 50,
            otherwise: &Prior::Log(30.0, 300.0),
        },
        Gate::On,
        "the reference timing in half; a third to three times covers the gritty and the smooth ends, and beyond that a 2 s clip cannot tell",
    ),
    param(
        "ott1.upward",
        Range::Span(0.0, 100.0),
        Prior::Mostly {
            value: 100.0,
            percent: 70,
            otherwise: &Prior::Linear(0.0, 100.0),
        },
        Gate::On,
        "each curve's gain is depth times this, so depth and the two amounts share one degree of freedom: the larger of upward and downward is always 100 (rule ott-balance) and depth carries the intensity",
    ),
    param(
        "ott1.downward",
        Range::Span(0.0, 100.0),
        Prior::Mostly {
            value: 100.0,
            percent: 70,
            otherwise: &Prior::Linear(0.0, 100.0),
        },
        Gate::On,
        "as upward (rule ott-balance)",
    ),
    param(
        "ott1.low_gain",
        Range::Span(-12.0, 12.0),
        Prior::Mostly {
            value: 0.0,
            percent: 50,
            otherwise: &Prior::Linear(-9.0, 9.0),
        },
        Gate::On,
        "the low band against the mid band, whose gain is a gauge at 0 dB; half the draws leave it flat",
    ),
    param(
        "ott1.high_gain",
        Range::Span(-12.0, 12.0),
        Prior::Mostly {
            value: 0.0,
            percent: 50,
            otherwise: &Prior::Linear(-9.0, 9.0),
        },
        Gate::On,
        "the high band against the mid band, as low_gain",
    ),
    // --- chorus1: 5 continuous, 1 choice ---
    param(
        "chorus1.mode",
        Range::Values(&[0.0, 1.0, 2.0]),
        Prior::Pick(&[(0.0, 50), (1.0, 25), (2.0, 25)]),
        Gate::On,
        "the plain chorus is the default and the commonest; the flanger is why chorus took the last effect slot",
    ),
    param(
        "chorus1.rate",
        Range::Span(0.05, 8.0),
        Prior::Grid {
            grid: Grid::SlowHz,
            percent: 50,
            otherwise: &Prior::Log(0.1, 3.0),
        },
        Gate::On,
        "half on the slow tempo grid (a sweep per bar or two), half free; under 0.05 Hz a 2 s clip sees a standing comb, over 8 Hz it is a vibrato",
    ),
    param(
        "chorus1.depth",
        Range::Span(10.0, 100.0),
        Prior::Linear(30.0, 70.0),
        Gate::On,
        "a share of the delay; under 10 % nothing moves, and under 30 % a mono 2 s clip rarely hears it (the F3m judge's S3)",
    ),
    param(
        "chorus1.delay",
        Range::Span(0.5, 25.0),
        Prior::By {
            addr: "chorus1.mode",
            cases: &[(2.0, Prior::Log(0.5, 5.0))],
            otherwise: &Prior::Log(5.0, 20.0),
        },
        Gate::On,
        "5 to 20 ms is a chorus and 0.5 to 5 ms a flanger (docs/dsp/chorus.md)",
    ),
    param(
        "chorus1.feedback",
        Range::Span(-80.0, 80.0),
        Prior::By {
            addr: "chorus1.mode",
            cases: &[(2.0, FLANGE_FEEDBACK)],
            otherwise: &QUIET_FEEDBACK,
        },
        Gate::On,
        "a flanger rings, a chorus mostly does not; beyond 80 % it whistles",
    ),
    param(
        "chorus1.mix",
        MIX_RANGE,
        Prior::Linear(50.0, 100.0),
        Gate::On,
        "below 20 % the module is nearly off and its other labels are noise; the prior starts at 50 % because a chorus under half wet is mostly unheard in a mono clip (the F3m judge's S3)",
    ),
    // --- mseg1: 24 continuous, 2 choices ---
    param(
        "mseg1.mode",
        Range::Values(&[0.0, 1.0, 2.0]),
        Prior::Pick(&[(0.0, 55), (1.0, 35), (2.0, 10)]),
        Gate::Routed,
        "a loop is a drawn LFO and a one-shot an envelope; the sustain loop holds at point 2 (both loop points stay at the template's 2)",
    ),
    param(
        "mseg1.length",
        Range::Span(50.0, 4_000.0),
        Prior::Grid {
            grid: Grid::Ms,
            percent: 50,
            otherwise: &Prior::Log(100.0, 2_000.0),
        },
        Gate::Routed,
        "half on the tempo grid, half free; the model hears 2 s, so the free draw stops there and the range at two passes of it (lane MSK measures where a longer shape goes unseen)",
    ),
    param(
        "mseg1.points",
        Range::Whole(2, 8),
        Prior::Shape,
        Gate::Routed,
        "8 of the 16 points are labelled; the count comes with the shape's family",
    ),
    POINT_1[0],
    POINT_1[1],
    POINTS[0][0],
    POINTS[0][1],
    POINTS[0][2],
    POINTS[1][0],
    POINTS[1][1],
    POINTS[1][2],
    POINTS[2][0],
    POINTS[2][1],
    POINTS[2][2],
    POINTS[3][0],
    POINTS[3][1],
    POINTS[3][2],
    POINTS[4][0],
    POINTS[4][1],
    POINTS[4][2],
    POINTS[5][0],
    POINTS[5][1],
    POINTS[5][2],
    POINTS[6][0],
    POINTS[6][1],
    // --- the LFOs' new entries: 4 choices ---
    param(
        "lfo1.phase",
        PHASES,
        Prior::By {
            addr: "lfo1.shape",
            cases: &[(2.0, PHASE_FULL), (3.0, PHASE_FULL)],
            otherwise: &PHASE_HALF,
        },
        Gate::Routed,
        PHASE_REASON,
    ),
    param(
        "lfo1.one_shot",
        Range::Values(&[0.0, 1.0]),
        Prior::Pick(&[(0.0, 90), (1.0, 10)]),
        Gate::Routed,
        ONE_SHOT_REASON,
    ),
    param(
        "lfo2.phase",
        PHASES,
        Prior::By {
            addr: "lfo2.shape",
            cases: &[(2.0, PHASE_FULL), (3.0, PHASE_FULL)],
            otherwise: &PHASE_HALF,
        },
        Gate::Routed,
        PHASE_REASON,
    ),
    param(
        "lfo2.one_shot",
        Range::Values(&[0.0, 1.0]),
        Prior::Pick(&[(0.0, 90), (1.0, 10)]),
        Gate::Routed,
        ONE_SHOT_REASON,
    ),
    // --- old parameters whose prior changes (layout 1 already has their entries) ---
    param(
        "lfo1.rate",
        Range::Span(0.25, 20.0),
        Prior::Grid {
            grid: Grid::Hz,
            percent: 50,
            otherwise: &Prior::V1,
        },
        Gate::Routed,
        LFO_RATE_REASON,
    )
    .old(),
    param(
        "lfo2.rate",
        Range::Span(0.25, 20.0),
        Prior::Grid {
            grid: Grid::Hz,
            percent: 50,
            otherwise: &Prior::V1,
        },
        Gate::Routed,
        LFO_RATE_REASON,
    )
    .old(),
    param(
        "osc2.semi",
        Range::Whole(-24, 24),
        Prior::Pick(RATIO_ITEMS),
        Gate::Operator {
            src: "osc2",
            dst: "wt1.pm",
        },
        "as a PM modulator its interval above the carrier is the FM ratio: drawn on low-order ratios (1:1, 2:1, 3:1, 4:1, 1:2, 3:2), relative to wt1.semi, because the loss has ridges at rational ratios and a search cannot cross them",
    )
    .old(),
    param(
        "osc2.wave",
        Range::Values(&[0.0, 1.0, 2.0, 3.0, 4.0]),
        Prior::Pick(&[(0.0, 70), (1.0, 20), (2.0, 10)]),
        Gate::Operator {
            src: "osc2",
            dst: "wt1.pm",
        },
        "an FM operator is a sine in both FM templates; a bright modulator is noise at any index",
    )
    .old(),
    param(
        "osc2.level",
        Range::Span(0.0, 100.0),
        Prior::Mostly {
            value: 0.0,
            percent: 50,
            otherwise: &Prior::V1,
        },
        Gate::Operator {
            src: "osc2",
            dst: "wt1.pm",
        },
        "half the modulators are silent operators (level 0, still modulating: the route is pre-level), as in the growl and fm_bass templates. v1's level floor is 5 %, so this is the one draw that reaches 0",
    )
    .old(),
];

// ---------------------------------------------------------------------------------------------------------------
// The route cells
// ---------------------------------------------------------------------------------------------------------------

/// The depth prior of a route into one destination: a magnitude in percent of the destination's range (drawn
/// uniformly, then rounded to 5 % steps, never 0, as generator v1 does) and how often it is negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Depth {
    /// The destination.
    pub dst: &'static str,
    /// The least magnitude, in percent.
    pub lo: f32,
    /// The greatest magnitude, in percent.
    pub hi: f32,
    /// How often the depth is negative, in percent.
    pub negative: u8,
    /// Why.
    pub reason: &'static str,
}

/// The depth priors of the six new destinations, and of the four old ones for `mseg1`. The `uniform` source
/// draws 5–100 % of either sign in 5 % steps, as in `ds1`.
pub const DEPTHS: [Depth; 10] = [
    Depth {
        dst: "wt1.position",
        lo: 10.0,
        hi: 60.0,
        negative: 30,
        reason: "a moving table position is the wavetable sound; the templates use 15 and 25 %",
    },
    Depth {
        dst: "wt1.pm_index",
        lo: 10.0,
        hi: 50.0,
        negative: 15,
        reason: "1 to 5 radians of swing; the growl uses 40 % and fm_bass 20 %",
    },
    Depth {
        dst: "wt1.level",
        lo: 10.0,
        hi: 40.0,
        negative: 50,
        reason: "a tremolo or a pump, as generator v1's level routes",
    },
    Depth {
        dst: "dist1.drive",
        lo: 10.0,
        hi: 40.0,
        negative: 20,
        reason: "5 to 19 dB of rhythmic grit",
    },
    Depth {
        dst: "formant1.f1",
        lo: 10.0,
        hi: 50.0,
        negative: 50,
        reason: "a vowel move: report 04's yoi moves f1 by 18 % and the growl by 30 %",
    },
    Depth {
        dst: "formant1.f2",
        lo: 10.0,
        hi: 60.0,
        negative: 50,
        reason: "report 04's yoi swings f2 by 57 %",
    },
    Depth {
        dst: "filter1.cutoff",
        lo: 5.0,
        hi: 50.0,
        negative: 30,
        reason: "half an octave to five, the ranges of generator v1's LFO and env2 routes together",
    },
    Depth {
        dst: "osc1.fine",
        lo: 10.0,
        hi: 30.0,
        negative: 50,
        reason: "as generator v1's vibrato",
    },
    Depth {
        dst: "osc1.level",
        lo: 10.0,
        hi: 40.0,
        negative: 50,
        reason: "as generator v1's tremolo",
    },
    Depth {
        dst: "osc1.pw",
        lo: 10.0,
        hi: 30.0,
        negative: 50,
        reason: "as generator v1's PWM",
    },
];

/// One appended route cell. For `env2` and the LFOs, `percent` is the chance of the cell given that its
/// destination is heard (its module on, and for `wt1.pm_index` a PM route present), each from its own stream. For
/// `mseg1`, `percent` is the cell's weight when the first destination of a routed MSEG is picked; each other
/// available cell then joins with [`MSEG_EXTRA_PERCENT`] %.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The source.
    pub src: &'static str,
    /// The destination.
    pub dst: &'static str,
    /// The chance or the weight, in percent (see above).
    pub percent: u8,
}

const fn cell(src: &'static str, dst: &'static str, percent: u8) -> Cell {
    Cell { src, dst, percent }
}

/// The chance that a routed `mseg1` also takes each further available cell.
pub const MSEG_EXTRA_PERCENT: u8 = 12;

/// The 28 appended modulation cells: `mseg1` into layout 1's four destinations, and `env2`, `lfo1`, `lfo2` and
/// `mseg1` into six new ones. Generator v1's own routes are drawn as before; these are added on top, so an LFO or
/// `env2` may end up with two routes. `velocity` gets no new cell (under one note its row never reaches a patch).
pub const CELLS: [Cell; 28] = [
    cell("mseg1", "filter1.cutoff", 25),
    cell("mseg1", "osc1.fine", 3),
    cell("mseg1", "osc1.level", 10),
    cell("mseg1", "osc1.pw", 4),
    cell("mseg1", "wt1.position", 15),
    cell("mseg1", "wt1.pm_index", 15),
    cell("mseg1", "wt1.level", 4),
    cell("mseg1", "dist1.drive", 8),
    cell("mseg1", "formant1.f1", 6),
    cell("mseg1", "formant1.f2", 10),
    cell("env2", "wt1.position", 15),
    cell("env2", "wt1.pm_index", 30),
    cell("env2", "wt1.level", 4),
    cell("env2", "dist1.drive", 8),
    cell("env2", "formant1.f1", 5),
    cell("env2", "formant1.f2", 8),
    cell("lfo1", "wt1.position", 15),
    cell("lfo1", "wt1.pm_index", 12),
    cell("lfo1", "wt1.level", 5),
    cell("lfo1", "dist1.drive", 6),
    cell("lfo1", "formant1.f1", 4),
    cell("lfo1", "formant1.f2", 8),
    cell("lfo2", "wt1.position", 15),
    cell("lfo2", "wt1.pm_index", 12),
    cell("lfo2", "wt1.level", 5),
    cell("lfo2", "dist1.drive", 6),
    cell("lfo2", "formant1.f1", 4),
    cell("lfo2", "formant1.f2", 8),
];

/// One audio-route cell into `wt1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioCell {
    /// The source generator.
    pub src: &'static str,
    /// `wt1.pm` or `wt1.am`.
    pub dst: &'static str,
    /// The chance of the route when `wt1` is on, in percent.
    pub percent: u8,
    /// The depth: `None` is fixed at 100 % (a gauge: `pm_index` is the amount); `Some((lo, hi))` is drawn
    /// uniformly in that range, positive, in 5 % steps.
    pub depth: Option<(f32, f32)>,
    /// Why.
    pub reason: &'static str,
}

/// The four audio cells. A route from `osc2` switches `osc2` on (a module that is off sends nothing).
pub const AUDIO_CELLS: [AudioCell; 4] = [
    AudioCell {
        src: "osc2",
        dst: "wt1.pm",
        percent: 32,
        depth: None,
        reason: "two-operator FM is the reason wt1 exists for bass music; the S2b note proposed 35 % across both sources",
    },
    AudioCell {
        src: "osc1",
        dst: "wt1.pm",
        percent: 6,
        depth: None,
        reason: "the sounding oscillator as the modulator: rarer, and never a silent operator (osc1 is always heard)",
    },
    AudioCell {
        src: "osc2",
        dst: "wt1.am",
        percent: 6,
        depth: Some((20.0, 100.0)),
        reason: "AM and ring modulation are rare colours (10 % across both sources); the depth is the sideband level and is labelled, positive only because its sign is a half-cycle shift of the modulator",
    },
    AudioCell {
        src: "osc1",
        dst: "wt1.am",
        percent: 4,
        depth: Some((20.0, 100.0)),
        reason: "as osc2's AM cell, with the sounding oscillator as the modulator",
    },
];

// ---------------------------------------------------------------------------------------------------------------
// Gauges and rules
// ---------------------------------------------------------------------------------------------------------------

/// A parameter of a new module that is never drawn: fixed at the template's value so one sound has one label
/// (docs/phase-s2b.md, rule 4), or because the model's mono, tempo-free clip cannot show it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
    /// The address.
    pub addr: &'static str,
    /// The value it keeps (template 1's; tested).
    pub value: f32,
    /// Why it is not drawn.
    pub reason: &'static str,
}

const fn gauge(addr: &'static str, value: f32, reason: &'static str) -> Gauge {
    Gauge {
        addr,
        value,
        reason,
    }
}

const SYNC_REASON: &str = "the data has no tempo: a synced speed and a free one are one sound";
const STEREO_REASON: &str = "stereo only; the model hears a mono clip";
const SEED_REASON: &str = "start phases and seeds are nuisances, as generator v1 treats them";

/// Every parameter of the seven new modules that is not in [`PARAMS`], with its fixed value. With [`PARAMS`]
/// it covers each new module's whole parameter list except MSEG points 9–16 (tested).
pub const GAUGES: [Gauge; 27] = [
    gauge(
        "wt1.pm",
        100.0,
        "a trim on everything routed into pm; pm_index is the amount",
    ),
    gauge("wt1.spread", 50.0, STEREO_REASON),
    gauge(
        "wt1.phase_mode",
        1.0,
        "reset: PM, warps and feedback make the start phase part of the timbre, so it must repeat",
    ),
    gauge("wt1.phase", 0.0, SEED_REASON),
    gauge("wt1.seed", 0.0, SEED_REASON),
    gauge(
        "dist1.oversample",
        1.0,
        "quality, not timbre: 2x, the catalogue's default",
    ),
    gauge(
        "comb1.keytrack",
        100.0,
        "at 100 % semi is relative to the played key; any other value trades against semi",
    ),
    gauge(
        "formant1.shift",
        0.0,
        "it moves f1 and f2 together, which f1 and f2 already say",
    ),
    gauge(
        "ott1.input",
        0.0,
        "a level before the bands; loudness normalisation hides it against depth",
    ),
    gauge(
        "ott1.output",
        0.0,
        "a level; loudness normalisation hides it",
    ),
    gauge(
        "ott1.mid_gain",
        0.0,
        "the three band gains moved together are the output gain, which is hidden; the mid band is the reference and low_gain and high_gain are labelled against it. (The S2b note listed it; this removes one entry)",
    ),
    gauge(
        "ott1.low_split",
        88.3,
        "the reference crossover; hard to hear apart from the band gains",
    ),
    gauge(
        "ott1.high_split",
        2_500.0,
        "the reference crossover, as low_split",
    ),
    gauge(
        "ott1.mix",
        100.0,
        "it overlaps depth, and a dry blend notches the crossovers (docs/dsp/ott.md)",
    ),
    gauge("chorus1.width", 100.0, STEREO_REASON),
    gauge("chorus1.sync", 0.0, SYNC_REASON),
    gauge("chorus1.beats", 17.0, SYNC_REASON),
    gauge(
        "mseg1.sync",
        0.0,
        "off, unlike the catalogue's default: the data has no tempo, so the length is `length` in ms",
    ),
    gauge("mseg1.beats", 17.0, SYNC_REASON),
    gauge(
        "mseg1.polarity",
        1.0,
        "unipolar: a bipolar shape at half the depth around a moved base value is the same sound, so polarity is a gauge and the signed route depth carries it. (The S2b note listed it; this removes a two-way choice)",
    ),
    gauge(
        "mseg1.scope",
        0.0,
        "per voice: the six new destinations and the four old ones are all voice-rate",
    ),
    gauge("mseg1.phase", 0.0, SEED_REASON),
    gauge(
        "mseg1.velocity",
        0.0,
        "under one note velocity is a level, hidden by the route depth",
    ),
    gauge(
        "mseg1.loop_start",
        2.0,
        "with loop_end at the same point a sustain loop holds point 2's level: the one sustain shape drawn",
    ),
    gauge("mseg1.loop_end", 2.0, "as loop_start: both stay on point 2"),
    gauge(
        "mseg1.time1",
        0.0,
        "every drawn shape starts at 0 % (rule mseg-shape), so it is never drawn and has no entry. (The S2b note listed it; this removes one entry)",
    ),
    gauge(
        "mseg1.curve8",
        0.0,
        "the last labelled point's curve bends nothing: a ninth point would be needed, and points stop at 8",
    ),
];

/// A rule a draw obeys beyond its own row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    /// A short name the rows refer to.
    pub name: &'static str,
    /// What the sampler does.
    pub rule: &'static str,
    /// Why.
    pub reason: &'static str,
}

/// The cross-parameter rules, for lane DS2's sampler and the F3m judge.
pub const RULES: [Rule; 15] = [
    Rule {
        name: "old-draws",
        rule: "the 40 parameters, 4 switches and 16 route cells of layout 1 are drawn by generator v1's table on template 1's old modules, unchanged, except the five rows marked old here; the new rows are then drawn on top, each from its own keyed stream",
        reason: "layout 1 is a prefix; a v2 draw never moves a v1 draw",
    },
    Rule {
        name: "ott-balance",
        rule: "after drawing ott1.upward and ott1.downward, the one named by the stream `ott1/side` (50 % each) is set to 100; in the uniform source too",
        reason: "each curve's gain is depth times its amount, so (depth 50, 100, 100) and (depth 100, 50, 50) are one sound; with the larger amount at 100 it has one label",
    },
    Rule {
        name: "formant-order",
        rule: "formant1.f2 is raised to 1.2 times formant1.f1 when it is drawn below that",
        reason: "every vowel has F2 at least 1.25 times F1; two peaks closer than that merge into one hump with two labels",
    },
    Rule {
        name: "warp-amount",
        rule: "a drawn wt1.warp_amount has a magnitude of at least 10 %; for sync and quantize it is positive",
        reason: "amount 0 is the identity for every warp (the same sound as warp off), and sync and quantize read only the magnitude",
    },
    Rule {
        name: "whole-semis",
        rule: "wt1.semi, comb1.semi and an operator's osc2.semi are whole semitones; an operator's osc2.semi is wt1.semi plus the drawn interval, clamped to within 24 of 0",
        reason: "discrete, bounded pitch axes, and FM ratios on low-order rationals (the search research note, 2026-11-30)",
    },
    Rule {
        name: "key-caps",
        rule: "when the played key plus wt1.semi is above MIDI 72 (C5), wt1.pm_index is at most 2.5 and wt1.feedback at most 50 %, in every source",
        reason: "above that they alias (docs/dsp/wt.md, Limitations) and the model would learn the artefact",
    },
    Rule {
        name: "operator",
        rule: "a drawn audio route from osc2 switches osc2 on; with the route into wt1.pm, osc2's wave, semi and level are redrawn by their old rows here. A PM route's depth is 100. osc1 is never silenced",
        reason: "a module that is off sends nothing; a silent operator is the FM pattern of two of the four S2a templates",
    },
    Rule {
        name: "mseg-shape",
        rule: "a routed mseg1 draws a family from FAMILIES by weight and its points from mseg_shape: times rise strictly from 0 to 100 %, the levels span exactly 0 to 100 %, the last live point's curve stays 0, and points beyond `points` keep the template's values. The uniform source uses the `random` family with `points` uniform over 2 to 8",
        reason: "a shape scaled by c at a depth divided by c is the same sound, and so is a shape with its points permuted in time: a full-span, time-ordered shape has one label",
    },
    Rule {
        name: "lfo-phase",
        rule: "lfo phase is drawn in quarter turns; a sine, triangle or square draws 0 or 90 only (in the uniform source too), the saws any of the four. A one-shot LFO's rate is at least 0.6 Hz",
        reason: "for a symmetric shape a half turn is the negated depth, which the signed depth already labels; a one-shot is heard only when its cycle ends inside the 2 s clip (at 0.5 Hz one cycle fills it and the one-shot renders as a free LFO: the F3m judge's M5)",
    },
    Rule {
        name: "am-balance",
        rule: "with an AM route into wt1.am, the larger of wt1.am and the largest AM depth is set to 100, the other divided by the same factor, and wt1.level and every depth into it multiplied by it (in ring mode, am 0, the largest depth is 100), unless wt1.level plus every |depth| into it passes 100 (the level could clamp, and scaled it would not); in every source, and layout 2's canonicalise holds it too",
        reason: "wt1's output is level times (am/100 plus depth/100 times the input), so (80, 50, 40) and (40, 100, 80) are one sound (bit-identical, the F3m judge's M4); with the larger at 100 it has one label, as ott-balance does for the OTT",
    },
    Rule {
        name: "mseg-sign",
        rule: "layout 2's canonicalise, before every render in every source: when mseg1's first route in cell order is negative and every destination's base is an entry (not osc1.fine) that stays in range moved by its depth, the live levels become 100 - level, every mseg1 depth is negated and each base moves by the old depth; a sustain_loop that never holds (2 points, or no shape reaches point 2 inside the window while its gate is held, by voice.mode) becomes a one_shot, and a one_shot whose length ends at or after the 2 s window becomes a loop",
        reason: "a unipolar shape at depth -d from base b is the mirrored shape at +d from b - d (the same sound, the F3m judge's M3), a one-shot and a loop differ only after the restart (S2), and a sustain loop that never holds is a one-shot (the re-check's N1): each now has one label",
    },
    Rule {
        name: "first-route",
        rule: "an LFO whose first route is a new cell draws its shape by generator v1's prior and its rate by its row here",
        reason: "generator v1 draws an LFO's rate and shape only when one of its own four destinations is routed",
    },
    Rule {
        name: "rounding",
        rule: "continuous values are rounded to 3 significant digits, route depths to 5 % steps and never 0, MSEG times, levels and curves to whole percent, as generator v1's reachable values",
        reason: "labels a person could have set",
    },
    Rule {
        name: "headroom",
        rule: "generator v1's headroom rule counts wt1.level among the enabled sources' levels",
        reason: "master.level is a gauge the sampler may lower; a fourth source must not clip the render",
    },
    Rule {
        name: "anchors",
        rule: "the preset source perturbs a random subset of an anchor's non-default layout entries, k uniform over 1 to their count, not all of them; the perturbed patch then obeys every rule above",
        reason: "it gives near-anchor and far-from-anchor samples in one source (Sylenth1-10K's design; the training-data research note, 2026-11-30)",
    },
];

// ---------------------------------------------------------------------------------------------------------------
// The MSEG's shapes
// ---------------------------------------------------------------------------------------------------------------

/// A family of MSEG shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Two points, 0 to 100 %: a riser, or an attack.
    RampUp,
    /// Two points, 100 to 0 %: a decay, or a pluck on any destination.
    RampDown,
    /// Three points, 0 to 100 to 0 %, the peak anywhere from 10 to 90 %.
    Triangle,
    /// Four points: up, a plateau at 100 %, down (a gate with slopes).
    Bump,
    /// Five or eight points on an even grid with held levels: a step pattern.
    Steps,
    /// Two to eight points at random times and levels.
    Random,
}

/// The families and their weights in the `v2` source (they sum to 100).
pub const FAMILIES: [(Family, u32); 6] = [
    (Family::RampDown, 20),
    (Family::Steps, 20),
    (Family::RampUp, 15),
    (Family::Triangle, 15),
    (Family::Bump, 15),
    (Family::Random, 15),
];

/// One MSEG point: its time, level and the curve of the segment leaving it, in whole percent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Where it sits, 0–100 % of the length.
    pub time: f32,
    /// Its level, 0–100 %.
    pub level: f32,
    /// The bend of the segment to the next point, −100..100 %; 0 on the last point.
    pub curve: f32,
}

/// The gap kept between two times of a `random` shape before rounding, in percent of the length.
pub const MIN_GAP: f32 = 3.0;

/// A curve: straight in half the draws, otherwise anywhere in ±90 %.
fn bend(straight: f32, amount: f32) -> f32 {
    if straight < 0.5 {
        0.0
    } else {
        libm::roundf(-90.0 + 180.0 * amount)
    }
}

/// The shape of `family` from uniforms in `[0, 1)`: `u(i)` is the `i`-th uniform of the MSEG's shape stream, and
/// the same `i` always means the same thing, so the sampler keys it as it likes. Between 2 and 8 points; the
/// first at 0 %, the last at 100 %, times at least 2 % apart, levels spanning exactly 0–100 %, everything
/// in whole percent, the last point's curve 0 (rule `mseg-shape`).
///
/// Uniforms used: 0 a count, 1–8 times, 9–16 levels, 17–23 whether a segment is straight, 24–30 its bend.
pub fn mseg_shape(family: Family, u: &dyn Fn(usize) -> f32) -> Vec<Point> {
    let point = |time: f32, level: f32, curve: f32| Point { time, level, curve };
    let curve = |i: usize| bend(u(17 + i), u(24 + i));
    let mut points = match family {
        Family::RampUp => vec![point(0.0, 0.0, curve(0)), point(100.0, 100.0, 0.0)],
        Family::RampDown => vec![point(0.0, 100.0, curve(0)), point(100.0, 0.0, 0.0)],
        Family::Triangle => {
            let peak = libm::roundf(10.0 + 80.0 * u(1));
            vec![
                point(0.0, 0.0, curve(0)),
                point(peak, 100.0, curve(1)),
                point(100.0, 0.0, 0.0),
            ]
        }
        Family::Bump => {
            let up = libm::roundf(5.0 + 35.0 * u(1));
            let down = libm::roundf(up + 10.0 + (85.0 - up) * u(2)).min(95.0);
            vec![
                point(0.0, 0.0, curve(0)),
                point(up, 100.0, 0.0),
                point(down, 100.0, curve(2)),
                point(100.0, 0.0, 0.0),
            ]
        }
        Family::Steps => {
            // Four or seven even steps, each held (curve −100 holds, then jumps), on five levels.
            let n = if u(0) < 0.5 { 5 } else { 8 };
            (0..n)
                .map(|i| {
                    let time = libm::roundf(100.0 * i as f32 / (n - 1) as f32);
                    let level = 25.0 * libm::floorf(5.0 * u(9 + i)).min(4.0);
                    point(time, level, if i + 1 < n { -100.0 } else { 0.0 })
                })
                .collect()
        }
        Family::Random => {
            let n = 2 + (libm::floorf(7.0 * u(0)) as usize).min(6);
            // Interior times: uniforms sorted, then spread over what the gaps leave.
            let mut inner: Vec<f32> = (1..n - 1).map(u).collect();
            inner.sort_by(f32::total_cmp);
            let free = 100.0 - MIN_GAP * (n - 1) as f32;
            (0..n)
                .map(|i| {
                    let time = if i == 0 {
                        0.0
                    } else if i + 1 == n {
                        100.0
                    } else {
                        libm::roundf(MIN_GAP * i as f32 + free * inner[i - 1])
                    };
                    let bent = if i + 1 < n { curve(i) } else { 0.0 };
                    point(time, libm::roundf(100.0 * u(9 + i)), bent)
                })
                .collect()
        }
    };
    // Rounding may close a gap: push each time at least one percent past the one before, inside the end.
    let n = points.len();
    for i in 1..n - 1 {
        let least = points[i - 1].time + 1.0;
        let most = 100.0 - (n - 1 - i) as f32;
        points[i].time = points[i].time.clamp(least, most);
    }
    // The levels span exactly 0-100 %: an affine map, or the first and last points set apart when the shape is flat.
    let lo = points.iter().map(|p| p.level).fold(f32::INFINITY, f32::min);
    let hi = points
        .iter()
        .map(|p| p.level)
        .fold(f32::NEG_INFINITY, f32::max);
    if hi > lo {
        for p in &mut points {
            p.level = libm::roundf(100.0 * (p.level - lo) / (hi - lo));
        }
    } else {
        points[0].level = 0.0;
        points[n - 1].level = 100.0;
    }
    points
}

// ---------------------------------------------------------------------------------------------------------------
// The table as text
// ---------------------------------------------------------------------------------------------------------------

fn items(list: &[(f32, u32)]) -> String {
    list.iter()
        .map(|(v, w)| format!("{v:?}:{w}"))
        .collect::<Vec<_>>()
        .join(" ")
}

impl core::fmt::Display for Prior {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Prior::Linear(lo, hi) => write!(f, "linear({lo:?}..{hi:?})"),
            Prior::Log(lo, hi) => write!(f, "log({lo:?}..{hi:?})"),
            Prior::Pick(list) => write!(f, "pick({})", items(list)),
            Prior::Mostly {
                value,
                percent,
                otherwise,
            } => write!(f, "{percent}%:{value:?} else {otherwise}"),
            Prior::Signed {
                negative,
                magnitude,
            } => write!(f, "signed({negative}% negative, {magnitude})"),
            Prior::Grid {
                grid,
                percent,
                otherwise,
            } => write!(f, "{percent}%:grid({grid:?}) else {otherwise}"),
            Prior::By {
                addr,
                cases,
                otherwise,
            } => {
                write!(f, "by {addr} [")?;
                for (item, prior) in *cases {
                    write!(f, "{item:?}: {prior}; ")?;
                }
                write!(f, "else: {otherwise}]")
            }
            Prior::Vowel(i) => write!(f, "vowel(f{}, +-{VOWEL_JITTER_ST:?}st)", i + 1),
            Prior::Shape => f.write_str("shape"),
            Prior::V1 => f.write_str("v1"),
        }
    }
}

impl core::fmt::Display for Range {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Range::Span(lo, hi) => write!(f, "{lo:?}..{hi:?}"),
            Range::Whole(lo, hi) => write!(f, "whole {lo}..{hi}"),
            Range::Values(values) => write!(f, "values {values:?}"),
        }
    }
}

impl core::fmt::Display for Gate {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Gate::On => f.write_str("on"),
            Gate::Item { addr, items } => write!(f, "{addr} in {items:?}"),
            Gate::AtLeast { addr, min } => write!(f, "{addr} >= {min}"),
            Gate::AudioInto(dst) => write!(f, "audio into {dst}"),
            Gate::Routed => f.write_str("routed"),
            Gate::Operator { src, dst } => write!(f, "{src} => {dst}"),
        }
    }
}

/// The whole table as text, one line per decision: what `priors-v2.txt` pins. Lane DS2 implements exactly this,
/// and the F3m judge reads it.
pub fn table_text() -> String {
    use core::fmt::Write as _;
    let mut out = format!("priors-v2/1\ngenerator {GENERATOR} template {TEMPLATE}\n");
    let _ = writeln!(out, "kinds {}:", KINDS.len());
    for k in KINDS {
        let _ = writeln!(
            out,
            "{} {} v2={}% wanted={}% anchors={}/15 | {}",
            k.id,
            if k.switch { "switch" } else { "routed" },
            k.percent,
            k.wanted,
            k.anchors,
            k.reason
        );
    }
    let _ = writeln!(out, "params {}:", PARAMS.len());
    for p in PARAMS {
        let cap = p.cap.map_or_else(String::new, |c| {
            format!(" cap(pitch>{}: {:?})", c.above, c.max)
        });
        let _ = writeln!(
            out,
            "{}{} range={} prior={} gate={}{cap} | {}",
            p.addr,
            if p.old { " (old)" } else { "" },
            p.range,
            p.prior,
            p.gate,
            p.reason
        );
    }
    let _ = writeln!(
        out,
        "cells {} (mseg extra {MSEG_EXTRA_PERCENT}%):",
        CELLS.len()
    );
    for c in CELLS {
        let _ = writeln!(out, "{}->{} {}%", c.src, c.dst, c.percent);
    }
    let _ = writeln!(out, "depths {}:", DEPTHS.len());
    for d in DEPTHS {
        let _ = writeln!(
            out,
            "{} {:?}..{:?}% negative={}% | {}",
            d.dst, d.lo, d.hi, d.negative, d.reason
        );
    }
    let _ = writeln!(out, "audio cells {}:", AUDIO_CELLS.len());
    for c in AUDIO_CELLS {
        let depth = c.depth.map_or_else(
            || "fixed 100".to_owned(),
            |(lo, hi)| format!("{lo:?}..{hi:?}"),
        );
        let _ = writeln!(
            out,
            "{}=>{} {}% depth={depth} | {}",
            c.src, c.dst, c.percent, c.reason
        );
    }
    let _ = writeln!(out, "gauges {}:", GAUGES.len());
    for g in GAUGES {
        let _ = writeln!(out, "{} ={:?} | {}", g.addr, g.value, g.reason);
    }
    let _ = writeln!(out, "rules {}:", RULES.len());
    for r in RULES {
        let _ = writeln!(out, "{}: {} | {}", r.name, r.rule, r.reason);
    }
    let _ = writeln!(out, "tempos: {}", {
        let list: Vec<String> = TEMPOS.iter().map(|(t, w)| format!("{t}:{w}")).collect();
        list.join(" ")
    });
    for (name, list) in [
        ("divisions", &DIVISIONS[..]),
        ("slow divisions", &SLOW_DIVISIONS[..]),
    ] {
        let list: Vec<String> = list
            .iter()
            .map(|(d, w)| format!("{}/{}:{w}", d.key, d.ticks))
            .collect();
        let _ = writeln!(
            out,
            "{name} (key/ticks:weight, a quarter is 24): {}",
            list.join(" ")
        );
    }
    let _ = writeln!(out, "vowels: {}", {
        let list: Vec<String> = VOWELS
            .iter()
            .map(|(k, f)| format!("{k}={:?}/{:?}", f[0], f[1]))
            .collect();
        list.join(" ")
    });
    let _ = writeln!(out, "families: {}", {
        let list: Vec<String> = FAMILIES.iter().map(|(f, w)| format!("{f:?}:{w}")).collect();
        list.join(" ")
    });
    out
}

#[cfg(test)]
mod tests;
