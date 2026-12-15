//! The judge on signals made here: an identical candidate scores 0, gain alone changes the level and not the
//! distance, a detuned candidate is caught, a second harmonic family is found and named, and the band focus reads
//! a band. Kept short: enth-cli is built without optimisation in dev.

use std::f64::consts::TAU;

use super::*;

const F0: f64 = 110.0;
const LEN_S: f64 = 1.0;

fn voice(hz: f64) -> Voice {
    let m = 69.0 + 12.0 * math::log2(hz / 440.0);
    Voice {
        label: "A2".to_owned(),
        from_s: 0.0,
        until_s: LEN_S + 1.0,
        points: vec![(0.0, m)],
    }
}

fn spec(role: Role, partials: bool, lo: f64, hi: f64) -> WindowSpec {
    WindowSpec {
        name: "w".to_owned(),
        start_s: 0.0,
        end_s: LEN_S,
        role,
        weight: 1.0,
        bound_db: 1.5,
        level_bound_db: 1.0,
        drown_bound_db: 3.0,
        focus: Focus {
            lo_hz: lo,
            hi_hz: hi,
            channel: Channel::Mid,
            partials: partials.then_some(Partials {
                width_cents: 60.0,
                max_harmonic: 40,
                transpose_st: 0.0,
                tail_s: 0.3,
            }),
        },
    }
}

/// A harmonic tone at `hz` with harmonic `k` at `amp(k)`, `LEN_S` long.
fn tone(hz: f64, amp: impl Fn(u32) -> f64) -> Vec<f32> {
    let n = frame_of(LEN_S);
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE_F;
            let mut v = 0.0;
            for k in 1..=40u32 {
                let f = hz * f64::from(k);
                if f > 20_000.0 {
                    break;
                }
                v += amp(k) * math::sin(TAU * f * t + 0.3 * f64::from(k));
            }
            (0.1 * v) as f32
        })
        .collect()
}

fn saw(k: u32) -> f64 {
    1.0 / f64::from(k)
}

fn dull(k: u32) -> f64 {
    1.0 / f64::from(k * k)
}

fn mix(a: &[f32], b: &[f32], gb: f32) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + gb * y).collect()
}

/// Nothing known of the instrument.
static NOTHING: Knowledge = Knowledge {
    reference: None,
    alone: false,
    fx_after: Vec::new(),
};

/// The target alone (a track).
static ALONE: Knowledge = Knowledge {
    reference: None,
    alone: true,
    fx_after: Vec::new(),
};

fn rich() -> Read<'static> {
    Read::Rich {
        knowledge: &NOTHING,
        reference: None,
    }
}

fn estimate() -> Notes {
    Notes::Estimate {
        differs: Vec::new(),
    }
}

fn window(role: Role, partials: bool) -> Window {
    prepare(&[spec(role, partials, 30.0, 16_000.0)], &[voice(F0)])
        .pop()
        .unwrap_or_else(|| unreachable!("one window"))
}

#[test]
fn identical_is_zero_and_gain_moves_only_the_level() {
    let w = window(Role::Reward, true);
    let x = tone(F0, saw);
    let a = against(&w, &x, rich());
    let same = read(&w, &a, &x);
    assert!(same.distance.is_some_and(|d| d < 1e-9), "{same:?}");
    assert!(same.level_db.is_some_and(|l| l.abs() < 1e-6));
    let louder: Vec<f32> = x.iter().map(|v| 2.0 * v).collect();
    let r = read(&w, &a, &louder);
    assert!(r.distance.is_some_and(|d| d < 1e-6), "{r:?}");
    let l = r.level_db.unwrap_or(f64::NAN);
    assert!((l - 6.0206).abs() < 0.01, "{l}");
    // A different spectrum is farther.
    let other = read(&w, &a, &tone(F0, dull));
    assert!(other.distance.is_some_and(|d| d > 3.0), "{other:?}");
    // The target's own partials are strong evidence.
    let e = a.evidence.as_ref().unwrap_or_else(|| unreachable!("rich"));
    assert_eq!(e.grade, Grade::Strong, "{e:?}");
}

