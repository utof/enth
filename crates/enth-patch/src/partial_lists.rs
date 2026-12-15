//! The compact text of a `partials` module's bank (lane SNP, 2026-12-15): `<id>.ratios`, `<id>.levels` and
//! `<id>.decays` stand for the 16 values `r1` … `r16`, `l1` … `l16` and `d1` … `d16` at once, as lists, partial 1
//! first, the way `spectrum1.a` stands for a spectrum ([`crate::spectra`]):
//!
//! ```text
//! {"set": "partials1.ratios", "to": "1 2.32 4.25 6.63 9.38"}     ratios to the note
//! {"set": "partials1.levels", "to": "0 -4 -9 off -20"}           dB, `off` for -60 dB
//! {"set": "partials1.decays", "to": "6s 3.5s 2s 1.2s 800ms"}     time to fall 60 dB, `hold` for no decay
//! enth apply p.patch.json --set 'partials1.levels=0 -4 -9'       the --set sugar (spaces: commas split pairs there)
//! enth get p.patch.json partials1.ratios                         -> "1 2.32 4.25 6.63 9.38" (trailing rests left out)
//! ```
//!
//! An entry is a value of the partial's own parameter (a ratio of 0.25 to 32; a level in dB within −60 … 0, or `off`
//! or `-inf`; a decay of 10 ms to 60 s, in ms or with `s`, or `hold` or `inf`). The partials after the last entry
//! take their rest value: off for a level, hold for a decay, and the default ratio (`k` for partial `k`) for a ratio,
//! so a list says the whole bank. A list becomes one `set` op per partial, all 16, in order: plain
//! [`Op::SetParam`]s, so undo, the inverse ops and the patch file are those of 16 single `set`s. A list of more than
//! 16 entries, or of none, is `bad_op`; an entry that is not a value is the parameter's own error with the entry's
//! path (`to[3]`).
//!
//! Lane RES's hidden `modal` resonator (2026-12-15) has the same 48 parameters at the same indices, with the same
//! units and ranges, so every function here reads and writes its bank too: `modal1.ratios` is `modal1.r1` …
//! `modal1.r16`. For a `modal` bank a decay of `hold` (60 s, the top of the range) is its longest ring, 60 s.

use serde_json::Value;

use crate::addr::{ModuleId, ParamAddr};
use crate::catalogue::{
    ModuleKind, PARTIALS, PARTIALS_HOLD_MS, PARTIALS_OFF_DB, PartialField, PartialsParam,
    partial_param,
};
use crate::error::PatchError;
use crate::file::{RawValue, resolve_value};
use crate::model::Patch;
use crate::ops::Op;

/// `<id>.ratios`, `<id>.levels` or `<id>.decays` naming a `partials` (or `modal`) module of `patch`: the module's id
/// and which values. `None` for any other text, so callers fall back to a plain address.
#[must_use]
pub fn group(patch: &Patch, text: &str) -> Option<(ModuleId, PartialField)> {
    let (id, key) = text.trim().rsplit_once('.')?;
    let field = PartialField::ALL
        .into_iter()
        .find(|f| f.list_key() == key)?;
    let id = ModuleId::new(id).ok()?;
    let (_, m) = patch.find(&id)?;
    matches!(m.kind, ModuleKind::Partials | ModuleKind::Modal).then_some((id, field))
}

fn param(field: PartialField, k: usize) -> PartialsParam {
    partial_param(field, k).expect("1 <= k <= PARTIALS")
}

/// The value partial `k` (1-based) takes when a list ends before it: the default ratio (`k`), a level off, a decay
/// that holds.
#[must_use]
pub fn rest(field: PartialField, k: usize) -> f32 {
    match field {
        PartialField::Ratio => param(field, k).spec().default,
        PartialField::Level => PARTIALS_OFF_DB,
        PartialField::Decay => PARTIALS_HOLD_MS,
    }
}

/// The value of partial `k` (1-based) in a `partials` module's values (its default when missing).
fn value(values: &[f32], field: PartialField, k: usize) -> f32 {
    let p = param(field, k);
    values.get(p.index()).copied().unwrap_or(p.spec().default)
}

/// One value as list text: the shortest decimal that reads back to the same `f32`; `off` for a level at the bottom
/// of its range; `hold` for a decay at the top, whole tenths of a second from 1 s as seconds (`2.5s`), else `ms`.
#[must_use]
pub fn value_text(field: PartialField, v: f32) -> String {
    match field {
        PartialField::Level if v <= PARTIALS_OFF_DB => "off".to_owned(),
        PartialField::Level if v == 0.0 => "0".to_owned(),
        PartialField::Ratio | PartialField::Level => format!("{v}"),
        PartialField::Decay if v >= PARTIALS_HOLD_MS => "hold".to_owned(),
        PartialField::Decay if v >= 1000.0 && v % 100.0 == 0.0 => format!("{}s", v / 1000.0),
        PartialField::Decay => format!("{v}ms"),
    }
}

