//! Output conventions: JSON normalisation (sorted keys, 4 significant digits) and the choice between JSON and a
//! table.

use serde::Serialize;
use serde_json::{Map, Number, Value};

/// Keys whose values stay exact: op lists, so they can be replayed (`--ops '<inverse>'`).
const EXACT_KEYS: &[&str] = &["ops", "inverse"];

/// The largest integral magnitude printed as an integer (beyond it, a float with 4 significant digits).
const MAX_EXACT_INT: f64 = 1e15;

/// A typed output as a normalised JSON value.
pub fn to_value<T: Serialize>(t: &T) -> Value {
    normalise(serde_json::to_value(t).unwrap_or_else(|e| {
        unreachable!("CLI output types always serialise: {e}");
    }))
}

/// A typed output with its keys sorted and its numbers exact (lane PRF: performances and fingerprints to pass on).
pub fn to_exact_value<T: Serialize>(t: &T) -> Value {
    sort_keys(serde_json::to_value(t).unwrap_or_else(|e| {
        unreachable!("CLI output types always serialise: {e}");
    }))
}

/// Sort object keys and round numbers: an integral number prints as an integer, any other number with 4
/// significant digits (`0.1235`, `1840`, `2.31e-5`); `-0` prints as `0`. Non-finite numbers cannot occur in
/// `serde_json` values. Values under the keys in [`EXACT_KEYS`] are left as they are.
pub fn normalise(v: Value) -> Value {
    normalise_keeping(v, &[])
}

/// A typed output as a normalised JSON value whose numbers under `exact` (and [`EXACT_KEYS`]) are left as they are
/// (lane PRF: `enth audition` keeps a clip's `perf` and `render` exact, so a clip can be played again bit for bit).
pub fn to_value_keeping<T: Serialize>(t: &T, exact: &[&str]) -> Value {
    normalise_keeping(
        serde_json::to_value(t).unwrap_or_else(|e| {
            unreachable!("CLI output types always serialise: {e}");
        }),
        exact,
    )
}

fn normalise_keeping(v: Value, exact: &[&str]) -> Value {
    match v {
        Value::Number(n) => Value::Number(round_number(&n)),
        Value::Array(a) => {
            Value::Array(a.into_iter().map(|v| normalise_keeping(v, exact)).collect())
        }
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = m.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut out = Map::new();
            for (k, v) in entries {
                let v = if EXACT_KEYS.contains(&k.as_str()) || exact.contains(&k.as_str()) {
                    sort_keys(v)
                } else {
                    normalise_keeping(v, exact)
                };
                out.insert(k, v);
            }
            Value::Object(out)
        }
        other => other,
    }
}

/// Sort object keys at every level, numbers untouched.
fn sort_keys(v: Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(sort_keys).collect()),
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = m.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k, sort_keys(v)))
                    .collect(),
            )
        }
        other => other,
    }
}

fn round_number(n: &Number) -> Number {
    if !n.is_f64() {
        return n.clone();
    }
    let x = n.as_f64().unwrap_or(0.0);
    let x = if x.fract() == 0.0 && x.abs() < MAX_EXACT_INT {
        x
    } else {
        round4(x)
    };
    if x == 0.0 {
        return Number::from(0);
    }
    if x.fract() == 0.0 && x.abs() < MAX_EXACT_INT {
        let i = x as i64;
        return Number::from(i);
    }
    Number::from_f64(x).unwrap_or_else(|| Number::from(0))
}

/// `x` rounded to 4 significant digits, by decimal formatting (exact and idempotent). A finite `x` stays finite: at
/// the very top of the range, where rounding up would pass `f64::MAX` (|x| from about 1.7975e308, which rounds to
/// 1.798e308), the last digit goes toward zero instead (`1.797e308`), as `enth-params`'s rounded display does at the
/// top of the `f32` range (lane CIS). Before, such an `x` became infinity, which JSON cannot hold.
pub fn round4(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let sci = format!("{x:.3e}");
    match sci.parse::<f64>() {
        Ok(r) if r.is_finite() => r,
        _ => last_digit_toward_zero(&sci)
            .and_then(|t| t.parse().ok())
            .unwrap_or(x),
    }
}