#[test]
fn a_detuned_candidate_changes_the_notes() {
    let w = window(Role::Reward, true);
    let x = tone(F0, saw);
    let a = against(&w, &x, rich());
    let right = read(&w, &a, &x);
    let p = right.pitch.unwrap_or_else(|| unreachable!("pitched"));
    assert!(p.offset_cents.abs() < 3.0 && !p.sub_octave, "{p:?}");
    let off = read(&w, &a, &tone(F0 * math::exp2(40.0 / 1200.0), saw));
    let q = off.pitch.unwrap_or_else(|| unreachable!("pitched"));
    assert!((q.offset_cents - 40.0).abs() < 5.0, "{q:?}");
    let j = verdict(std::slice::from_ref(&w), vec![off], None, estimate());
    assert!(j.flags.contains(&Flag::NotesChanged), "{:?}", j.flags);
    assert_eq!(j.verdict, Verdict::Rejected);
    assert!(j.guard_penalty > 0.0);
    // An octave under: energy half-way between the harmonics.
    let sub = read(&w, &a, &tone(F0 / 2.0, saw));
    assert!(sub.pitch.is_some_and(|p| p.sub_octave), "{:?}", sub.pitch);
}

/// Lane FXJ (rv3 F1): an octave up puts its partials on the even harmonics only, so its offset reads 0 and no
/// sub-octave shows; its odd harmonics gone are what tells. The tuning's exact size decides over the estimate.
#[test]
fn an_octave_up_reads_as_one() {
    let w = window(Role::Reward, true);
    let x = tone(F0, saw);
    let a = against(&w, &x, rich());
    let right = read(&w, &a, &x)
        .pitch
        .unwrap_or_else(|| unreachable!("pitched"));
    assert!(!right.octave_up, "{right:?}");
    let up = read(&w, &a, &tone(F0 * 2.0, saw));
    let p = up.pitch.unwrap_or_else(|| unreachable!("pitched"));
    assert!(
        p.offset_cents.abs() < 3.0 && !p.sub_octave && p.octave_up,
        "{p:?}"
    );
    let j = verdict(std::slice::from_ref(&w), vec![up.clone()], None, estimate());
    assert!(j.flags.contains(&Flag::NotesChanged), "{:?}", j.flags);
    let octave = j.windows[0]
        .bounds
        .iter()
        .find(|b| b.kind == BoundKind::NotesOctave);
    assert!(
        octave.is_some_and(|b| b.value == 1.0),
        "{:?}",
        j.windows[0].bounds
    );
    // A saw and its octave together keep the note's odd harmonics: not an octave up.
    let both = read(&w, &a, &mix(&x, &tone(F0 * 2.0, saw), 1.0))
        .pitch
        .unwrap_or_else(|| unreachable!("pitched"));
    assert!(!both.octave_up, "{both:?}");
    // The exact size decides: +1200 rejects whatever the estimate reads; 0 keeps the notes.
    let j = verdict(
        std::slice::from_ref(&w),
        vec![up.clone()],
        None,
        Notes::Exact {
            differs: Vec::new(),
            cents: 1200.0,
        },
    );
    assert!(j.flags.contains(&Flag::NotesChanged), "{:?}", j.flags);
    let cents = j.windows[0]
        .bounds
        .iter()
        .find(|b| b.kind == BoundKind::NotesCents);
    assert!(
        cents.is_some_and(|b| b.value == 1200.0),
        "{:?}",
        j.windows[0].bounds
    );
    let j = verdict(
        std::slice::from_ref(&w),
        vec![up],
        None,
        Notes::Exact {
            differs: Vec::new(),
            cents: 0.0,
        },
    );
    assert!(!j.flags.contains(&Flag::NotesChanged), "{:?}", j.flags);
}

#[test]
fn a_second_family_is_found_and_named() {
    let w = window(Role::Reward, true);
    let bass = tone(F0, dull);
    let singer = tone(196.0, |k| if k <= 12 { 1.0 } else { 0.0 });
    let x = mix(&bass, &singer, 2.0);
    let a = against(&w, &x, rich());
    let o = a.other.as_ref().unwrap_or_else(|| unreachable!("rich"));
    let f = o
        .family
        .as_ref()
        .unwrap_or_else(|| unreachable!("a family"));
    assert!((f.f0_hz - 196.0).abs() < 4.0, "{f:?}");
    assert!(o.dominates, "{o:?}");
    assert!(
        o.words
            .as_deref()
            .is_some_and(|t| t.contains("another source")),
        "{o:?}"
    );
    // The bass alone: no family, no warning.
    let a = against(&w, &bass, rich());
    let o = a.other.as_ref().unwrap_or_else(|| unreachable!("rich"));
    assert!(o.family.is_none() && !o.dominates, "{o:?}");
}

