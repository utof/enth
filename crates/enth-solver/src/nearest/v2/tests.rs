//! Format 2: the file, the patch difference, the signature, the stratified pick and the transposition.

use enth_patch::{ModuleId, Op, apply};

use super::*;
use crate::nearest::{BANK_FORMAT, Bank as BankV1, BankEntry, BankHeader, REF_NOTE};
use crate::propose::decode::OutputLayout;

fn set(p: &mut Patch, addr: &str, value: f32) {
    apply(
        p,
        Op::SetParam {
            addr: addr.parse().unwrap(),
            value,
        },
    )
    .unwrap();
}

fn enable(p: &mut Patch, id: &str, enabled: bool) {
    apply(
        p,
        Op::SetEnabled {
            id: ModuleId::new(id).unwrap(),
            enabled,
        },
    )
    .unwrap();
}

fn route(p: &mut Patch, src: &str, dst: &str, depth: f32) {
    let index = p.routes.len();
    apply(
        p,
        Op::InsertRoute {
            index,
            route: Route {
                src: src.parse().unwrap(),
                dst: dst.parse().unwrap(),
                depth,
            },
        },
    )
    .unwrap();
}

/// An FM bass on template 1: `osc2` silent at +19 st phase-modulating `wt1` at +7, an LFO on the wavetable's
/// position, the distortion on, the filter moved.
fn fm_patch() -> Patch {
    let mut p = Template::v2().patch().clone();
    enable(&mut p, "osc2", true);
    enable(&mut p, "wt1", true);
    enable(&mut p, "dist1", true);
    set(&mut p, "osc2.semi", 19.0);
    set(&mut p, "osc2.level", 0.0);
    set(&mut p, "wt1.semi", 7.0);
    set(&mut p, "filter1.cutoff", 900.0);
    set(&mut p, "voice.glide", 30.0);
    route(&mut p, "osc2", "wt1.pm", 100.0);
    route(&mut p, "lfo1", "wt1.position", 40.0);
    route(&mut p, "velocity", "filter1.cutoff", 25.0);
    p
}

fn header() -> Header {
    Header {
        ds2: 1,
        template: 1,
        layout: 2,
        embedding: EMBEDDING_VERSION,
        velocity: 0.8,
        hold_s: 1.0,
        duration_s: 2.0,
        sample_rate: 48_000,
        render_seed: 7,
        stream: "s2/bank".to_owned(),
        run_seed: 1,
        weights: [60, 25, 15, 40],
        holdout: vec![
            HeldOut {
                stream: "s2/dev".to_owned(),
                run_seed: 1,
                count: 64,
            },
            HeldOut {
                stream: "s2/eval/test".to_owned(),
                run_seed: 1,
                count: 1_024,
            },
        ],
        template_sha256: Template::v2().sha256(),
        layout_sha256: [5; 32],
        exclusions_sha256: [3; 32],
    }
}

fn entry(index: u64, fill: u8, signature: u32, delta: Delta) -> Entry {
    let mut codes = [fill; DIMS];
    codes[0] = 0;
    Entry {
        index,
        stratum: 3,
        note: 36,
        pitch_cents: 12,
        signature: Signature(signature),
        embedding: Embedding { codes },
        delta,
    }
}

#[test]
fn a_patch_rebuilds_exactly_from_its_difference() {
    let t = Template::v2();
    assert_eq!(t.module_count(), 17);
    let empty = t.delta(t.patch()).unwrap();
    assert_eq!(empty.values, vec![]);
    assert_eq!(empty.routes, vec![]);
    assert_eq!(&t.rebuild(&empty).unwrap(), t.patch());

    let p = fm_patch();
    let d = t.delta(&p).unwrap();
    assert_eq!(d.values.len(), 5, "{d:?}");
    assert_eq!(d.routes.len(), 3);
    assert_eq!(t.rebuild(&d).unwrap(), p);
    // Metadata is the template's on a rebuild, and is not compared.
    let mut named = p.clone();
    named.meta.name = "an FM bass".to_owned();
    assert_eq!(t.delta(&named).unwrap(), d);

    // Another module set is not a difference from the template.
    assert!(t.delta(&Patch::init()).is_err());
    // A slot or source out of range does not rebuild.
    let mut bad = d.clone();
    bad.values.push((60_000, 1.0));
    assert!(t.rebuild(&bad).is_err());
    let mut bad = d;
    bad.routes[0].src = 0xEF;
    assert!(t.rebuild(&bad).is_err());
}

