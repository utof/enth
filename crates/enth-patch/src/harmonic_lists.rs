//! The compact text of a `harmonics` module's values (lane MRF, 2026-12-20): `<id>.a`, `<id>.b`, `<id>.detunes` and
//! `<id>.decays` stand for the 12 values `a1` … `a12`, `b1` … `b12`, `t1` … `t12` and `d1` … `d12` at once, as lists,
//! harmonic 1 first, the way `partials1.levels` stands for a partial bank's levels ([`crate::partial_lists`]):
//!
//! ```text
//! {"set": "harmonics1.a", "to": "0 -6 0"}                        spectrum A in dB, `off` for -60 dB
//! {"set": "harmonics1.b", "to": "0 -6 off 0"}                    spectrum B, likewise
//! {"set": "harmonics1.detunes", "to": "0 3 -4 5"}                cents, -50 … +50
//! {"set": "harmonics1.decays", "to": "hold hold 2s 800ms"}       time to fall 60 dB, `hold` for no decay
//! enth apply p.patch.json --set 'harmonics1.a=0 -6 0'            the --set sugar (spaces: commas split pairs there)
//! enth get p.patch.json harmonics1.b                             -> "0 -6 off 0" (trailing rests left out)
//! ```
//!
//! An entry is a value of the harmonic's own parameter (a level in dB within −60 … 0, or `off` or `-inf`; a detune
//! in cents within ±50; a decay of 10 ms to 60 s, in ms or with `s`, or `hold` or `inf`). The harmonics after the
//! last entry take their rest value: off for a level (as `spectrum1.a`), 0 for a detune, hold for a decay, so a list
//! says the whole spectrum. A list becomes one `set` op per harmonic, all 12, in order: plain [`Op::SetParam`]s, so
//! undo, the inverse ops and the patch file are those of 12 single `set`s. A list of more than 12 entries, or of
//! none, is `bad_op`; an entry that is not a value is the parameter's own error with the entry's path (`to[3]`).
//!
//! `.a` and `.b` are the same words as a `spectrum`'s lists, so a `spectrum` description's first 12 levels carry
//! over by copying the text (`enth get … spectrum1.a`, then `set harmonics1.a`), and `enth spectrum FILE@START`'s
//! printed list does too when its harmonics past the 12th are off.

use serde_json::Value;

use crate::addr::{ModuleId, ParamAddr};
use crate::catalogue::{
    HARMONICS, HARMONICS_HOLD_MS, HARMONICS_OFF_DB, HarmonicField, HarmonicsParam, ModuleKind,
    harmonic_param,
};
use crate::error::PatchError;
use crate::file::{RawValue, resolve_value};
use crate::model::Patch;
use crate::ops::Op;

/// `<id>.a`, `<id>.b`, `<id>.detunes` or `<id>.decays` naming a `harmonics` module of `patch`: the module's id and
/// which values. `None` for any other text, so callers fall back to a plain address.
#[must_use]
pub fn group(patch: &Patch, text: &str) -> Option<(ModuleId, HarmonicField)> {
    let (id, key) = text.trim().rsplit_once('.')?;
    let field = HarmonicField::ALL
        .into_iter()
        .find(|f| f.list_key() == key)?;
    let id = ModuleId::new(id).ok()?;
    let (_, m) = patch.find(&id)?;
    (m.kind == ModuleKind::Harmonics).then_some((id, field))
}

fn param(field: HarmonicField, k: usize) -> HarmonicsParam {
    harmonic_param(field, k).expect("1 <= k <= HARMONICS")
}

/// The value harmonic `k` (1-based) takes when a list ends before it: a level off, no detune, a decay that holds.
#[must_use]
pub fn rest(field: HarmonicField) -> f32 {
    match field {
        HarmonicField::A | HarmonicField::B => HARMONICS_OFF_DB,
        HarmonicField::Detune => 0.0,
        HarmonicField::Decay => HARMONICS_HOLD_MS,
    }
}

/// The value of harmonic `k` (1-based) in a `harmonics` module's values (its default when missing).
fn value(values: &[f32], field: HarmonicField, k: usize) -> f32 {
    let p = param(field, k);
    values.get(p.index()).copied().unwrap_or(p.spec().default)
}

/// One value as list text: the shortest decimal that reads back to the same `f32` (`0` for a zero of either sign);
/// `off` for a level at the bottom of its range; `hold` for a decay at the top, whole tenths of a second from 1 s as
/// seconds (`2.5s`), else `ms`.
#[must_use]
pub fn value_text(field: HarmonicField, v: f32) -> String {
    match field {
        HarmonicField::A | HarmonicField::B if v <= HARMONICS_OFF_DB => "off".to_owned(),
        HarmonicField::A | HarmonicField::B | HarmonicField::Detune if v == 0.0 => "0".to_owned(),
        HarmonicField::A | HarmonicField::B | HarmonicField::Detune => format!("{v}"),
        HarmonicField::Decay if v >= HARMONICS_HOLD_MS => "hold".to_owned(),
        HarmonicField::Decay if v >= 1000.0 && v % 100.0 == 0.0 => format!("{}s", v / 1000.0),
        HarmonicField::Decay => format!("{v}ms"),
    }
}