#[test]
fn band_focus_reads_the_band_and_flags_loudness() {
    let w = prepare(&[spec(Role::Reward, false, 1000.0, 4000.0)], &[]).remove(0);
    assert!(!w.follows_partials());
    let x = tone(F0, saw);
    let a = against(&w, &x, rich());
    let same = read(&w, &a, &x);
    assert!(same.distance.is_some_and(|d| d < 1e-9));
    // Energy below the band does not count.
    let low = tone(F0, |k| if k < 5 { 5.0 } else { saw(k) });
    let r = read(&w, &a, &low);
    assert!(r.distance.is_some_and(|d| d < 0.05), "{r:?}");
    // Ten times louder in the band: the same distance, flagged louder (a band has no "between" to drown).
    let loud: Vec<f32> = x.iter().map(|v| 10.0 * v).collect();
    let r = read(&w, &a, &loud);
    assert!(
        r.drown_db.is_none() && r.distance.is_some_and(|d| d < 1e-6),
        "{r:?}"
    );
    let j = verdict(std::slice::from_ref(&w), vec![r], None, estimate());
    assert_eq!(j.flags, vec![Flag::Louder]);
    assert_eq!(j.verdict, Verdict::Flagged);
}

#[test]
fn protect_holds_the_reference_and_penalises_leaving_it() {
    let w = window(Role::Protect, true);
    let x = tone(F0, saw);
    let a = against(&w, &x, Read::Plain);
    let inside = verdict(
        std::slice::from_ref(&w),
        vec![read(&w, &a, &x)],
        None,
        estimate(),
    );
    assert_eq!(inside.windows[0].protect_ok, Some(true));
    assert!(inside.penalty.abs() < 1e-12 && inside.verdict == Verdict::Ok);
    let out = verdict(
        std::slice::from_ref(&w),
        vec![read(&w, &a, &tone(F0, dull))],
        None,
        estimate(),
    );
    assert_eq!(out.windows[0].protect_ok, Some(false));
    assert!(out.penalty > 0.0 && out.verdict == Verdict::Rejected);
}

#[test]
fn the_readings_are_deterministic() {
    let w = window(Role::Reward, true);
    let x = mix(&tone(F0, saw), &tone(196.0, dull), 0.5);
    let y = tone(F0, dull);
    let a1 = against(&w, &x, rich());
    let a2 = against(&w, &x, rich());
    // Debug strings: a cell with no gaps has a NaN floor, and NaN != NaN.
    assert_eq!(format!("{a1:?}"), format!("{a2:?}"));
    assert_eq!(
        format!("{:?}", read(&w, &a1, &y)),
        format!("{:?}", read(&w, &a2, &y))
    );
}

#[test]
fn a_family_under_the_notes_is_the_instruments_own_only_when_known() {
    // A sub layer an octave under, made harmonic (a saturator after the instrument does that): its even partials
    // are every played partial. At 176 Hz the FFT has 15 bins between the played partials, so the family's partials
    // half-way between them stand clear of their bands (at 110 Hz it has 9.4, and the search's troughs fall inside
    // them).
    let hz = 176.0;
    let w = prepare(&[spec(Role::Reward, true, 30.0, 16_000.0)], &[voice(hz)])
        .pop()
        .unwrap_or_else(|| unreachable!("one window"));
    let x = mix(&tone(hz, saw), &tone(hz / 2.0, saw), 0.5);
    // Nothing known: another source that follows the notes, its shared partials left out.
    let a = against(&w, &x, rich());
    let o = a.other.as_ref().unwrap_or_else(|| unreachable!("rich"));
    let f = o.family.as_ref().unwrap_or_else(|| {
        unreachable!("a family: {o:?}, {} of {} ambiguous", a.ambiguous, a.cells)
    });
    assert_eq!(f.follows, Some(2), "{f:?}");
    assert!(a.ambiguous * 2 > a.cells, "{} of {}", a.ambiguous, a.cells);
    assert!(o.own.is_none(), "{o:?}");
    let words = o.words.as_deref().unwrap_or("");
    assert!(
        words.contains("an octave under the played notes"),
        "{words}"
    );
    // The target is the instrument alone: its own layer, scored.
    let a = against(
        &w,
        &x,
        Read::Rich {
            knowledge: &ALONE,
            reference: None,
        },
    );
    let o = a.other.as_ref().unwrap_or_else(|| unreachable!("rich"));
    let own = o
        .own
        .as_ref()
        .unwrap_or_else(|| unreachable!("its own: {o:?}"));
    assert_eq!(own.under, 2, "{own:?}");
    assert!(o.family.is_none(), "{o:?}");
    assert_eq!(a.ambiguous, 0);
    // The reference's own render has it too: the instrument's own, nothing after it.
    let a = against(
        &w,
        &x,
        Read::Rich {
            knowledge: &NOTHING,
            reference: Some(&x),
        },
    );
    let o = a.other.as_ref().unwrap_or_else(|| unreachable!("rich"));
    assert!(o.own.as_ref().is_some_and(|x| !x.made_after), "{o:?}");
    assert!(!o.processing && a.ambiguous == 0, "{o:?}");
    // A reference without it: processing after the instrument may be present.
    let a = against(
        &w,
        &x,
        Read::Rich {
            knowledge: &ALONE,
            reference: Some(&tone(hz, saw)),
        },
    );
    let o = a.other.as_ref().unwrap_or_else(|| unreachable!("rich"));
    assert!(o.processing, "{o:?}");
    assert!(
        o.words
            .as_deref()
            .is_some_and(|t| t.contains("processing after the instrument may be present")),
        "{o:?}"
    );
}

