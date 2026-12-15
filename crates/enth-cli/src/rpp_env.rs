//! **Owner: lane ENV** (2026-12-15). An enth instance's automation envelopes in a REAPER project file: read, evaluated
//! as REAPER plays them, and written over a range with every point outside it kept (`enth rpp automate`,
//! docs/agent-cli.md "Macro moves into a REAPER project"). Pure: the I/O is in `cmd/rpp_automate.rs`; the live action
//! `scripts/reaper/enth_write_automation.lua` follows the same rules on the running project.
//!
//! **The text** (REAPER 7.82, measured in the harness). After an instance's block and its `FXID`, each automated
//! parameter has a block `<PARMENV IDENT MIN MAX DEFAULT ["LANE"]` … `>` holding `EGUID`, `ACT active mode`, `VIS`,
//! `LANEHEIGHT`, `ARM`, `DEFSHAPE` and one `PT time value shape [tension …]` per point, in time order (project seconds;
//! values in `MIN..MAX`, 0-1 for enth's host parameters). `IDENT` is `INDEX:ID` in both formats: the parameter's index
//! (0-7 the macros, 8-71 the slots) and nice-plug's hash of its permanent id (`macro_1` …, [`param_ident`]), which is
//! the CLAP parameter id and the VST3 `ParamID` alike: REAPER writes `0:825615486` for macro 1 in CLAP and VST3
//! projects. Shapes: 0 linear, 1 square (hold to the next point), 2 slow start/end, 3 fast start, 4 fast end, 5
//! bezier. Before its first point an envelope holds the first point's value, after its last the last's.
//!
//! **A range written** (`[from, to)`, project seconds): the points inside it go, the points outside stay byte for
//! byte, and the curve outside the range stays what it was. A point at `from` holds the old value there (unless the
//! point before is a square one, which holds anyway, or the new curve starts at that value), then come the new points,
//! the last one square (the performance holds a control after its last move), then a point at `to` that carries the
//! old curve on: its value there and the shape of the segment it is in. Straight and square segments are cut exactly;
//! a curved one (shapes 2-5) cannot be cut without changing its shape, so a range edge inside one is refused
//! ([`EnvError::CurvedJoin`]). With no envelope, a new block goes after the instance's last envelope (or its `FXID`),
//! with the parameter's value as the patch has it at both edges, so the sound outside the range is the same.
//!
//! **Moves as points** ([`points_of_moves`]). A performance's control moves are jumps (`ramp: false`) and straight
//! glides from the previous move (`ramp: true`): each move is a point, linear when the next move glides to it and
//! square when the next one jumps; REAPER plays both shapes exactly, so nothing is approximated. A new capture of the
//! range reads the points back into the same moves (`crate::phrase::moves`).

use crate::rpp::{self, Instance};

/// REAPER's point shapes this writes: a straight line to the next point, and a hold until it.
pub const LINEAR: u8 = 0;
pub const SQUARE: u8 = 1;

/// One envelope point: project seconds, a value in the parameter's range, REAPER's shape towards the next point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub t: f64,
    pub v: f64,
    pub shape: u8,
}

/// An automation envelope of an instance, as the file has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    /// The `<PARMENV` identifier (`0:825615486`).
    pub ident: String,
    /// The parameter's index (the identifier's number).
    pub param: Option<usize>,
    /// `ACT` is not 0: REAPER plays it.
    pub active: bool,
    /// The value range (`MIN MAX` on the `<PARMENV` line; 0 and 1 for enth's parameters).
    pub min: f64,
    pub max: f64,
    /// Its `<PARMENV` line and its closing `>` (from 0).
    pub open: usize,
    pub close: usize,
    /// Its points with their lines (from 0), in file order.
    pub points: Vec<(usize, Pt)>,
    /// Automation items on the lane (`POOLEDENVINST` lines): they play over the points beneath them.
    pub automation_items: usize,
}

impl Envelope {
    /// The points alone.
    pub fn pts(&self) -> Vec<Pt> {
        self.points.iter().map(|(_, p)| *p).collect()
    }