/// One field of a `partials` module's values as list text, partial 1 first, the trailing rest values left out (the
/// first entry when every partial is at rest). [`parse`] reads it back to the same values.
#[must_use]
pub fn text(values: &[f32], field: PartialField) -> String {
    let all: Vec<f32> = (1..=PARTIALS).map(|k| value(values, field, k)).collect();
    let last = (0..PARTIALS)
        .rev()
        .find(|&i| all[i].to_bits() != rest(field, i + 1).to_bits())
        .unwrap_or(0);
    all[..=last]
        .iter()
        .map(|&v| value_text(field, v))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The 16 values a list stands for (see the [module docs](self)). Errors carry the path below `to`.
///
/// # Errors
/// `bad_op` for an empty list, more than 16 entries or a value that is not a list; the parameter's own error for an
/// entry that is not a value.
pub fn parse(field: PartialField, to: &Value) -> Result<[f32; PARTIALS], (String, PatchError)> {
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
        PartialField::Ratio => {
            "ratios to the note, partial 1 first: \"1 2.32 4.25\" or [1, 2.32, 4.25]"
        }
        PartialField::Level => {
            "levels in dB, partial 1 first: \"0 -4 off -9\" or [0, -4, \"off\", -9]"
        }
        PartialField::Decay => {
            "decay times, partial 1 first: \"6s 3.5s hold 800ms\" or [6000, \"3.5s\", \"hold\"]"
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
    if entries.len() > PARTIALS {
        return bad(format!(
            "a bank has {PARTIALS} partials; found {} entries",
            entries.len()
        ));
    }
    let mut out: [f32; PARTIALS] = core::array::from_fn(|i| rest(field, i + 1));
    for (i, raw) in entries.iter().enumerate() {
        let word = |w: &[&str]| matches!(raw, RawValue::Text(t) if w.iter().any(|w| t.eq_ignore_ascii_case(w)));
        match field {
            PartialField::Level if word(&["off", "-inf"]) => out[i] = PARTIALS_OFF_DB,
            PartialField::Decay if word(&["hold", "inf"]) => out[i] = PARTIALS_HOLD_MS,
            _ => {
                out[i] = resolve_value(param(field, i + 1).spec(), raw)
                    .map_err(|e| (format!("to[{i}]"), e))?;
            }
        }
    }
    Ok(out)
}

/// The `set` ops a list makes: one per partial, in order.
#[must_use]
pub fn set_ops(id: &ModuleId, field: PartialField, values: &[f32; PARTIALS]) -> Vec<Op> {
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
        let kind = ModuleKind::Partials;
        let index = p.section(kind.section()).len();
        apply(
            &mut p,
            &Op::AddModule {
                at: Position {
                    section: kind.section(),
                    index,
                },
                module: ModuleInstance::new(ModuleId::new("partials1").unwrap(), kind),
            },
        )
        .unwrap();
        p
    }

    fn id() -> ModuleId {
        ModuleId::new("partials1").unwrap()
    }

    #[test]
    fn a_group_names_a_partials_module_only() {
        let p = patch();
        assert_eq!(
            group(&p, "partials1.ratios"),
            Some((id(), PartialField::Ratio))
        );
        assert_eq!(
            group(&p, " partials1.levels "),
            Some((id(), PartialField::Level))
        );
        assert_eq!(
            group(&p, "partials1.decays"),
            Some((id(), PartialField::Decay))
        );
        assert_eq!(group(&p, "partials1.a"), None);
        assert_eq!(group(&p, "partials2.ratios"), None);
        assert_eq!(group(&p, "osc1.levels"), None);
        assert_eq!(group(&p, "partials1.r1"), None);
    }

    /// Lane RES: a `modal` resonator's bank takes the same lists, into the same keys, and reads back the same.
    #[test]
    fn a_modal_bank_takes_the_same_lists() {
        let mut p = patch();
        let kind = ModuleKind::Modal;
        let index = p.section(kind.section()).len();
        let modal = ModuleId::new("modal1").unwrap();
        apply(
            &mut p,
            &Op::AddModule {
                at: Position {
                    section: kind.section(),
                    index,
                },
                module: ModuleInstance::new(modal.clone(), kind),
            },
        )
        .unwrap();
        assert_eq!(
            group(&p, "modal1.decays"),
            Some((modal.clone(), PartialField::Decay))
        );
        let defaults = kind.defaults();
        assert_eq!(text(&defaults, PartialField::Ratio), "1");
        assert_eq!(
            text(&defaults, PartialField::Decay),
            "2s 1s 667ms 500ms 400ms 333ms 286ms 250ms 222ms 200ms 182ms 167ms 154ms 143ms 133ms 125ms"
        );
        for (field, list) in [
            (PartialField::Ratio, "1 2.756 5.404 8.933"),
            (PartialField::Level, "0 -6 -12 off"),
            (PartialField::Decay, "3s 1.5s 600ms 250ms"),
        ] {
            let values = parse(field, &Value::from(list)).unwrap();
            for op in set_ops(&modal, field, &values) {
                apply(&mut p, &op).unwrap();
            }
            let m = p.find(&modal).unwrap().1;
            // The modes after a list take their rest (a decay's is `hold`, which a `modal` bank reads as its longest
            // ring), and trailing rests are left out of the text, a level's `off` included.
            let want = match field {
                PartialField::Level => "0 -6 -12",
                PartialField::Ratio | PartialField::Decay => list,
            };
            assert_eq!(text(&m.values, field), want);
            let k = kind.param_index("r2").unwrap();
            assert_eq!(k, crate::catalogue::PartialsParam::R2.index());
        }
    }

    #[test]
    fn the_defaults_read_as_a_held_saw() {
        let values = ModuleKind::Partials.defaults();
        assert_eq!(text(&values, PartialField::Ratio), "1");
        assert_eq!(
            text(&values, PartialField::Level),
            "0 -6 -9.5 -12 -14 -15.6 -16.9 -18.1 -19.1 -20 -20.8 -21.6 -22.3 -22.9 -23.5 -24.1"
        );
        assert_eq!(text(&values, PartialField::Decay), "hold");
        assert_eq!(
            text(&[], PartialField::Level),
            text(&values, PartialField::Level)
        );
    }

    #[test]
    fn lists_read_back_to_the_same_values() {
        let cases = [
            (
                PartialField::Ratio,
                Value::from("1 2.32 4.25, 6.63 9.38"),
                "1 2.32 4.25 6.63 9.38",
            ),
            // 1.0019055 and 1.0019054 are the same f32; the text is the shortest that reads back to it.
            (
                PartialField::Ratio,
                serde_json::json!([1, 1.0019055, "1.7936738"]),
                "1 1.0019054 1.7936738",
            ),
            (
                PartialField::Level,
                Value::from("0 -4dB OFF -9.25"),
                "0 -4 off -9.25",
            ),
            (
                PartialField::Level,
                serde_json::json!([0, "-inf", -12]),
                "0 off -12",
            ),
            (
                PartialField::Decay,
                Value::from("6s 3500 hold 812.5ms 1.25s"),
                "6s 3.5s hold 812.5ms 1250ms",
            ),
            (
                PartialField::Decay,
                serde_json::json!(["inf", 10, "60s"]),
                "hold 10ms",
            ),
        ];
        for (field, list, want) in cases {
            let values = parse(field, &list).unwrap();
            let mut q = patch();
            for op in set_ops(&id(), field, &values) {
                apply(&mut q, &op).unwrap();
            }
            let m = q.find(&id()).unwrap().1;
            assert_eq!(text(&m.values, field), want, "{list}");
            let again = parse(field, &Value::from(text(&m.values, field))).unwrap();
            assert_eq!(again.map(f32::to_bits), values.map(f32::to_bits), "{list}");
        }
        // The partials after a ratio list keep their own ratio k; after a level list they are off.
        let r = parse(PartialField::Ratio, &Value::from("1 2.32")).unwrap();
        assert_eq!(
            r[2..].to_vec(),
            (3..=16).map(|k| k as f32).collect::<Vec<_>>()
        );
        let l = parse(PartialField::Level, &Value::from("0")).unwrap();
        assert!(
            l[1..]
                .iter()
                .all(|v| v.to_bits() == PARTIALS_OFF_DB.to_bits())
        );
    }

    #[test]
    fn bad_lists_say_what_is_wrong() {
        let code = |f: PartialField, v: Value| parse(f, &v).unwrap_err();
        assert_eq!(
            code(PartialField::Ratio, Value::from("")).1.code(),
            "bad_op"
        );
        assert_eq!(
            code(PartialField::Level, Value::from(vec!["0"; 17].join(" ")))
                .1
                .code(),
            "bad_op"
        );
        assert_eq!(
            code(PartialField::Decay, serde_json::json!({"x": 1}))
                .1
                .code(),
            "bad_op"
        );
        let (path, e) = code(PartialField::Ratio, Value::from("1 2 40"));
        assert_eq!((path.as_str(), e.code()), ("to[2]", "out_of_range"));
        let (path, e) = code(PartialField::Ratio, Value::from("1 off"));
        assert_eq!((path.as_str(), e.code()), ("to[1]", "bad_value"));
        let (path, e) = code(PartialField::Decay, Value::from("1s 5ms"));
        assert_eq!((path.as_str(), e.code()), ("to[1]", "out_of_range"));
        let (path, e) = code(PartialField::Decay, Value::from("1s 5Hz"));
        assert_eq!((path.as_str(), e.code()), ("to[1]", "wrong_unit"));
        let (path, e) = code(PartialField::Level, Value::from("0 hold"));
        assert_eq!((path.as_str(), e.code()), ("to[1]", "bad_value"));
    }
}
