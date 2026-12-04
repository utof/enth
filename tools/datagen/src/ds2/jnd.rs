//! **Owner: lane DS2** (S2b, freeze F3m). The loss scale of layout 2: one just-noticeable step per entry, in the
//! normalised domain, as `ds1::jnd` writes it for layout 1 (docs/phase-s2b.md: "DS2 writes the loss scale for the
//! appended entries, as `ds1`'s `jnd.rs` does for layout 1").
//!
//! - **Rows 0–101 are layout 1's scale, number for number** (`the_prefix_is_layout_1s_scale`): the same specs give
//!   the same steps, so a padded `ds1` sample and a `ds2` sample weigh the old entries alike.
//! - **Rows 102–160, the appended continuous entries,** take `ds1`'s rule by unit (25 ct for pitch, 0.25 semitone,
//!   10 % for times, frequencies and ratios, 2 dB for levels and dB, 10 points for a percentage), except four
//!   entries whose unit says too little ([`step_v2`], with its reason): `wt1.pm_index` and `dist1.bits` have no
//!   unit (the units rule would make any change one whole step), and `wt1.detune`, `ott1.time` and `chorus1.delay`
//!   are better read as ratios than in their units' absolute steps.
//! - **Rows 161–281:** a categorical, structure or presence entry is a whole step (1); a route depth, control or
//!   audio, is one 5 % step of its 200 % range (0.025), as in layout 1. A PM route's depth never carries a loss
//!   (LAY's `fixed_depths`), and has the same 0.025 so the row stays uniform.
//! - **Rows 282–345, the reserved groups,** are logits (soft targets for the bins, classes for the classes): 1.
//!
//! The manifest also lists each continuous entry's step and its reason (`jnd.steps`), so the F3m judge and T1's arm
//! 8 ("DS2's JND table against sensitivity-derived weights") read the table as text.
#![allow(
    clippy::disallowed_methods,
    reason = "tooling: the arithmetic goes through enth_dsp::util::math (libm)"
)]

use enth_params::{ParamSpec, Unit};
use enth_solver::propose::decode::OutputLayout;
use serde_json::{Value, json};

use crate::ds1::jnd::{JndScale, POINTS, ROUTE_DEPTH_STEP, Step, step_of, width_at};

/// The step of an appended continuous entry and why: `ds1`'s units rule, except where the unit says too little.
pub fn step_v2(addr: &str, spec: &ParamSpec) -> (Step, &'static str) {
    match addr {
        "wt1.pm_index" => (
            Step::Ratio {
                factor: 1.10,
                floor: 1.0,
            },
            "an FM index has no unit: 10 % of (index + 1), so 0.2 at index 1 and 0.5 at 4, where the sidebands' levels move by about a decibel",
        ),
        "dist1.bits" => (
            Step::Abs(0.5),
            "bits have no unit: half a bit is about 3 dB of quantisation noise",
        ),
        "wt1.detune" => (
            Step::Ratio {
                factor: 1.10,
                floor: 1.0,
            },
            "a spread heard as its beat rate: 10 % of the rate, as for a frequency (25 ct, the pitch step, is most of the drawn 8-35 ct)",
        ),
        "ott1.time" => (
            Step::Ratio {
                factor: 1.10,
                floor: 0.0,
            },
            "a multiplier of the compressor's times on a log scale: 10 %, as for a time",
        ),
        "chorus1.delay" => (
            Step::Ratio {
                factor: 1.10,
                floor: 0.0,
            },
            "a flanger's notches sit at multiples of 1 / delay: 10 % of the delay down to 0.5 ms (ds1's 1 ms floor for envelope times would triple the step there)",
        ),
        _ => (step_of(spec), unit_reason(spec)),
    }
}

fn unit_reason(spec: &ParamSpec) -> &'static str {
    match spec.unit {
        Unit::Semitones => "pitch: a quarter of a semitone (ds1's 25 ct)",
        Unit::Cents => "pitch: 25 ct (ds1)",
        Unit::Hz | Unit::Ratio => "a frequency or ratio: 10 % (ds1)",
        Unit::Ms => "a time: 10 % of (t + 1 ms) (ds1)",
        Unit::Db => "a level in dB: 2 dB (ds1)",
        Unit::Percent if spec.key == "level" => "a level in percent: 2 dB (ds1)",
        Unit::Percent => "a percentage: 10 points (ds1, generator v1's step)",
        Unit::Octaves => "1/6 octave (ds1)",
        Unit::Degrees => "30 degrees (ds1)",
        _ => "a discrete value: a whole step",
    }
}