/// One field of a `harmonics` module's values as list text, harmonic 1 first, the trailing rest values left out (the
/// first entry when every harmonic is at rest). [`parse`] reads it back to the same values.
#[must_use]
pub fn text(values: &[f32], field: HarmonicField) -> String {
    let all: Vec<f32> = (1..=HARMONICS).map(|k| value(values, field, k)).collect();
    let rest = rest(field).to_bits();
    let last = (0..HARMONICS)
        .rev()
        .find(|&i| all[i].to_bits() != rest)
        .unwrap_or(0);
    all[..=last]
        .iter()
        .map(|&v| value_text(field, v))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The 12 values a list stands for (see the [module docs](self)). Errors carry the path below `to`.
///
/// # Errors
/// `bad_op` for an empty list, more than 12 entries or a value that is not a list; the parameter's own error for an
/// entry that is not a value.
pub fn parse(field: HarmonicField, to: &Value) -> Result<[f32; HARMONICS], (String, PatchError)> {
    let bad = |message: String| {
        Err((
            "to".to_owned(),
            PatchError::BadOp {
                verb: "set",
                message,
            },
        ))
    };
    let what = match field {
        HarmonicField::A | HarmonicField::B => {
            "levels in dB, harmonic 1 first: \"0 -6 off 0\" or [0, -6, \"off\", 0]"
        }
        HarmonicField::Detune => "detunes in cents, harmonic 1 first: \"0 3 -4\" or [0, 3, -4]",
        HarmonicField::Decay => {
            "decay times, harmonic 1 first: \"hold 2s 800ms\" or [\"hold\", \"2s\", 800]"
        }
    };
    let entries: Vec<RawValue> = match to {
        Value::String(s) => s
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|t| !t.is_empty())
            .map(|t| RawValue::Text(t.to_owned()))
            .collect(),
        Value::Array(items) => items
            .iter()
            .map(|v| match v {
                Value::Number(n) => RawValue::Num(n.as_f64().map_or(f32::NAN, |x| x as f32)),
                Value::String(s) => RawValue::Text(s.trim().to_owned()),
                Value::Bool(b) => RawValue::Bool(*b),
                other => RawValue::Other(other.clone()),
            })
            .collect(),
        _ => return bad(format!("give a list of {what}; found {to}")),
    };
    if entries.is_empty() {
        return bad(format!("give at least one entry: {what}"));
    }
    if entries.len() > HARMONICS {
        return bad(format!(
            "a `harmonics` module has {HARMONICS} harmonics; found {} entries",
            entries.len()
        ));
    }
    let mut out = [rest(field); HARMONICS];
    for (i, raw) in entries.iter().enumerate() {
        let word = |w: &[&str]| matches!(raw, RawValue::Text(t) if w.iter().any(|w| t.eq_ignore_ascii_case(w)));
        match field {
            HarmonicField::A | HarmonicField::B if word(&["off", "-inf"]) => {
                out[i] = HARMONICS_OFF_DB;
            }
            HarmonicField::Decay if word(&["hold", "inf"]) => out[i] = HARMONICS_HOLD_MS,
            _ => {
                out[i] = resolve_value(param(field, i + 1).spec(), raw)
                    .map_err(|e| (format!("to[{i}]"), e))?;
            }
        }
    }
    Ok(out)
}