#[test]
fn the_signature_reads_the_structure_that_is_on() {
    let t = Template::v2();
    assert_eq!(Signature::of(t.patch()), Signature(0));
    assert_eq!(Signature::of(t.patch()).to_string(), "osc1");
    let p = fm_patch();
    let s = Signature::of(&p);
    assert_eq!(
        s.modules().collect::<Vec<_>>(),
        ["osc2", "wt1", "dist1"],
        "{s}"
    );
    assert_eq!(s.0 & Signature::ROUTES, Signature::PM | Signature::LFO);
    assert_eq!(s.to_string(), "osc1+osc2+wt1+dist1 pm lfo");

    // A route into a module that is off, or at depth 0, is no structure.
    let mut off = p.clone();
    enable(&mut off, "wt1", false);
    let s = Signature::of(&off);
    assert_eq!(s.0 & Signature::ROUTES, 0, "{s}");
    let mut am = Template::v2().patch().clone();
    enable(&mut am, "wt1", true);
    route(&mut am, "osc1", "wt1.am", 50.0);
    route(&mut am, "env2", "filter1.cutoff", 30.0);
    route(&mut am, "mseg1", "filter1.cutoff", 0.0);
    assert_eq!(
        Signature::of(&am).0 & Signature::ROUTES,
        Signature::AM | Signature::ENV
    );
    assert_eq!(s.differs(Signature::of(&p)), 3);
}

#[test]
fn the_switches_are_layout_2s_structure_entries() {
    let l = OutputLayout::v2();
    let ids: Vec<&str> = l.enables().iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, SWITCHES);
}

#[test]
fn the_file_round_trips_and_refuses_damage() {
    let t = Template::v2();
    let d = t.delta(&fm_patch()).unwrap();
    let empty = t.delta(t.patch()).unwrap();
    let bank = Bank::new(
        header(),
        vec![entry(11, 40, 1, d.clone()), entry(12, 90, 2, empty.clone())],
    );
    let bytes = bank.to_bytes();
    assert_eq!(
        bytes.len(),
        HEADER_LEN + 2 * HELD_OUT_LEN + 2 * ENTRY_FIXED + d.len_bytes() + empty.len_bytes()
    );
    let back = Bank::parse(&bytes).unwrap();
    assert_eq!(back, bank);
    assert_eq!(back.header().holdout[1].stream, "s2/eval/test");
    assert_eq!(back.entry_patch(0).unwrap(), fm_patch());
    assert_eq!(&back.entry_patch(1).unwrap(), t.patch());

    let mut bad = bytes.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(Bank::parse(&bad), Err(BankError::Hash));
    assert!(matches!(
        Bank::parse(&bytes[..bytes.len() - 1]),
        Err(BankError::Length { .. })
    ));
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(matches!(
        Bank::parse(&longer),
        Err(BankError::Length { .. })
    ));
    let mut newer = bytes.clone();
    newer[8] = 3;
    assert_eq!(Bank::parse(&newer), Err(BankError::TooNew { format: 3 }));
    let mut other = bytes.clone();
    other[88] ^= 1; // the template's SHA-256
    assert_eq!(Bank::parse(&other), Err(BankError::Template));
    assert_eq!(super::super::format_of(&bytes), Ok(2));

    // Each format's reader refuses the other's file by name.
    assert_eq!(
        BankV1::parse(&bytes),
        Err(BankError::WrongFormat {
            format: 2,
            expected: 1
        })
    );
    let v1 = BankV1::new(
        BankHeader {
            format: BANK_FORMAT,
            generator: 1,
            template: 0,
            embedding: EMBEDDING_VERSION,
            note: REF_NOTE,
            velocity: 0.8,
            hold_s: 1.0,
            duration_s: 2.0,
            sample_rate: 48_000,
            render_seed: 7,
            exclusions_sha256: [3; 32],
        },
        vec![BankEntry {
            seed: 1,
            difficulty: 50,
            musical: 100,
            pitch_cents: 0,
            fingerprint_prefix: 1,
            embedding: Embedding { codes: [9; DIMS] },
        }],
    );
    assert_eq!(
        Bank::parse(&v1.to_bytes()),
        Err(BankError::WrongFormat {
            format: 1,
            expected: 2
        })
    );
}