/// `"-1.798e308"` → `"-1.797e308"`: `{:.3e}` text (four significant digits) with its mantissa one unit in the last
/// place nearer zero. `None` for text of another shape.
fn last_digit_toward_zero(sci: &str) -> Option<String> {
    let (mantissa, exp) = sci.split_once('e')?;
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(m) => ("-", m),
        None => ("", mantissa),
    };
    let (int, frac) = mantissa.split_once('.')?;
    if int.len() != 1 || frac.len() != 3 {
        return None;
    }
    let units: u32 = format!("{int}{frac}").parse().ok()?;
    let m = units.checked_sub(1)?;
    Some(format!("{sign}{}.{:03}e{exp}", m / 1000, m % 1000))
}

/// A JSON value as one line.
pub fn line(v: &Value) -> String {
    let mut s = serde_json::to_string(v).unwrap_or_else(|e| unreachable!("values print: {e}"));
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rounds_to_four_significant_digits_and_keeps_integers() {
        let v = normalise(json!({
            "b": 1234.5678, "a": 0.000123456, "c": 3.0, "d": 65535.0, "e": -0.0, "f": 48000,
            "g": [2.71838, {"z": 1.0, "y": 0.5}], "ops": [{"to": 1234.5678}]
        }));
        assert_eq!(
            line(&v),
            "{\"a\":0.0001235,\"b\":1235,\"c\":3,\"d\":65535,\"e\":0,\"f\":48000,\
             \"g\":[2.718,{\"y\":0.5,\"z\":1}],\"ops\":[{\"to\":1234.5678}]}\n"
        );
    }

    /// An integral float of 1e15 or more gets 4 significant digits, as the doc of `MAX_EXACT_INT` says (it used to
    /// print every digit); below it, an integral float prints as an integer.
    #[test]
    fn large_integral_floats_get_four_significant_digits() {
        let r = |x: f64| {
            round_number(&Number::from_f64(x).unwrap())
                .as_f64()
                .unwrap()
        };
        assert_eq!(r(1_234_567_890_123_456.0), 1.235e15);
        assert_eq!(r(-1e20 / 3.0), -3.333e19);
        assert_eq!(r(1e15), 1e15);
        let below = round_number(&Number::from_f64(999_999_999_999_999.0).unwrap());
        assert_eq!(below.as_i64(), Some(999_999_999_999_999));
    }

    #[test]
    fn rounding_is_idempotent() {
        for x in [
            0.123_45,
            1.0 / 3.0,
            9_999.5,
            1e-9 * 7.777_7,
            -42.424_242,
            1e20 / 3.0,
        ] {
            let once = round4(x);
            assert_eq!(round4(once), once, "{x}");
        }
    }

    /// Lane CIS's note (2026-12-19): four digits of |x| from about 1.7975e308 up round past `f64::MAX`, so `round4`
    /// gave infinity and a field holding it printed `null`. The last digit goes toward zero there instead.
    #[test]
    fn rounding_at_the_top_of_f64_stays_finite() {
        #[derive(Serialize)]
        struct Out {
            x: f64,
            y: f64,
        }
        assert_eq!(round4(f64::MAX), 1.797e308);
        assert_eq!(round4(-f64::MAX), -1.797e308);
        assert_eq!(round4(1.797_5e308), 1.797e308);
        assert_eq!(round4(1.797_4e308), 1.797e308);
        assert_eq!(round4(1.7e308), 1.7e308);
        assert_eq!(round4(9.999_6e307), 1e308);
        for x in [f64::MAX, 1.797_5e308, -1.797_61e308] {
            let once = round4(x);
            assert!(once.is_finite(), "{x}");
            assert_eq!(round4(once), once, "{x}");
        }
        let v = to_value(&Out {
            x: round4(f64::MAX),
            y: round4(-f64::MAX),
        });
        assert_eq!(line(&v), "{\"x\":1.797e+308,\"y\":-1.797e+308}\n");
        assert_eq!(
            last_digit_toward_zero("1.000e5").as_deref(),
            Some("0.999e5")
        );
        assert_eq!(last_digit_toward_zero("1.0e5"), None);
    }
}