    /// The points with values mapped to 0-1 by the envelope's range.
    pub fn unit_pts(&self) -> Vec<Pt> {
        let span = if self.max > self.min {
            self.max - self.min
        } else {
            1.0
        };
        self.points
            .iter()
            .map(|(_, p)| Pt {
                v: (p.v - self.min) / span,
                ..*p
            })
            .collect()
    }

    /// A 0-1 value in the envelope's range.
    pub fn scaled(&self, unit: f64) -> f64 {
        if self.max > self.min {
            self.min + unit * (self.max - self.min)
        } else {
            unit
        }
    }
}

/// The permanent id of host parameter `p` (0-7 `macro_1`..`macro_8`, 8-71 `slot_1`..`slot_64`): the plugin's
/// (`enth_session::bridge::HOST_PARAM_IDS`, which a session test pins).
pub fn param_id(p: usize) -> Option<String> {
    let macros = enth_patch::model::MACROS;
    if p < macros {
        Some(format!("macro_{}", p + 1))
    } else if p < rpp::HOST_PARAMS {
        Some(format!("slot_{}", p - macros + 1))
    } else {
        None
    }
}

/// nice-plug's parameter hash (`wrapper::util::hash_param_id`): `h = 31 h + byte` over the id's bytes, wrapping, with
/// the top bit cleared (VST3 keeps it for the host). The CLAP parameter id and the VST3 `ParamID` alike.
pub fn param_hash(id: &str) -> u32 {
    let mut h: u32 = 0;
    for b in id.bytes() {
        h = h.wrapping_mul(31).wrapping_add(u32::from(b));
    }
    h & !(1 << 31)
}

/// The `<PARMENV` identifier REAPER writes for host parameter `p`: `INDEX:HASH` (`0:825615486` for macro 1).
pub fn param_ident(p: usize) -> Option<String> {
    param_id(p).map(|id| format!("{p}:{}", param_hash(&id)))
}

fn number(w: Option<&String>) -> Option<f64> {
    w.and_then(|x| x.parse::<f64>().ok())
        .filter(|x| x.is_finite())
}

/// Every automation envelope of `inst` in `text` (the text [`rpp::instances`] read `inst` from), in file order.
pub fn envelopes(text: &str, inst: &Instance) -> Vec<Envelope> {
    let ls = rpp::lines(text);
    inst.envelope_lines()
        .iter()
        .filter(|(open, close)| *close > *open && *close < ls.len())
        .map(|&(open, close)| {
            let head = rpp::tokens(rpp::content(ls[open]).trim().trim_start_matches('<'));
            let ident = head.get(1).cloned().unwrap_or_default();
            let mut env = Envelope {
                param: rpp::envelope_param(&ident),
                ident,
                active: true,
                min: number(head.get(2)).unwrap_or(0.0),
                max: number(head.get(3)).unwrap_or(1.0),
                open,
                close,
                points: Vec::new(),
                automation_items: 0,
            };
            let mut depth = 0usize;
            for (n, raw) in ls.iter().enumerate().take(close).skip(open + 1) {
                let line = rpp::content(raw).trim();
                if line.starts_with('<') {
                    depth += 1;
                    continue;
                }
                if line == ">" {
                    depth = depth.saturating_sub(1);
                    continue;
                }
                if depth > 0 {
                    continue;
                }
                let w = rpp::tokens(line);
                match w.first().map(String::as_str) {
                    Some("ACT") => env.active = w.get(1).is_none_or(|v| v != "0"),
                    Some("POOLEDENVINST") => env.automation_items += 1,
                    Some("PT") => {
                        if let (Some(t), Some(v)) = (number(w.get(1)), number(w.get(2))) {
                            let shape = w.get(3).and_then(|s| s.parse().ok()).unwrap_or(LINEAR);
                            env.points.push((n, Pt { t, v, shape }));
                        }
                    }
                    _ => {}
                }
            }
            env
        })
        .collect()
}

/// A range edge falls inside a curved segment (from one point's time to the next's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curved {
    pub from_s: f64,
    pub to_s: f64,
}

fn lerp(a: Pt, b: Pt, t: f64) -> f64 {
    if b.t <= a.t {
        return b.v;
    }
    a.v + (b.v - a.v) * ((t - a.t) / (b.t - a.t))
}