#[test]
fn stratified_neighbours_cover_signatures_then_fill_by_distance() {
    // Signature 1 holds the eight nearest entries, 2 three more, 4 one; the query sits at 50.
    let mut entries = Vec::new();
    for i in 0..8u8 {
        entries.push(entry(u64::from(i), 51 + i, 1, Delta::default()));
    }
    for i in 0..3u8 {
        entries.push(entry(10 + u64::from(i), 70 + i, 2, Delta::default()));
    }
    entries.push(entry(20, 80, 4, Delta::default()));
    let bank = Bank::new(header(), entries);
    let q = Embedding { codes: [50; DIMS] };
    let idx = |v: Vec<Neighbour>| v.iter().map(|n| n.index).collect::<Vec<_>>();

    assert_eq!(idx(bank.nearest(&q, 6, 0.0)), [0, 1, 2, 3, 4, 5]);
    let two = Stratify {
        per_signature: 2,
        mask: Signature::ALL,
    };
    // The default is the probe's choice (docs/r3.md, "The S2a bank").
    assert_eq!(Stratify::default(), two);
    // Two of signature 1, two of 2, the one of 4, then the next nearest; nearest first.
    assert_eq!(idx(bank.stratified(&q, 6, 0.0, two)), [0, 1, 2, 8, 9, 11]);
    // Too few strata: the cap gives way to distance (the entries it passed over, nearest first).
    assert_eq!(
        idx(bank.stratified(&q, 10, 0.0, two)),
        [0, 1, 2, 3, 4, 5, 6, 8, 9, 11]
    );
    // A mask that ignores the bits that differ is distance alone.
    let none = Stratify {
        per_signature: 1,
        mask: 0x8,
    };
    assert_eq!(idx(bank.stratified(&q, 6, 0.0, none)), [0, 1, 2, 3, 4, 5]);
    // The spread still applies (one neper is 16 codes: 70 is far enough from 51, 80 is not from 70).
    assert_eq!(idx(bank.stratified(&q, 6, 1.0, two)), [0, 8]);
    assert_eq!(
        bank.stratified(&Embedding::EMPTY, 6, 0.0, two),
        Vec::<Neighbour>::new()
    );
    let covered = |v: &[Neighbour]| {
        let mut s: Vec<u32> = v
            .iter()
            .map(|n| bank.entries()[n.index].signature.0)
            .collect();
        s.sort_unstable();
        s.dedup();
        s.len()
    };
    assert_eq!(covered(&bank.nearest(&q, 6, 0.0)), 1);
    assert_eq!(covered(&bank.stratified(&q, 6, 0.0, two)), 3);
}

#[test]
fn transposing_keeps_an_operators_ratio() {
    let mut p = fm_patch();
    let ratio = |p: &Patch| {
        p.value(&"osc2.semi".parse().unwrap()).unwrap()
            - p.value(&"wt1.semi".parse().unwrap()).unwrap()
    };
    let before = ratio(&p);
    assert_eq!(transpose(&mut p, -5), -5);
    assert_eq!(p.value(&"osc1.semi".parse().unwrap()), Some(-5.0));
    assert_eq!(p.value(&"wt1.semi".parse().unwrap()), Some(2.0));
    assert_eq!(ratio(&p), before);

    // A part that would leave its range: an octave less, then none.
    let mut high = fm_patch();
    set(&mut high, "wt1.semi", 40.0);
    set(&mut high, "osc2.semi", 46.0);
    assert_eq!(transpose(&mut high.clone(), 5), 0);
    let mut h = high.clone();
    assert_eq!(transpose(&mut h, 14), 2);
    assert_eq!(h.value(&"wt1.semi".parse().unwrap()), Some(42.0));
    assert_eq!(ratio(&h), ratio(&high));

    // Format 1's rule (unchanged) moves the oscillators only, so the ratio moves with it.
    let mut v1 = fm_patch();
    super::super::transpose(&mut v1, -5.0);
    assert_eq!(v1.value(&"wt1.semi".parse().unwrap()), Some(7.0));
    assert_ne!(ratio(&v1), before);
}

#[test]
fn a_neighbour_is_transposed_by_its_measured_pitch() {
    let t = Template::v2();
    let d = t.delta(&fm_patch()).unwrap();
    let mut far = entry(1, 60, 0, d.clone());
    far.pitch_cents = 1_190; // an octave up, nearly: played 12 semitones lower
    let mut none = entry(2, 60, 0, d);
    none.pitch_cents = UNPITCHED;
    let bank = Bank::new(header(), vec![far, none]);
    let p = bank.patch(0).unwrap();
    assert_eq!(p.value(&"osc1.semi".parse().unwrap()), Some(-12.0));
    assert_eq!(p.value(&"wt1.semi".parse().unwrap()), Some(-5.0));
    assert_eq!(p.value(&"osc2.semi".parse().unwrap()), Some(7.0));
    assert_eq!(bank.patch(1).unwrap(), fm_patch());
}