/// The `set` ops a list makes: one per harmonic, in order.
#[must_use]
pub fn set_ops(id: &ModuleId, field: HarmonicField, values: &[f32; HARMONICS]) -> Vec<Op> {
    values
        .iter()
        .enumerate()
        .map(|(i, &value)| Op::SetParam {
            addr: ParamAddr::module(id.clone(), param(field, i + 1).spec().key)
                .expect("a catalogue key"),
            value,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addr::Position;
    use crate::model::ModuleInstance;
    use crate::ops::apply;

    fn patch() -> Patch {
        let mut p = Patch::init();
        let kind = ModuleKind::Harmonics;
        let index = p.section(kind.section()).len();
        apply(
            &mut p,
            &Op::AddModule {
                at: Position {
                    section: kind.section(),
                    index,
                },
                module: ModuleInstance::new(id(), kind),
            },
        )
        .unwrap();
        p
    }

    fn id() -> ModuleId {
        ModuleId::new("harmonics1").unwrap()
    }

    #[test]
    fn a_group_names_a_harmonics_module_only() {
        let p = patch();
        assert_eq!(group(&p, "harmonics1.a"), Some((id(), HarmonicField::A)));
        assert_eq!(group(&p, " harmonics1.b "), Some((id(), HarmonicField::B)));
        assert_eq!(
            group(&p, "harmonics1.detunes"),
            Some((id(), HarmonicField::Detune))
        );
        assert_eq!(
            group(&p, "harmonics1.decays"),
            Some((id(), HarmonicField::Decay))
        );
        assert_eq!(group(&p, "harmonics1.levels"), None);
        assert_eq!(group(&p, "harmonics2.a"), None);
        assert_eq!(group(&p, "osc1.a"), None);
        assert_eq!(group(&p, "harmonics1.a1"), None);
        // The other list forms do not claim it, so the order `wire` asks them in does not matter.
        assert_eq!(crate::spectra::group(&p, "harmonics1.a"), None);
        assert_eq!(crate::partial_lists::group(&p, "harmonics1.decays"), None);
    }

    #[test]
    fn the_defaults_read_as_a_saw_and_a_square_holding() {
        let values = ModuleKind::Harmonics.defaults();
        assert_eq!(
            text(&values, HarmonicField::A),
            "0 -6 -9.5 -12 -14 -15.6 -16.9 -18.1 -19.1 -20 -20.8 -21.6"
        );
        assert_eq!(
            text(&values, HarmonicField::B),
            "0 off -9.5 off -14 off -16.9 off -19.1 off -20.8"
        );
        assert_eq!(text(&values, HarmonicField::Detune), "0");
        assert_eq!(text(&values, HarmonicField::Decay), "hold");
        assert_eq!(text(&[], HarmonicField::A), text(&values, HarmonicField::A));
    }

    #[test]
    fn lists_read_back_to_the_same_values() {
        let cases = [
            (HarmonicField::A, Value::from("0 -6, 0"), "0 -6 0"),
            (
                HarmonicField::B,
                serde_json::json!([0, -6, "off", "0dB"]),
                "0 -6 off 0",
            ),
            (
                HarmonicField::B,
                Value::from("0 -4dB OFF -9.25"),
                "0 -4 off -9.25",
            ),
            (
                HarmonicField::Detune,
                Value::from("0 +3 -4ct 5.5"),
                "0 3 -4 5.5",
            ),
            (
                HarmonicField::Detune,
                serde_json::json!([0, 0, -50, 50]),
                "0 0 -50 50",
            ),
            (
                HarmonicField::Decay,
                Value::from("hold hold 2s 812.5ms 1.25s"),
                "hold hold 2s 812.5ms 1250ms",
            ),
            (
                HarmonicField::Decay,
                serde_json::json!(["inf", 10, "60s"]),
                "hold 10ms",
            ),
        ];
        for (field, to, want) in cases {
            let values = parse(field, &to).unwrap();
            let mut p = patch();
            for op in set_ops(&id(), field, &values) {
                apply(&mut p, &op).unwrap();
            }
            let m = p.find(&id()).unwrap().1;
            assert_eq!(text(&m.values, field), want, "{to}");
            // The text reads back to the same values, bit for bit.
            let again = parse(field, &Value::from(want)).unwrap();
            assert_eq!(again.map(f32::to_bits), values.map(f32::to_bits), "{to}");
        }
    }

    #[test]
    fn a_list_sets_all_twelve_and_the_rest_take_their_rest() {
        let values = parse(HarmonicField::A, &Value::from("0 -6 0")).unwrap();
        let ops = set_ops(&id(), HarmonicField::A, &values);
        assert_eq!(ops.len(), HARMONICS);
        assert!(
            values[3..]
                .iter()
                .all(|v| v.to_bits() == HARMONICS_OFF_DB.to_bits())
        );
        let keys: Vec<String> = ops
            .iter()
            .map(|op| match op {
                Op::SetParam { addr, .. } => addr.to_string(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(keys[0], "harmonics1.a1");
        assert_eq!(keys[11], "harmonics1.a12");
        let d = parse(HarmonicField::Detune, &Value::from("3")).unwrap();
        assert_eq!(d[0], 3.0);
        assert!(d[1..].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn bad_lists_say_what_is_wrong() {
        let thirteen = vec![Value::from(0); HARMONICS + 1];
        for (field, to, path, code) in [
            (HarmonicField::A, Value::from(""), "to", "bad_op"),
            (HarmonicField::A, Value::Array(thirteen), "to", "bad_op"),
            (HarmonicField::B, Value::from(3), "to", "bad_op"),
            (
                HarmonicField::A,
                Value::from("0 -6 loud"),
                "to[2]",
                "bad_value",
            ),
            (
                HarmonicField::A,
                Value::from("0 6"),
                "to[1]",
                "out_of_range",
            ),
            (
                HarmonicField::Detune,
                Value::from("0 60"),
                "to[1]",
                "out_of_range",
            ),
            (
                HarmonicField::Decay,
                Value::from("2s 5Hz"),
                "to[1]",
                "wrong_unit",
            ),
        ] {
            let (at, e) = parse(field, &to).unwrap_err();
            assert_eq!(at, path, "{to}");
            assert_eq!(e.code(), code, "{to}: {e}");
        }
    }
}