#[test]
fn a_tuning_that_is_the_references_keeps_the_notes() {
    let w = window(Role::Reward, true);
    let x = tone(F0, saw);
    let a = against(&w, &x, rich());
    // Its patch says it plays the notes: whatever the estimate reads, the notes are kept.
    let off = read(&w, &a, &tone(F0 * math::exp2(40.0 / 1200.0), saw));
    let j = verdict(
        std::slice::from_ref(&w),
        vec![off.clone()],
        None,
        Notes::Kept,
    );
    assert!(!j.flags.contains(&Flag::NotesChanged), "{:?}", j.flags);
    let j = verdict(std::slice::from_ref(&w), vec![off], None, estimate());
    assert!(j.flags.contains(&Flag::NotesChanged), "{:?}", j.flags);
}

#[test]
fn a_protect_window_catches_drowning() {
    let w = window(Role::Protect, true);
    let x = tone(F0, saw);
    let a = against(&w, &x, Read::Plain);
    let same = verdict(
        std::slice::from_ref(&w),
        vec![read(&w, &a, &x)],
        None,
        estimate(),
    );
    assert!(!same.flags.contains(&Flag::Drowns), "{:?}", same.flags);
    // A tone a fifth up, 6 dB under: half its partials fall half-way between the played ones.
    let fill = mix(&x, &tone(F0 * 1.5, saw), 0.5);
    let r = read(&w, &a, &fill);
    assert!(r.drown_db.is_some_and(|d| d > 3.0), "{r:?}");
    let j = verdict(std::slice::from_ref(&w), vec![r], None, estimate());
    assert!(j.flags.contains(&Flag::Drowns), "{:?}", j.flags);
    assert_eq!(j.verdict, Verdict::Rejected);
}