/// The value an envelope has just before `t` (approached from the left), `rest` when it has no point. Exact for
/// straight and square segments; a curved segment that runs past `t` is [`Curved`].
pub fn value_before(pts: &[Pt], t: f64, rest: f64) -> Result<f64, Curved> {
    let Some(a) = pts.iter().rposition(|p| p.t < t) else {
        return Ok(pts.first().map_or(rest, |p| p.v));
    };
    let pa = pts[a];
    match (pa.shape, pts.get(a + 1).copied()) {
        (_, None) | (SQUARE, _) => Ok(pa.v),
        (LINEAR, Some(b)) => Ok(lerp(pa, b, t)),
        (_, Some(b)) if b.t == t => Ok(b.v),
        (_, Some(b)) => Err(Curved {
            from_s: pa.t,
            to_s: b.t,
        }),
    }
}

/// The value an envelope has from `t` on (REAPER's value at `t`) and the shape of the segment it is in: what a point
/// at `t` needs to carry the curve on. `rest` when it has no point. A curved segment `t` falls inside is [`Curved`].
pub fn value_after(pts: &[Pt], t: f64, rest: f64) -> Result<(f64, u8), Curved> {
    let Some(c) = pts.iter().rposition(|p| p.t <= t) else {
        return Ok((pts.first().map_or(rest, |p| p.v), SQUARE));
    };
    let pc = pts[c];
    match (pc.shape, pts.get(c + 1).copied()) {
        (_, None) | (SQUARE, _) => Ok((pc.v, SQUARE)),
        (LINEAR, Some(d)) => Ok((lerp(pc, d, t), LINEAR)),
        (shape, Some(_)) if pc.t == t => Ok((pc.v, shape)),
        (_, Some(d)) => Err(Curved {
            from_s: pc.t,
            to_s: d.t,
        }),
    }
}

/// A control's moves (`(time_s, value, ramp)` in time order) as the points that play them: each move a point, linear
/// when the next move glides to it and square when the next one jumps (or none follows). A control first moved after
/// 0, or by a glide, starts from `rest` at 0 (where the patch leaves it).
pub fn points_of_moves(moves: &[(f64, f64, bool)], rest: f64) -> Vec<Pt> {
    let mut out = Vec::with_capacity(moves.len() + 1);
    if let Some(&(t, _, ramp)) = moves.first()
        && t > 0.0
    {
        out.push(Pt {
            t: 0.0,
            v: rest,
            shape: if ramp { LINEAR } else { SQUARE },
        });
    }
    for (k, &(t, v, _)) in moves.iter().enumerate() {
        let glide_next = moves.get(k + 1).is_some_and(|m| m.2);
        out.push(Pt {
            t,
            v,
            shape: if glide_next { LINEAR } else { SQUARE },
        });
    }
    out
}

/// The part of a curve (straight and square segments only, as [`points_of_moves`] gives) inside `[from, to]`: a point
/// at `from` with the curve's value there (unless one is there), the points inside, a point at `to` when a straight
/// segment runs past it, and the last point square (the curve holds after it).
pub fn restrict(pts: &[Pt], from: f64, to: f64, rest: f64) -> Vec<Pt> {
    let mut out = Vec::new();
    if !pts.iter().any(|p| p.t == from) {
        let (v, shape) = value_after(pts, from, rest).unwrap_or((rest, SQUARE));
        out.push(Pt { t: from, v, shape });
    }
    out.extend(pts.iter().filter(|p| p.t >= from && p.t <= to).copied());
    if let Some(&last) = out.last()
        && last.t < to
        && last.shape == LINEAR
        && pts.iter().any(|p| p.t > to)
    {
        let (v, _) = value_after(pts, to, rest).unwrap_or((last.v, SQUARE));
        out.push(Pt {
            t: to,
            v,
            shape: SQUARE,
        });
    }
    if let Some(last) = out.last_mut() {
        last.shape = SQUARE;
    }
    out
}