/// The scale of layout 2 (see the module docs), and each continuous entry's step with its reason.
pub fn build(layout: &OutputLayout) -> (JndScale, Vec<Value>) {
    let mut s = JndScale::build(layout);
    let prefix = layout.prefix();
    let mut steps = Vec::new();
    for (i, e) in layout.continuous().iter().enumerate() {
        let addr = e.addr.to_string();
        let (step, reason) = if e.offset < prefix {
            (step_of(e.spec), unit_reason(e.spec))
        } else {
            step_v2(&addr, e.spec)
        };
        if e.offset >= prefix {
            let mut row = [0.0f32; POINTS];
            for (q, w) in row.iter_mut().enumerate() {
                *w = width_at(e.spec, step, q as f32 / (POINTS - 1) as f32);
            }
            s.scale[e.offset] = row[POINTS / 2];
            s.table[i] = row;
        }
        steps.push(json!({
            "row": e.offset,
            "entry": addr,
            "step": format!("{step:?}"),
            "reason": reason,
        }));
    }
    for a in layout.audio() {
        s.scale[a.cell.depth] = ROUTE_DEPTH_STEP;
    }
    (s, steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prefix_is_layout_1s_scale() {
        let one = JndScale::build(&OutputLayout::v1());
        let (two, _) = build(&OutputLayout::v2());
        assert_eq!(two.scale.len(), 346);
        for (i, (a, b)) in one.scale.iter().zip(&two.scale).enumerate() {
            assert_eq!(a.to_bits(), b.to_bits(), "row {i}");
        }
        assert_eq!(&two.table[..33], &one.table[..]);
    }

    #[test]
    fn every_appended_entry_has_a_step() {
        // The acceptance row: the loss scale covers every appended entry (rows 102-281), each continuous entry with a
        // step narrower than its whole range at every table point, the reserved groups as logits.
        let l = OutputLayout::v2();
        let (s, steps) = build(&l);
        assert_eq!(s.table.len(), l.continuous().len());
        assert_eq!(steps.len(), l.continuous().len());
        for (i, e) in l.continuous().iter().enumerate() {
            if e.offset < l.prefix() {
                continue;
            }
            for (q, w) in s.table[i].iter().enumerate() {
                assert!(
                    w.is_finite() && *w > 0.0 && *w < 0.5,
                    "{} at point {q}: {w}",
                    e.addr
                );
            }
        }
        for e in l.categorical().iter().filter(|e| e.offset >= l.prefix()) {
            assert!(
                s.scale[e.offset..e.offset + e.len()]
                    .iter()
                    .all(|w| *w == 1.0)
            );
        }
        for c in l
            .routes()
            .iter()
            .chain(l.audio().iter().map(|a| &a.cell))
            .filter(|c| c.presence >= l.prefix())
        {
            assert_eq!(s.scale[c.presence], 1.0);
            assert_eq!(s.scale[c.depth].to_bits(), ROUTE_DEPTH_STEP.to_bits());
        }
        for e in l.enables() {
            assert_eq!(s.scale[e.offset], 1.0);
        }
        // Rows 102-281 are all covered by one of the above; the reserved groups are whole steps.
        assert!(s.scale[102..282].iter().all(|w| w.is_finite() && *w > 0.0));
        assert!(s.scale[282..].iter().all(|w| *w == 1.0));
    }

    #[test]
    fn the_unitless_entries_get_real_steps() {
        let l = OutputLayout::v2();
        let (s, _) = build(&l);
        let at = |name: &str, plain: f32| {
            let (i, e) = l
                .continuous()
                .iter()
                .enumerate()
                .find(|(_, e)| e.addr.to_string() == name)
                .unwrap();
            let w = s.at(i, e.spec.to_norm(plain));
            (e.spec.from_norm(e.spec.to_norm(plain) + w) - plain).abs()
        };
        // pm_index: 10 % of (index + 1).
        assert!((at("wt1.pm_index", 1.0) - 0.2).abs() < 0.01);
        assert!((at("wt1.pm_index", 4.0) - 0.5).abs() < 0.01);
        // bits: half a bit.
        assert!((at("dist1.bits", 6.0) - 0.5).abs() < 0.01);
        // detune: 10 % of (ct + 1).
        assert!((at("wt1.detune", 19.0) - 2.0).abs() < 0.05);
        // The comb's semitones: a quarter.
        assert!((at("comb1.semi", 0.0) - 0.25).abs() < 1e-3);
    }
}
