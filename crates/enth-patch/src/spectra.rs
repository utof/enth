//! The compact text of a `spectrum` module's two spectra (lane SPC, 2026-12-14): `<id>.a` and `<id>.b` stand for the
//! 24 levels `a1` … `a24` and `b1` … `b24` at once, as a list of dB values, harmonic 1 first, `off` for −60 dB:
//!
//! ```text
//! {"set": "spectrum1.a", "to": "0 -6 -9.5 off -14"}      a string, entries split by spaces or commas
//! {"set": "spectrum1.b", "to": [0, -6, "off", -12]}      or a JSON array of numbers and strings
//! enth apply p.patch.json --set 'spectrum1.a=0 -6 -9.5'  the --set sugar (spaces: commas split pairs there)
//! enth get p.patch.json spectrum1.a                      -> "0 -6 -9.5 -12 …" (trailing offs left out)
//! ```
//!
//! An entry is a level in dB (`-6`, `-6dB`) within −60 … 0, or `off` (also `-inf`); the harmonics after the last
//! entry are off, so a list says the whole spectrum. A list becomes one `set` op per level, all 24, in harmonic
//! order: plain [`Op::SetParam`]s, so undo, the inverse ops and the patch file are those of 24 single `set`s. A
//! list of more than 24 entries, or of none, is `bad_op`; an entry that is not a level is the parameter's own error
//! (`bad_value`, `out_of_range`) with the entry's path (`to[3]`).

use std::fmt::Write as _;

use serde_json::Value;

use crate::addr::{ModuleId, ParamAddr};
use crate::catalogue::{
    ModuleKind, SPECTRUM_HARMONICS, SPECTRUM_OFF_DB, SpectrumParam, spectrum_level_param,
};
use crate::error::PatchError;
use crate::file::{RawValue, resolve_value};
use crate::model::Patch;
use crate::ops::Op;

/// The two spectra of a `spectrum` module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// `<id>.a`: `a1` … `a24`.
    A,
    /// `<id>.b`: `b1` … `b24`.
    B,
}

impl Which {
    /// `a` or `b`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Which::A => "a",
            Which::B => "b",
        }
    }

    const fn is_b(self) -> bool {
        matches!(self, Which::B)
    }
}

/// `<id>.a` or `<id>.b` naming a `spectrum` module of `patch` (or a `pad`, lane PAD, whose levels are the same
/// parameters at the same indices): the module's id and which spectrum. `None` for any other text, so callers fall
/// back to a plain address.
#[must_use]
pub fn group(patch: &Patch, text: &str) -> Option<(ModuleId, Which)> {
    let (id, key) = text.trim().rsplit_once('.')?;
    let which = match key {
        "a" => Which::A,
        "b" => Which::B,
        _ => return None,
    };
    let id = ModuleId::new(id).ok()?;
    let (_, m) = patch.find(&id)?;
    matches!(m.kind, ModuleKind::Spectrum | ModuleKind::Pad).then_some((id, which))
}

/// The level of harmonic `k` (1-based) of `which` in a `spectrum` module's values (its default when missing).
fn level(values: &[f32], which: Which, k: usize) -> f32 {
    spectrum_level_param(which.is_b(), k).map_or(SPECTRUM_OFF_DB, |p| {
        values.get(p.index()).copied().unwrap_or(p.spec().default)
    })
}

/// One level as list text: `off` at the bottom of the range, else the shortest decimal that reads back to the same
/// `f32` (`-9.5`, `0`, `-6.0206`).
fn level_text(v: f32) -> String {
    if v <= SPECTRUM_OFF_DB {
        "off".to_owned()
    } else if v == 0.0 {
        "0".to_owned()
    } else {
        format!("{v}")
    }
}