/// Why an envelope cannot be written.
#[derive(Clone, Debug, PartialEq)]
pub enum EnvError {
    /// The parameter has an envelope with points, and replacing was not asked for: how many points, and how many of
    /// them are inside the range.
    Exists {
        param: usize,
        points: usize,
        inside: usize,
    },
    /// A range edge (`start` or `end`) falls inside a curved segment of the envelope.
    CurvedJoin {
        param: usize,
        edge: &'static str,
        curve: Curved,
    },
    /// The envelope has automation items, which play over the points beneath them.
    AutomationItems { param: usize, count: usize },
    /// Two envelope blocks name the parameter.
    Twice { param: usize },
    /// The instance has no `FXID` line to put a new envelope after.
    NoFxid,
}

/// One edge of the range: the old curve's value outside it and the new one's inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Join {
    /// `start` or `end`.
    pub edge: &'static str,
    pub at_s: f64,
    /// The envelope's value outside the range at the edge, kept (0-1).
    pub outside: f64,
    /// The new curve's value inside it at the edge (0-1).
    pub inside: f64,
}

/// One envelope to write: the points that replace the range (joins included), in the parameter's range.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// The host parameter (0-71).
    pub param: usize,
    /// The range `[from_s, to_s)` replaced (project seconds).
    pub from_s: f64,
    pub to_s: f64,
    /// Its points in the range, in time order: a join at `from_s` when one is needed, the new points, a join at `to_s`.
    pub points: Vec<Pt>,
    /// It had an envelope block.
    pub existed: bool,
    /// The existing envelope is inactive (`ACT 0`): what is written does not play until it is made active.
    pub inactive: bool,
    /// Points removed from inside the range, kept before it, kept from its end on.
    pub removed: usize,
    pub kept_before: usize,
    pub kept_after: usize,
    /// The two edges.
    pub joins: Vec<Join>,
}

/// The envelope of `param` among `envs`, if it has one.
pub fn find(envs: &[Envelope], param: usize) -> Result<Option<&Envelope>, EnvError> {
    let mut it = envs.iter().filter(|e| e.param == Some(param));
    let first = it.next();
    if it.next().is_some() {
        return Err(EnvError::Twice { param });
    }
    Ok(first)
}

/// What writing `new` (0-1 values, project seconds, inside `[from, to]`, as [`restrict`] gives) over `[from, to)` of
/// `param`'s envelope `old` does. `rest` (0-1) is the parameter's value in the patch: an envelope with no points plays
/// it. Refuses an envelope with points unless `replace`.
pub fn plan(
    param: usize,
    old: Option<&Envelope>,
    new: &[Pt],
    from: f64,
    to: f64,
    rest: f64,
    replace: bool,
) -> Result<Planned, EnvError> {
    let old_pts: Vec<Pt> = old.map(Envelope::unit_pts).unwrap_or_default();
    if let Some(e) = old {
        if e.automation_items > 0 {
            return Err(EnvError::AutomationItems {
                param,
                count: e.automation_items,
            });
        }
        if !old_pts.is_empty() && !replace {
            return Err(EnvError::Exists {
                param,
                points: old_pts.len(),
                inside: old_pts.iter().filter(|p| p.t >= from && p.t < to).count(),
            });
        }
    }
    let curved =
        |edge: &'static str| move |curve: Curved| EnvError::CurvedJoin { param, edge, curve };
    let left = value_before(&old_pts, from, rest).map_err(curved("start"))?;
    let kept_at_to = old_pts.iter().any(|p| p.t == to);
    let right = if kept_at_to {
        None
    } else {
        Some(value_after(&old_pts, to, rest).map_err(curved("end"))?)
    };
    let before_holds = old_pts
        .iter()
        .rposition(|p| p.t < from)
        .is_some_and(|i| old_pts[i].shape == SQUARE);
    let first = new.first().map_or(left, |p| p.v);
    let last = new.last().map_or(first, |p| p.v);
    let mut points = Vec::with_capacity(new.len() + 2);
    if left != first && !before_holds {
        points.push(Pt {
            t: from,
            v: left,
            shape: SQUARE,
        });
    }
    points.extend_from_slice(new);
    let end_value = match right {
        Some((v, shape)) => {
            points.push(Pt { t: to, v, shape });
            v
        }
        None => old_pts.iter().find(|p| p.t == to).map_or(rest, |p| p.v),
    };
    let scale = |p: Pt| Pt {
        v: old.map_or(p.v, |e| e.scaled(p.v)),
        ..p
    };
    Ok(Planned {
        param,
        from_s: from,
        to_s: to,
        points: points.into_iter().map(scale).collect(),
        existed: old.is_some(),
        inactive: old.is_some_and(|e| !e.active),
        removed: old_pts.iter().filter(|p| p.t >= from && p.t < to).count(),
        kept_before: old_pts.iter().filter(|p| p.t < from).count(),
        kept_after: old_pts.iter().filter(|p| p.t >= to).count(),
        joins: vec![
            Join {
                edge: "start",
                at_s: from,
                outside: left,
                inside: first,
            },
            Join {
                edge: "end",
                at_s: to,
                outside: end_value,
                inside: last,
            },
        ],
    })
}