/// The rejecting guards as bounds (lane GFT): over readings on both sides of every threshold, with and without a
/// reference, a candidate keeps every bound exactly when its verdict is not rejected, and the weighted constraint
/// components keep their limits exactly then too.
#[test]
fn the_bounds_reject_exactly_what_the_verdict_rejects() {
    let windows = vec![window(Role::Reward, true), window(Role::Protect, true)];
    let reading = |distance: Option<f64>,
                   level: Option<f64>,
                   drown: Option<f64>,
                   pitch: Option<Pitch>| Reading {
        distance,
        level_db: level,
        drown_db: drown,
        pitch,
        missing: Vec::new(),
        extra: Vec::new(),
        scored: 0,
        cells: 0,
    };
    let distances = [None, Some(0.0), Some(1.5), Some(1.5 + 1e-12), Some(4.0)];
    let levels = [None, Some(-1.0), Some(1.0), Some(1.0 + 1e-12), Some(-3.0)];
    let drowns = [
        None,
        Some(-5.0),
        Some(2.0),
        Some(3.0),
        Some(-0.0),
        Some(4.0),
        Some(6.0),
    ];
    let pitches = [
        None,
        Some(Pitch {
            offset_cents: 5.0,
            sub_octave: false,
            octave_up: false,
        }),
        Some(Pitch {
            offset_cents: 20.0,
            sub_octave: false,
            octave_up: false,
        }),
        Some(Pitch {
            offset_cents: -20.5,
            sub_octave: false,
            octave_up: false,
        }),
        Some(Pitch {
            offset_cents: 0.0,
            sub_octave: true,
            octave_up: false,
        }),
        Some(Pitch {
            offset_cents: 0.0,
            sub_octave: false,
            octave_up: true,
        }),
    ];
    let refs = [
        None,
        Some(vec![
            reading(
                Some(0.5),
                Some(0.0),
                Some(1.0),
                Some(Pitch {
                    offset_cents: 3.0,
                    sub_octave: false,
                    octave_up: false,
                }),
            ),
            reading(Some(0.0), Some(0.0), Some(-2.0), None),
        ]),
    ];
    let limits = constraint_limits(&windows);
    let mut seen = [0usize; 2];
    let mut i = 0usize;
    for rf in &refs {
        for d in distances {
            for l in levels {
                for dr in drowns {
                    for p in &pitches {
                        i += 1;
                        // Spread the readings over the two windows so every pairing turns up.
                        let other = (
                            distances[i % distances.len()],
                            levels[(i / 3) % levels.len()],
                            drowns[(i / 7) % drowns.len()],
                        );
                        let rs = vec![
                            reading(d, l, dr, *p),
                            reading(other.0, other.1, other.2, pitches[(i / 5) % pitches.len()]),
                        ];
                        let exact = |cents: f64| Notes::Exact {
                            differs: Vec::new(),
                            cents,
                        };
                        for notes in [
                            Notes::Kept,
                            estimate(),
                            exact(0.0),
                            exact(-1200.0),
                            exact(25.0),
                        ] {
                            let j = verdict(&windows, rs.clone(), rf.as_deref(), notes);
                            let rejected = j.verdict == Verdict::Rejected;
                            let broken =
                                j.windows.iter().flat_map(|v| &v.bounds).any(Bound::broken);
                            assert_eq!(
                                rejected, broken,
                                "{rs:?} {rf:?}: {:?} {:?}",
                                j.flags, j.windows
                            );
                            let c = constraint_components(&windows, &j);
                            assert_eq!(c.len(), limits.len());
                            let kept = c.iter().zip(&limits).all(|(v, u)| v <= u);
                            assert_eq!(kept, !rejected, "{rs:?}: {c:?} {limits:?}");
                            seen[usize::from(rejected)] += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(seen[0] > 50 && seen[1] > 50, "{seen:?}");
}

/// F8 (rv3, lane FXJ): the drowning guard's threshold as the schema states it: 3 dB over the target's energy between
/// the partials, and with a reference 3 dB over the reference's too; a protect window at its `drown_bound_db`.
#[test]
fn drowning_starts_at_three_db_and_three_over_the_reference() {
    let windows = vec![window(Role::Reward, true)];
    let reading = |drown: f64| Reading {
        distance: Some(1.0),
        level_db: Some(0.0),
        drown_db: Some(drown),
        pitch: None,
        missing: Vec::new(),
        extra: Vec::new(),
        scored: 1,
        cells: 1,
    };
    let drowns = |r: Reading, rf: Option<Reading>| {
        let rf = rf.map(|x| vec![x]);
        verdict(&windows, vec![r], rf.as_deref(), Notes::Kept)
            .flags
            .contains(&Flag::Drowns)
    };
    // No reference: 2 dB does not drown, 3 dB does.
    assert!(!drowns(reading(2.0), None));
    assert!(!drowns(reading(DROWN_DB - 1e-9), None));
    assert!(drowns(reading(DROWN_DB), None));
    // A reference at 1 dB: 3.5 dB is only 2.5 over it; 4 dB is 3 over it.
    assert!(!drowns(reading(3.5), Some(reading(1.0))));
    assert!(drowns(reading(4.0), Some(reading(1.0))));
    // A reference that does not drown at all (-5 dB): the target's 3 dB decides.
    assert!(drowns(reading(3.0), Some(reading(-5.0))));
    // A protect window: its own bound against the reference's render (default 3 dB, here 1 dB).
    let mut w = window(Role::Protect, true);
    w.spec.drown_bound_db = 1.0;
    let protect = |d: f64| {
        verdict(
            std::slice::from_ref(&w),
            vec![reading(d)],
            None,
            Notes::Kept,
        )
        .flags
        .contains(&Flag::Drowns)
    };
    assert!(!protect(0.9) && protect(1.0));
}