/// A spectrum of a `spectrum` module's values as list text, harmonic 1 first, the trailing offs left out (`off` when
/// every harmonic is off). [`parse`] reads it back to the same values.
#[must_use]
pub fn text(values: &[f32], which: Which) -> String {
    let levels: Vec<f32> = (1..=SPECTRUM_HARMONICS)
        .map(|k| level(values, which, k))
        .collect();
    let last = levels.iter().rposition(|&v| v > SPECTRUM_OFF_DB);
    match last {
        None => "off".to_owned(),
        Some(last) => levels[..=last]
            .iter()
            .map(|&v| level_text(v))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// The 24 levels a list stands for (see the [module docs](self)). Errors carry the path below `to`.
///
/// # Errors
/// `bad_op` for an empty list, more than 24 entries or a value that is not a list; the parameter's own error for an
/// entry that is not a level.
pub fn parse(which: Which, to: &Value) -> Result<[f32; SPECTRUM_HARMONICS], (String, PatchError)> {
    let bad = |message: String| {
        Err((
            "to".to_owned(),
            PatchError::BadOp {
                verb: "set",
                message,
            },
        ))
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
        _ => {
            return bad(format!(
                "a spectrum is a list of levels in dB, harmonic 1 first: \"0 -6 -9.5 off\" or [0, -6, -9.5, \"off\"]; found {to}"
            ));
        }
    };
    if entries.is_empty() {
        return bad(
            "give at least one level (dB, harmonic 1 first; `off` for a silent harmonic)"
                .to_owned(),
        );
    }
    if entries.len() > SPECTRUM_HARMONICS {
        return bad(format!(
            "a spectrum has {SPECTRUM_HARMONICS} harmonics; found {} levels",
            entries.len()
        ));
    }
    let mut out = [SPECTRUM_OFF_DB; SPECTRUM_HARMONICS];
    for (i, raw) in entries.iter().enumerate() {
        let off = matches!(raw, RawValue::Text(t) if t.eq_ignore_ascii_case("off") || t.eq_ignore_ascii_case("-inf"));
        if off {
            continue;
        }
        let param = spectrum_level_param(which.is_b(), i + 1).expect("i < SPECTRUM_HARMONICS");
        out[i] = resolve_value(param.spec(), raw).map_err(|e| (format!("to[{i}]"), e))?;
    }
    Ok(out)
}

/// The `set` ops a list makes: one per harmonic, in order.
#[must_use]
pub fn set_ops(id: &ModuleId, which: Which, levels: &[f32; SPECTRUM_HARMONICS]) -> Vec<Op> {
    levels
        .iter()
        .enumerate()
        .map(|(i, &value)| {
            let p: SpectrumParam =
                spectrum_level_param(which.is_b(), i + 1).expect("i < SPECTRUM_HARMONICS");
            Op::SetParam {
                addr: ParamAddr::module(id.clone(), p.spec().key).expect("a catalogue key"),
                value,
            }
        })
        .collect()
}

/// A plain-words summary of one spectrum, for `enth explain`: how many harmonics sound, the loudest three, the
/// slope and the odd harmonics' share of the energy above the fundamental.
#[must_use]
pub fn summary(values: &[f32], which: Which) -> String {
    let on: Vec<(usize, f32)> = (1..=SPECTRUM_HARMONICS)
        .map(|k| (k, level(values, which, k)))
        .filter(|&(_, v)| v > SPECTRUM_OFF_DB)
        .collect();
    if on.is_empty() {
        return "silent (every harmonic off)".to_owned();
    }
    let mut loudest = on.clone();
    loudest.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let top: Vec<String> = loudest
        .iter()
        .take(3)
        .map(|(k, v)| format!("{k} ({} dB)", level_text(*v)))
        .collect();
    let mut t = format!(
        "{} of {SPECTRUM_HARMONICS} harmonics on, the loudest {}",
        on.len(),
        top.join(", ")
    );
    // Least-squares slope of the level against log2 k, over the harmonics that sound.
    if on.len() >= 2 {
        let xs: Vec<f64> = on.iter().map(|(k, _)| libm::log2(*k as f64)).collect();
        let ys: Vec<f64> = on.iter().map(|(_, v)| f64::from(*v)).collect();
        let n = xs.len() as f64;
        let (mx, my) = (xs.iter().sum::<f64>() / n, ys.iter().sum::<f64>() / n);
        let sxx: f64 = xs.iter().map(|x| (x - mx) * (x - mx)).sum();
        if sxx > 0.0 {
            let sxy: f64 = xs.iter().zip(&ys).map(|(x, y)| (x - mx) * (y - my)).sum();
            let _ = write!(t, ", about {:+.1} dB per octave", sxy / sxx);
        }
    }
    let power = |v: f32| libm::pow(10.0, f64::from(v) / 10.0);
    let above: f64 = on
        .iter()
        .filter(|(k, _)| *k >= 2)
        .map(|(_, v)| power(*v))
        .sum();
    if above > 0.0 {
        let odd: f64 = on
            .iter()
            .filter(|(k, _)| *k >= 3 && k % 2 == 1)
            .map(|(_, v)| power(*v))
            .sum();
        let _ = write!(
            t,
            ", odd harmonics {:.0} % of the energy above the fundamental",
            100.0 * odd / above
        );
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addr::Position;
    use crate::model::ModuleInstance;
    use crate::ops::apply;

    fn patch() -> Patch {
        let mut p = Patch::init();
        let kind = ModuleKind::Spectrum;
        let index = p.section(kind.section()).len();
        apply(
            &mut p,
            &Op::AddModule {
                at: Position {
                    section: kind.section(),
                    index,
                },
                module: ModuleInstance::new(ModuleId::new("spectrum1").unwrap(), kind),
            },
        )
        .unwrap();
        p
    }

    #[test]
    fn a_group_names_a_spectrum_module_only() {
        let p = patch();
        assert_eq!(
            group(&p, "spectrum1.a"),
            Some((ModuleId::new("spectrum1").unwrap(), Which::A))
        );
        assert_eq!(
            group(&p, " spectrum1.b "),
            Some((ModuleId::new("spectrum1").unwrap(), Which::B))
        );
        assert_eq!(group(&p, "spectrum1.c"), None);
        assert_eq!(group(&p, "spectrum2.a"), None);
        assert_eq!(group(&p, "osc1.a"), None);
        assert_eq!(group(&p, "spectrum1.morph"), None);
    }

    /// Lane PAD: a `pad`'s profiles are `spectrum`'s parameters at the same indices, so the same lists name them.
    #[test]
    fn a_group_names_a_pad_module_too() {
        let mut p = Patch::init();
        let kind = ModuleKind::Pad;
        let index = p.section(kind.section()).len();
        apply(
            &mut p,
            &Op::AddModule {
                at: Position {
                    section: kind.section(),
                    index,
                },
                module: ModuleInstance::new(ModuleId::new("pad1").unwrap(), kind),
            },
        )
        .unwrap();
        assert_eq!(
            group(&p, "pad1.b"),
            Some((ModuleId::new("pad1").unwrap(), Which::B))
        );
        let values = ModuleKind::Pad.defaults();
        assert_eq!(
            text(&values, Which::A),
            text(&ModuleKind::Spectrum.defaults(), Which::A)
        );
        let ops = set_ops(
            &ModuleId::new("pad1").unwrap(),
            Which::B,
            &[-6.0; SPECTRUM_HARMONICS],
        );
        for op in &ops {
            apply(&mut p, op).unwrap();
        }
        let (_, m) = p.find(&ModuleId::new("pad1").unwrap()).unwrap();
        assert_eq!(
            text(&m.values, Which::B),
            ["-6"; SPECTRUM_HARMONICS].join(" ")
        );
    }

    #[test]
    fn the_defaults_read_as_a_saw_and_a_square() {
        let values = ModuleKind::Spectrum.defaults();
        assert_eq!(
            text(&values, Which::A),
            "0 -6 -9.5 -12 -14 -15.6 -16.9 -18.1 -19.1 -20 -20.8 -21.6 -22.3 -22.9 -23.5 -24.1 -24.6 -25.1 -25.6 -26 -26.4 -26.8 -27.2 -27.6"
        );
        assert_eq!(
            text(&values, Which::B),
            "0 off -9.5 off -14 off -16.9 off -19.1 off -20.8 off -22.3 off -23.5 off -24.6 off -25.6 off -26.4 off -27.2"
        );
        assert!(summary(&values, Which::B).contains("odd harmonics 100 %"));
        assert!(
            summary(&values, Which::A).contains("about -6.0 dB per octave"),
            "{}",
            summary(&values, Which::A)
        );
    }

    #[test]
    fn a_list_reads_back_to_the_same_values() {
        let p = patch();
        let id = ModuleId::new("spectrum1").unwrap();
        for list in [
            Value::from("0 -6 -9.5 off -14.25"),
            Value::from("0,-6dB, -9.5,OFF,-14.25"),
            serde_json::json!([0, "-6", -9.5, "-inf", -14.25]),
        ] {
            let levels = parse(Which::B, &list).unwrap();
            assert_eq!(&levels[..6], &[0.0, -6.0, -9.5, -60.0, -14.25, -60.0]);
            let mut q = p.clone();
            for op in set_ops(&id, Which::B, &levels) {
                apply(&mut q, &op).unwrap();
            }
            let m = q.find(&id).unwrap().1;
            assert_eq!(text(&m.values, Which::B), "0 -6 -9.5 off -14.25");
            assert_eq!(
                text(&m.values, Which::A),
                text(&ModuleKind::Spectrum.defaults(), Which::A)
            );
            let again = parse(Which::B, &Value::from(text(&m.values, Which::B))).unwrap();
            assert_eq!(again, levels);
        }
        assert_eq!(
            text(&[], Which::A),
            text(&ModuleKind::Spectrum.defaults(), Which::A)
        );
    }

    #[test]
    fn bad_lists_say_what_is_wrong() {
        let code = |v: Value| parse(Which::A, &v).unwrap_err();
        assert_eq!(code(Value::from("")).1.code(), "bad_op");
        assert_eq!(code(Value::from(" , ")).1.code(), "bad_op");
        assert_eq!(
            code(Value::from(vec!["0"; 25].join(" "))).1.code(),
            "bad_op"
        );
        assert_eq!(code(serde_json::json!({"x": 1})).1.code(), "bad_op");
        let (path, e) = code(Value::from("0 -6 -70"));
        assert_eq!((path.as_str(), e.code()), ("to[2]", "out_of_range"));
        let (path, e) = code(Value::from("0 loud"));
        assert_eq!((path.as_str(), e.code()), ("to[1]", "bad_value"));
        let (path, e) = code(Value::from("0 -6Hz"));
        assert_eq!((path.as_str(), e.code()), ("to[1]", "wrong_unit"));
    }
}