/// A number as REAPER's project text has it: the shortest decimal that reads back to the same `f64`, no exponent.
pub fn num(x: f64) -> String {
    if x == 0.0 {
        return "0".to_owned();
    }
    format!("{x}")
}

/// The line ending of `line` (`\r\n`, `\n`, or none for a last line without one).
fn ending(line: &str) -> &'static str {
    if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

fn indent(line: &str) -> &str {
    let t = line.trim_start();
    &line[..line.len() - t.len()]
}

/// A deterministic GUID for a new envelope (`EGUID`), from the instance's GUID and the parameter: the same write gives
/// the same file.
fn eguid(fx_guid: &str, param: usize) -> String {
    let a = rpp::fnv1a64_of(format!("{fx_guid}:{param}:a").as_bytes());
    let b = rpp::fnv1a64_of(format!("{fx_guid}:{param}:b").as_bytes());
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:04X}-{:012X}}}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xffff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

/// `text` with every planned envelope written into `inst` (an instance [`rpp::instances`] read from `text`): an existing
/// block keeps every line but the points inside its range, which the planned points replace in place; a new block
/// goes after the instance's last envelope, or its `FXID`. Every other line is the file's.
pub fn write(text: &str, inst: &Instance, plans: &[Planned]) -> Result<String, EnvError> {
    let ls = rpp::lines(text);
    let envs = envelopes(text, inst);
    let mut edits: Vec<(usize, usize, Vec<String>)> = Vec::new();
    let mut fresh_blocks: Vec<String> = Vec::new();
    let anchor = inst
        .envelope_lines()
        .last()
        .map(|&(_, close)| close)
        .or(inst.fxid_line());
    for p in plans {
        if let Some(e) = find(&envs, p.param)? {
            let end = ending(ls[e.open]);
            let pt_indent = e.points.first().map_or_else(
                || format!("{}  ", indent(ls[e.open])),
                |(n, _)| indent(ls[*n]).to_owned(),
            );
            let fresh: Vec<String> = p
                .points
                .iter()
                .map(|q| format!("{pt_indent}PT {} {} {}{end}", num(q.t), num(q.v), q.shape))
                .collect();
            let mut block = Vec::new();
            let mut emitted = false;
            for (n, raw) in ls.iter().enumerate().take(e.close + 1).skip(e.open) {
                let point = e.points.iter().find(|(l, _)| *l == n).map(|(_, q)| *q);
                let inside = point.is_some_and(|q| q.t >= p.from_s && q.t < p.to_s);
                let after = point.is_some_and(|q| q.t >= p.to_s) || n == e.close;
                if (inside || after) && !emitted {
                    block.extend(fresh.iter().cloned());
                    emitted = true;
                }
                if !inside {
                    block.push((*raw).to_owned());
                }
            }
            edits.push((e.open, e.close + 1, block));
        } else {
            let at = anchor.ok_or(EnvError::NoFxid)?;
            let end = ending(ls[at]);
            let ind = indent(ls[inst.fxid_line().unwrap_or(at)]).to_owned();
            let ident = param_ident(p.param).unwrap_or_else(|| p.param.to_string());
            let guid = eguid(inst.fx_guid.as_deref().unwrap_or(""), p.param);
            fresh_blocks.push(format!("{ind}<PARMENV {ident} 0 1 0.5{end}"));
            for line in [
                format!("EGUID {guid}"),
                "ACT 1 -1".to_owned(),
                "VIS 1 1 1".to_owned(),
                "LANEHEIGHT 0 0".to_owned(),
                "ARM 1".to_owned(),
                "DEFSHAPE 0 -1 -1".to_owned(),
            ] {
                fresh_blocks.push(format!("{ind}  {line}{end}"));
            }
            for q in &p.points {
                fresh_blocks.push(format!(
                    "{ind}  PT {} {} {}{end}",
                    num(q.t),
                    num(q.v),
                    q.shape
                ));
            }
            fresh_blocks.push(format!("{ind}>{end}"));
        }
    }
    if !fresh_blocks.is_empty() {
        let at = anchor.ok_or(EnvError::NoFxid)? + 1;
        edits.push((at, at, fresh_blocks));
    }
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out: Vec<String> = ls.iter().map(|l| (*l).to_owned()).collect();
    for (start, end, lines) in edits {
        out.splice(start..end, lines);
    }
    Ok(out.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(t: f64, v: f64, shape: u8) -> Pt {
        Pt { t, v, shape }
    }

    #[test]
    fn the_ids_are_the_ones_reaper_wrote() {
        // REAPER 7.82's own saves (CLAP and VST3): `<PARMENV 0:825615486 …`, `8:1248030256`, `71:34232479`.
        assert_eq!(param_ident(0).as_deref(), Some("0:825615486"));
        assert_eq!(param_ident(1).as_deref(), Some("1:825615487"));
        assert_eq!(param_ident(8).as_deref(), Some("8:1248030256"));
        assert_eq!(param_ident(71).as_deref(), Some("71:34232479"));
        assert_eq!(param_ident(72), None);
    }

    #[test]
    fn values_follow_reaper_shapes_on_both_sides() {
        let e = [
            pt(0.0, 0.2, LINEAR),
            pt(2.0, 0.6, SQUARE),
            pt(4.0, 0.1, 2),
            pt(6.0, 0.9, LINEAR),
        ];
        assert_eq!(value_before(&e, 1.0, 0.5), Ok(0.4));
        assert_eq!(value_after(&e, 1.0, 0.5), Ok((0.4, LINEAR)));
        // A square point holds to the next, which takes over at its time.
        assert_eq!(value_before(&e, 4.0, 0.5), Ok(0.6));
        assert_eq!(value_after(&e, 3.0, 0.5), Ok((0.6, SQUARE)));
        // Inside the curve from 4 to 6: refused; at its ends, exact.
        let c = Curved {
            from_s: 4.0,
            to_s: 6.0,
        };
        assert_eq!(value_before(&e, 5.0, 0.5), Err(c));
        assert_eq!(value_after(&e, 5.0, 0.5), Err(c));
        assert_eq!(value_before(&e, 6.0, 0.5), Ok(0.9));
        assert_eq!(value_after(&e, 4.0, 0.5), Ok((0.1, 2)));
        // Before the first point and after the last: held; no point at all: the rest value.
        assert_eq!(value_before(&e[1..], 1.0, 0.5), Ok(0.6));
        assert_eq!(value_after(&e, 9.0, 0.5), Ok((0.9, SQUARE)));
        assert_eq!(value_after(&[], 1.0, 0.5), Ok((0.5, SQUARE)));
    }

    #[test]
    fn moves_become_points_that_play_them() {
        // A gesture's form: a jump at 0, then glides.
        let moves = [
            (0.0, 0.3, false),
            (0.5, 0.3, true),
            (1.0, 0.8, true),
            (2.0, 0.1, false),
        ];
        assert_eq!(
            points_of_moves(&moves, 0.5),
            vec![
                pt(0.0, 0.3, LINEAR),
                pt(0.5, 0.3, LINEAR),
                pt(1.0, 0.8, SQUARE),
                pt(2.0, 0.1, SQUARE)
            ]
        );
        // First moved later, or by a glide: from the patch's value at 0.
        assert_eq!(
            points_of_moves(&[(1.0, 0.8, true)], 0.5),
            vec![pt(0.0, 0.5, LINEAR), pt(1.0, 0.8, SQUARE)]
        );
        assert_eq!(
            points_of_moves(&[(1.0, 0.8, false)], 0.5),
            vec![pt(0.0, 0.5, SQUARE), pt(1.0, 0.8, SQUARE)]
        );
    }

    #[test]
    fn restricting_cuts_lines_exactly() {
        let c = [
            pt(0.0, 0.0, LINEAR),
            pt(2.0, 1.0, LINEAR),
            pt(4.0, 0.0, SQUARE),
        ];
        assert_eq!(
            restrict(&c, 1.0, 3.0, 0.5),
            vec![
                pt(1.0, 0.5, LINEAR),
                pt(2.0, 1.0, LINEAR),
                pt(3.0, 0.5, SQUARE)
            ]
        );
        // The whole curve: the last point square.
        assert_eq!(
            restrict(&c, 0.0, 5.0, 0.5),
            vec![
                pt(0.0, 0.0, LINEAR),
                pt(2.0, 1.0, LINEAR),
                pt(4.0, 0.0, SQUARE)
            ]
        );
    }

    #[test]
    fn joins_keep_the_curve_outside_the_range() {
        let old = [
            pt(0.0, 0.2, LINEAR),
            pt(2.0, 0.2, LINEAR),
            pt(4.0, 0.7, LINEAR),
            pt(6.5, 0.3, LINEAR),
        ];
        let new = [pt(0.5, 0.9, LINEAR), pt(3.0, 0.1, SQUARE)];
        let env = Envelope {
            ident: "0:825615486".into(),
            param: Some(0),
            active: true,
            min: 0.0,
            max: 1.0,
            open: 0,
            close: 5,
            points: old.iter().enumerate().map(|(i, p)| (i + 1, *p)).collect(),
            automation_items: 0,
        };
        assert!(matches!(
            plan(0, Some(&env), &new, 0.5, 6.0, 0.2, false),
            Err(EnvError::Exists {
                points: 4,
                inside: 2,
                ..
            })
        ));
        let p = plan(0, Some(&env), &new, 0.5, 6.0, 0.2, true).unwrap();
        let want_end = 0.7 + (0.3 - 0.7) * (2.0 / 2.5);
        assert_eq!(
            p.points,
            vec![
                pt(0.5, 0.2, SQUARE),
                pt(0.5, 0.9, LINEAR),
                pt(3.0, 0.1, SQUARE),
                pt(6.0, want_end, LINEAR)
            ]
        );
        assert_eq!((p.removed, p.kept_before, p.kept_after), (2, 1, 1));
        // The written envelope plays the old curve outside the range and the new one inside.
        let mut all: Vec<Pt> = old.iter().copied().filter(|q| q.t < 0.5).collect();
        all.extend(p.points.iter().copied());
        all.extend(old.iter().copied().filter(|q| q.t >= 6.0));
        for t in [0.0, 0.25, 0.49, 6.0, 6.2, 7.0] {
            let a = value_after(&old, t, 0.2).unwrap().0;
            let b = value_after(&all, t, 0.2).unwrap().0;
            assert!((a - b).abs() < 1e-12, "{t}: {a} {b}");
        }
        assert!((value_after(&all, 1.0, 0.2).unwrap().0 - (0.9 + (0.1 - 0.9) * 0.2)).abs() < 1e-12);
        assert_eq!(value_after(&all, 5.0, 0.2).unwrap().0, 0.1);
        // A range edge inside a curve is refused.
        let curved = Envelope {
            points: vec![(1, pt(0.0, 0.5, 2)), (2, pt(1.0, 0.8, LINEAR))],
            ..env
        };
        assert!(matches!(
            plan(0, Some(&curved), &new, 0.5, 6.0, 0.2, true),
            Err(EnvError::CurvedJoin { edge: "start", .. })
        ));
    }

    #[test]
    fn no_envelope_plays_the_patch_value_outside() {
        let new = [pt(1.0, 0.9, LINEAR), pt(2.0, 0.1, SQUARE)];
        let p = plan(2, None, &new, 1.0, 3.0, 0.4, false).unwrap();
        assert_eq!(
            p.points,
            vec![
                pt(1.0, 0.4, SQUARE),
                pt(1.0, 0.9, LINEAR),
                pt(2.0, 0.1, SQUARE),
                pt(3.0, 0.4, SQUARE)
            ]
        );
        assert!(!p.existed);
    }
}
