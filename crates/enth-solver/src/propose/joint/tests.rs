//! Lane JNT: the joint decode against brute force (ported from `ml/tests/test_proto_joint.py`), against lane MHP's
//! cross-check vectors (v0-b's outputs on 20 dev samples), and on layouts 1 and 2.

use std::collections::BTreeSet;

use enth_challenge::phrases::{self, HELD, OCTAVE_PAIR};
use enth_patch::canon::exact_hash;
use sha2::{Digest, Sha256};

use super::*;
use crate::create::record::hex;

/// `SplitMix64`: a test's deterministic stream.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Roughly normal with standard deviation `scale` (the sum of four uniforms).
    fn normal(&mut self, scale: f32) -> f32 {
        let mut s = 0.0f64;
        for _ in 0..4 {
            s += (self.next() >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
        }
        (s * 3.0f64.sqrt() * f64::from(scale)) as f32
    }
}

/// The reference's small table: two flags, a 2 × 2 grid of cells (two interchangeable sources), three groups (one
/// free, one behind a flag, one per source row); the swap exchanges the rows and their groups.
fn small_table(negate: bool) -> Table {
    let g = |all: &[usize], any: &[usize]| Gate {
        all: all.to_vec(),
        any: any.to_vec(),
    };
    let vars = vec![
        Var::new("a.enabled", VarKind::Flag, 0, 2, Gate::default()),
        Var::new("b.enabled", VarKind::Flag, 1, 2, Gate::default()),
        Var::new("s1->x", VarKind::Cell, 2, 2, Gate::default()),
        Var::new("s1->y", VarKind::Cell, 3, 2, Gate::default()),
        Var::new("s2->x", VarKind::Cell, 4, 2, Gate::default()),
        Var::new("s2->y", VarKind::Cell, 5, 2, Gate::default()),
        Var::new("free", VarKind::Group, 6, 3, Gate::default()),
        Var::new("a.kind", VarKind::Group, 9, 2, g(&[0], &[])),
        Var::new("s1.shape", VarKind::Group, 11, 3, g(&[], &[2, 3])),
        Var::new("s2.shape", VarKind::Group, 14, 3, g(&[], &[4, 5])),
    ];
    let mut perm: Vec<usize> = (0..vars.len()).collect();
    for (a, b) in [(2, 4), (3, 5), (8, 9)] {
        perm.swap(a, b);
    }
    let negations = if negate {
        vec![
            Negated {
                var: 8,
                items: (0, 1),
            },
            Negated {
                var: 9,
                items: (0, 1),
            },
        ]
    } else {
        Vec::new()
    };
    Table::new(vars, vec![perm], negations, 17).unwrap()
}

/// `heads` random rows (scale `scale`) and confidences.
fn outputs(table: &Table, seed: u64, heads: usize, scale: f32) -> (Vec<Vec<f32>>, Vec<f32>) {
    let mut r = Rng(seed);
    let rows = (0..heads)
        .map(|_| (0..table.width()).map(|_| r.normal(scale)).collect())
        .collect();
    let conf = (0..heads).map(|_| r.normal(1.0)).collect();
    (rows, conf)
}

fn mixture(table: &Table, rows: &[Vec<f32>], conf: &[f32]) -> Mixture {
    let r: Vec<&[f32]> = rows.iter().map(Vec::as_slice).collect();
    Mixture::new(table, &r, conf)
}

/// Every canonical choice with its probability, by enumeration.
fn brute(table: &Table, m: &Mixture) -> Vec<(Choice, f64)> {
    let mut raw: Choice = vec![0; table.vars().len()];
    let mut out: Vec<(Choice, f64)> = Vec::new();
    let mut seen = BTreeSet::new();
    loop {
        let c = table.canonical(&raw);
        if seen.insert(c.clone()) {
            let p = m.probability(&c);
            out.push((c, p));
        }
        let mut i = 0;
        loop {
            if i == raw.len() {
                return out;
            }
            raw[i] += 1;
            if raw[i] < table.vars()[i].options as i16 {
                break;
            }
            raw[i] = 0;
            i += 1;
        }
    }
}

/// Brute force's best of each class (by `key`): its most probable member (ties: the smaller choice), all of them in
/// descending probability (ties: the smaller choice).
fn brute_classes(table: &Table, m: &Mixture, hidden: &[bool]) -> Vec<(Choice, f64)> {
    let mut every = brute(table, m);
    if hidden.iter().any(|h| *h) {
        // Summing a hidden variable out: merge the choices that differ only there.
        let mut merged: Vec<(Choice, f64)> = Vec::new();
        for (c, p) in every {
            let c2: Choice = c
                .iter()
                .enumerate()
                .map(|(i, v)| if hidden[i] { DEAD } else { *v })
                .collect();
            let c2 = table.canonical(&c2);
            match merged.iter_mut().find(|(x, _)| *x == c2) {
                Some(e) => e.1 += p,
                None => merged.push((c2, p)),
            }
        }
        every = merged;
    }
    every.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut keys = BTreeSet::new();
    every
        .into_iter()
        .filter(|(c, _)| keys.insert(table.key(c)))
        .collect()
}

fn problem<'a>(table: &'a Table, m: &'a Mixture, hidden: &'a [bool]) -> Problem<'a> {
    Problem {
        table,
        mixture: m,
        hidden,
        max_nodes: MAX_NODES,
    }
}

fn search(table: &Table, m: &Mixture, k: usize, hidden: &[bool]) -> Search {
    top_k(
        &problem(table, m, hidden),
        k,
        &BTreeSet::new(),
        &mut KeySigner(table),
    )
}

#[test]
fn the_canonical_choices_carry_all_the_probability() {
    let t = small_table(false);
    for seed in 0..3 {
        let (rows, conf) = outputs(&t, seed, 3, 2.0);
        let m = mixture(&t, &rows, &conf);
        let total: f64 = brute(&t, &m).iter().map(|(_, p)| p).sum();
        assert!((total - 1.0).abs() < 1e-5, "{total}");
    }
}

#[test]
fn top_k_is_the_brute_force_order() {
    let t = small_table(false);
    let open = vec![false; t.vars().len()];
    for seed in 0..6 {
        for heads in [3, 1] {
            let (rows, conf) = outputs(&t, seed, heads, 2.0);
            let m = mixture(&t, &rows, &conf);
            let want = brute_classes(&t, &m, &open);
            let got = search(&t, &m, 12, &open);
            assert!(!got.capped);
            let n = want.len().min(12);
            assert_eq!(got.found.len(), n);
            for (f, (c, p)) in got.found.iter().zip(&want) {
                assert_eq!(&f.choice, c, "seed {seed}, {heads} heads");
                // The same products in the same order: the same bits.
                assert_eq!(f.probability.to_bits(), p.to_bits());
            }
        }
    }
}

#[test]
fn the_starts_are_distinct_and_a_swap_or_a_negation_counts_once() {
    for negate in [false, true] {
        let t = small_table(negate);
        let open = vec![false; t.vars().len()];
        let (rows, conf) = outputs(&t, 11, 3, 2.0);
        let m = mixture(&t, &rows, &conf);
        let found = search(&t, &m, 40, &open).found;
        let keys: BTreeSet<Choice> = found.iter().map(|f| t.key(&f.choice)).collect();
        assert_eq!(keys.len(), found.len());
        for f in &found {
            // The orientation kept is the more probable one (of the whole class).
            for s in 0..t.swaps().len() {
                assert!(f.probability >= m.probability(&t.swapped(&f.choice, s)));
            }
            for n in 0..t.negations().len() {
                assert!(f.probability >= m.probability(&t.negated(&f.choice, n)));
            }
        }
        assert_eq!(
            found.iter().map(|f| f.choice.clone()).collect::<Vec<_>>(),
            brute_classes(&t, &m, &open)
                .into_iter()
                .take(40)
                .map(|(c, _)| c)
                .collect::<Vec<_>>()
        );
    }
    // The class of a negation and the swap together: 8 choices, one key.
    let t = small_table(true);
    let c: Choice = vec![1, 0, 1, 0, 1, 1, 2, 0, 0, 1];
    let mut class = BTreeSet::new();
    for a in [false, true] {
        for b in [false, true] {
            for s in [false, true] {
                let mut x = c.clone();
                if a {
                    x = t.negated(&x, 0);
                }
                if b {
                    x = t.negated(&x, 1);
                }
                if s {
                    x = t.swapped(&x, 0);
                }
                class.insert(x);
            }
        }
    }
    assert_eq!(class.len(), 8);
    let keys: BTreeSet<Choice> = class.iter().map(|x| t.key(x)).collect();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys.first(), class.first());
}

#[test]
fn the_first_start_of_agreeing_heads_is_their_choice() {
    let t = small_table(false);
    let (one, _) = outputs(&t, 5, 1, 4.0);
    let rows = vec![one[0].clone(); 4];
    let m = mixture(&t, &rows, &[0.0; 4]);
    let first = search(&t, &m, 1, &vec![false; t.vars().len()]).found[0].clone();
    assert_eq!(t.key(&first.choice), t.key(&t.head_choice(&rows[0])));
    assert_eq!(first.head, 0, "ties to the lower head");
}

#[test]
fn a_choice_takes_the_row_of_its_most_responsible_head() {
    let t = small_table(false);
    let (rows, conf) = outputs(&t, 7, 4, 2.0);
    let m = mixture(&t, &rows, &conf);
    for f in search(&t, &m, 4, &vec![false; t.vars().len()]).found {
        let w = m.weights(&f.choice);
        let best = (0..4).fold(0, |b, h| if w[h] > w[b] { h } else { b });
        assert_eq!(f.head, best);
    }
}

#[test]
fn decode_keep_never_loses_a_heads_own_choice() {
    let t = small_table(false);
    let open = vec![false; t.vars().len()];
    let (mut rows, mut conf) = outputs(&t, 31, 8, 1.0);
    // Two repeats of head 0's choice, with lower confidences.
    rows[5] = rows[0].clone();
    rows[6] = rows[0].clone();
    conf[0] = 3.0;
    conf[5] = -2.0;
    conf[6] = -3.0;
    let m = mixture(&t, &rows, &conf);
    let pb = problem(&t, &m, &open);
    let own: Vec<Choice> = rows.iter().map(|r| t.key(&t.head_choice(r))).collect();
    let mut order: Vec<usize> = (0..8).collect();
    order.sort_by(|a, b| conf[*b].partial_cmp(&conf[*a]).unwrap());
    let today = keep(&pb, &own, &conf, JointCfg::OFF, &mut KeySigner(&t));
    assert_eq!(today.kept, order, "today's decode");
    assert!(today.dropped.is_empty() && today.new.found.is_empty() && today.new.expanded == 0);
    let distinct: BTreeSet<Choice> = own.iter().cloned().collect();
    let repeats = 8 - distinct.len();
    assert!(repeats >= 2);
    for (replace, extra) in [(1, 0), (2, 0), (0, 3), (2, 2), (3, 0), (4, 1), (8, 0)] {
        let cfg = JointCfg { replace, extra };
        let k = keep(&pb, &own, &conf, cfg, &mut KeySigner(&t));
        let dropped = replace.min(repeats);
        assert_eq!(k.dropped.len(), dropped);
        assert_eq!(k.kept.len() + k.new.found.len(), 8 + extra);
        // Every head's own choice is still a start.
        let all: BTreeSet<Choice> = k
            .kept
            .iter()
            .map(|h| own[*h].clone())
            .chain(k.new.found.iter().map(|f| t.key(&f.choice)))
            .collect();
        assert!(distinct.is_subset(&all));
        // The kept are today's order without the dropped.
        let want: Vec<usize> = order
            .iter()
            .copied()
            .filter(|h| !k.dropped.contains(h))
            .collect();
        assert_eq!(k.kept, want);
        // The new ones: as many as wanted, distinct, none a head's, in descending probability.
        assert_eq!(k.new.found.len(), dropped + extra);
        let new: BTreeSet<Choice> = k.new.found.iter().map(|f| t.key(&f.choice)).collect();
        assert_eq!(new.len(), k.new.found.len());
        assert!(new.is_disjoint(&distinct));
        assert!(
            k.new
                .found
                .windows(2)
                .all(|w| w[0].probability >= w[1].probability)
        );
        if replace >= 1 {
            assert!(!k.kept.contains(&6), "the lowest-ranked repeat goes first");
        }
    }
    // The new choices are the most probable ones that no head has.
    let want: Vec<Choice> = brute_classes(&t, &m, &open)
        .into_iter()
        .map(|(c, _)| c)
        .filter(|c| !distinct.contains(&t.key(c)))
        .take(3)
        .collect();
    let k = keep(
        &pb,
        &own,
        &conf,
        JointCfg {
            replace: 0,
            extra: 3,
        },
        &mut KeySigner(&t),
    );
    assert_eq!(
        k.new
            .found
            .iter()
            .map(|f| f.choice.clone())
            .collect::<Vec<_>>(),
        want
    );
}

#[test]
fn a_hidden_variable_is_closed() {
    let t = small_table(false);
    let (rows, conf) = outputs(&t, 3, 3, 2.0);
    let m = mixture(&t, &rows, &conf);
    let free = t.index("free").unwrap();
    let mut hidden = vec![false; t.vars().len()];
    hidden[free] = true;
    let found = search(&t, &m, 10, &hidden).found;
    assert!(found.iter().all(|f| f.choice[free] == DEAD));
    // Summing the free group out of the brute-force table gives the same order and probabilities.
    let want = brute_classes(&t, &m, &hidden);
    for (f, (c, p)) in found.iter().zip(&want) {
        assert_eq!(&f.choice, c);
        // Summed out, the group's options add to 1 within the f32 softmax's rounding.
        assert!(
            (f.probability - p).abs() <= 1e-6 * p,
            "{} {p}",
            f.probability
        );
    }
}

#[test]
fn the_overwritten_row_reads_as_its_choice() {
    let t = small_table(false);
    let (rows, conf) = outputs(&t, 9, 3, 2.0);
    let m = mixture(&t, &rows, &conf);
    for f in search(&t, &m, 6, &vec![false; t.vars().len()]).found {
        let row = t.row_of(&rows[f.head], &f.choice);
        assert_eq!(t.head_choice(&row), f.choice);
    }
}

#[test]
fn the_search_is_deterministic_and_stops_at_its_cap() {
    let t = small_table(false);
    let open = vec![false; t.vars().len()];
    let (rows, conf) = outputs(&t, 13, 3, 2.0);
    let a = search(&t, &mixture(&t, &rows, &conf), 8, &open);
    let b = search(&t, &mixture(&t, &rows.clone(), &conf.clone()), 8, &open);
    assert_eq!(a, b);
    let m = mixture(&t, &rows, &conf);
    let pb = Problem {
        max_nodes: 5,
        ..problem(&t, &m, &open)
    };
    let capped = top_k(&pb, 8, &BTreeSet::new(), &mut KeySigner(&t));
    assert!(capped.capped && capped.expanded == 5 && capped.found.len() < 8);
}

#[test]
fn a_table_is_refused_when_a_gate_reads_ahead() {
    let v = vec![
        Var::new(
            "x",
            VarKind::Group,
            0,
            2,
            Gate {
                all: vec![1],
                any: vec![],
            },
        ),
        Var::new("f", VarKind::Flag, 2, 2, Gate::default()),
    ];
    assert!(Table::new(v, Vec::new(), Vec::new(), 3).is_err());
}

#[test]
fn the_settings_have_ids() {
    assert_eq!(JointCfg::default(), JointCfg::OFF);
    assert!(JointCfg::OFF.is_off());
    for c in [
        JointCfg::OFF,
        JointCfg {
            replace: 2,
            extra: 4,
        },
    ] {
        assert_eq!(JointCfg::from_id(&c.id()), Some(c));
    }
    assert_eq!(
        JointCfg::from_id("4,0"),
        Some(JointCfg {
            replace: 4,
            extra: 0
        })
    );
    assert_eq!(JointCfg::from_id("keep-r2"), None);
}

// ---------------------------------------------------------------------------------------------------------------
// Layouts 1 and 2
// ---------------------------------------------------------------------------------------------------------------

fn held() -> Hearing {
    Hearing::of_phrase(phrases::phrase(HELD).unwrap())
}

#[test]
fn layout_1s_table_is_the_references() {
    let l = OutputLayout::v1();
    let t = Table::of(&l);
    let names: Vec<&str> = FIXTURE_VARIABLES.split(' ').collect();
    assert_eq!(
        t.vars().iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        names
    );
    let kinds: Vec<VarKind> = t.vars().iter().map(|v| v.kind).collect();
    assert_eq!(&kinds[..4], &[VarKind::Flag; 4]);
    assert_eq!(&kinds[4..20], &[VarKind::Cell; 16]);
    assert_eq!(&kinds[20..], &[VarKind::Group; 7]);
    // The discrete entries, each once: the categorical, structure and presence segments.
    let mut rows: Vec<usize> = t
        .vars()
        .iter()
        .flat_map(|v| v.start..v.start + v.len())
        .collect();
    rows.sort_unstable();
    let want: Vec<usize> = l
        .segments()
        .iter()
        .filter(|(k, _, _)| ["categorical", "structure", "presence"].contains(k))
        .flat_map(|(_, a, b)| *a..*b)
        .collect();
    assert_eq!(rows, want);
    // The reference's gates and swap.
    let gate = |name: &str| t.vars()[t.index(name).unwrap()].gate.clone();
    assert_eq!(gate("osc2.wave").all, vec![0]);
    assert_eq!(gate("noise1.color").all, vec![1]);
    assert_eq!(gate("lfo1.shape").any, vec![8, 9, 10, 11]);
    assert_eq!(gate("lfo2.shape").any, vec![12, 13, 14, 15]);
    assert!(gate("voice.mode") == Gate::default() && gate("osc1.wave") == Gate::default());
    assert_eq!(t.swaps(), &[FIXTURE_SWAP.to_vec()]);
    assert!(t.negations().is_empty(), "layout 1 lists no negation");
}

#[test]
fn layout_2s_table_covers_its_discrete_entries_with_earlier_gates() {
    let l = OutputLayout::v2();
    let t = Table::of(&l);
    let mut rows: Vec<usize> = t
        .vars()
        .iter()
        .flat_map(|v| v.start..v.start + v.len())
        .collect();
    rows.sort_unstable();
    let want: Vec<usize> = l
        .segments()
        .iter()
        .filter(|(k, _, _)| ["categorical", "structure", "presence"].contains(k))
        .flat_map(|(_, a, b)| *a..*b)
        .collect();
    assert_eq!(
        rows, want,
        "every discrete entry once; the interval classes are not variables"
    );
    assert_eq!(t.vars().len(), 10 + 4 + 16 + 28 + 7 + 11);
    // The swap exchanges the LFOs' groups and rows; the two saw pairs are listed.
    let s = &t.swaps()[0];
    let name = |i: usize| t.vars()[i].name.clone();
    for g in ["shape", "phase", "one_shot"] {
        let a = t.index(&format!("lfo1.{g}")).unwrap();
        assert_eq!(name(s[a]), format!("lfo2.{g}"));
    }
    assert_eq!(
        name(s[t.index("lfo1->wt1.position").unwrap()]),
        "lfo2->wt1.position"
    );
    assert_eq!(t.negations().len(), 2);
    for n in t.negations() {
        assert_eq!(name(n.var).split('.').nth(1), Some("shape"));
        assert_eq!(n.items, (2, 3), "saw_up and saw_down");
    }
    // Gates from the layout: a group behind its module's switch, a cell behind both ends' switches.
    let gate = |n: &str| t.vars()[t.index(n).unwrap()].gate.clone();
    let flag = |id: &str| t.index(&format!("{id}.enabled")).unwrap();
    assert_eq!(gate("wt1.table").all, vec![flag("wt1")]);
    assert_eq!(
        gate("audio osc2=>wt1.pm").all,
        vec![flag("osc2"), flag("wt1")]
    );
    assert!(
        gate("lfo1->wt1.pm_index")
            .any
            .iter()
            .all(|i| name(*i).starts_with("audio "))
    );
    assert_eq!(gate("lfo1.phase").any.len(), 4 + 6);
}

#[test]
fn a_one_note_job_hides_the_voice_mode_and_the_velocity_row() {
    for l in [OutputLayout::v1(), OutputLayout::v2()] {
        let t = Table::of(&l);
        let hidden = t.hidden(&l, &held());
        let names: Vec<&str> = t
            .vars()
            .iter()
            .zip(&hidden)
            .filter(|(_, h)| **h)
            .map(|(v, _)| v.name.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "velocity->osc1.fine",
                "velocity->osc1.level",
                "velocity->osc1.pw",
                "velocity->filter1.cutoff",
                "voice.mode"
            ]
        );
        // Two notes tell the voice modes apart; still one velocity.
        let two = Hearing::of_phrase(phrases::phrase(OCTAVE_PAIR).unwrap());
        let hidden = t.hidden(&l, &two);
        assert!(!hidden[t.index("voice.mode").unwrap()]);
    }
}

#[test]
fn layout_2_merges_a_swap_and_a_negation_in_decoded_patches() {
    let l = OutputLayout::v2();
    let t = Table::of(&l);
    let h = held();
    let mut row = vec![-4.0f32; l.width()];
    for e in l.continuous() {
        row[e.offset] = 0.5;
    }
    for c in l.routes() {
        row[c.depth] = 0.8;
    }
    let mut r = Rng(5);
    for e in l.categorical() {
        let i = (r.next() % e.len() as u64) as usize;
        row[e.offset + i] = 4.0;
    }
    let cell = |src: &str| {
        l.routes()
            .iter()
            .find(|c| c.src.to_string() == src && c.dst.to_string() == "filter1.cutoff")
            .unwrap()
            .presence
    };
    row[cell("lfo1")] = 4.0;
    let shape = l
        .categorical()
        .iter()
        .find(|e| e.addr.to_string() == "lfo1.shape")
        .unwrap()
        .offset;
    let mut up = row.clone();
    up[shape..shape + 7].fill(-4.0);
    up[shape + 2] = 4.0;
    // Its negation: saw_down (its depths negated, which the signature does not read).
    let mut down = up.clone();
    down[shape + 2] = -4.0;
    down[shape + 3] = 4.0;
    // The listed swap's image of that: every index pair exchanged.
    let mut swapped = down.clone();
    for &(a, b) in &l.swaps()[0].pairs {
        swapped[a] = down[b];
        swapped[b] = down[a];
    }
    let read = |row: &[f32]| t.read(&l.decode(row, &h).unwrap());
    let (pu, pd, ps) = (read(&up), read(&down), read(&swapped));
    assert!(
        pu != pd && pd != ps && pu != ps,
        "three different decoded choices"
    );
    assert_eq!(t.key(&pu), t.key(&pd), "a listed negation counts once");
    assert_eq!(t.key(&pd), t.key(&ps), "a listed swap counts once");
}

// ---------------------------------------------------------------------------------------------------------------
// Lane MHP's cross-check vectors: propose v0-b's outputs on 20 r3/dev samples, with the reference's results
// ---------------------------------------------------------------------------------------------------------------

const FIXTURE_BIN: &[u8] = include_bytes!("../../../tests/fixtures/joint/v0b-dev20.bin");
const FIXTURE_TXT: &str = include_str!("../../../tests/fixtures/joint/v0b-dev20.expected");
const FIXTURE_VARIABLES: &str = "osc2.enabled noise1.enabled comp1.enabled reverb1.enabled env2->osc1.fine env2->osc1.level env2->osc1.pw env2->filter1.cutoff lfo1->osc1.fine lfo1->osc1.level lfo1->osc1.pw lfo1->filter1.cutoff lfo2->osc1.fine lfo2->osc1.level lfo2->osc1.pw lfo2->filter1.cutoff velocity->osc1.fine velocity->osc1.level velocity->osc1.pw velocity->filter1.cutoff voice.mode osc1.wave osc2.wave noise1.color filter1.mode lfo1.shape lfo2.shape";
const FIXTURE_SWAP: [usize; 27] = [
    0, 1, 2, 3, 4, 5, 6, 7, 12, 13, 14, 15, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26,
    25,
];
/// The fixture's hidden variable: `voice.mode`, as under a create job's one note.
const FIXTURE_HIDDEN: usize = 20;
const LISTS: [(&str, JointCfg); 3] = [
    ("keep_0_0", JointCfg::OFF),
    (
        "keep_2_0",
        JointCfg {
            replace: 2,
            extra: 0,
        },
    ),
    (
        "keep_0_4",
        JointCfg {
            replace: 0,
            extra: 4,
        },
    ),
];

/// One sample's outputs: 8 confidences and 8 rows of 102.
fn fixture_sample(i: usize) -> (Vec<Vec<f32>>, Vec<f32>) {
    let per = 8 + 8 * 102;
    let f = |j: usize| {
        let b = &FIXTURE_BIN[(i * per + j) * 4..(i * per + j) * 4 + 4];
        f32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };
    let conf = (0..8).map(f).collect();
    let rows = (0..8)
        .map(|h| (0..102).map(|j| f(8 + h * 102 + j)).collect())
        .collect();
    (rows, conf)
}

/// The reference's starts of sample `i` in list `list`: (choice, probability, head).
fn reference(i: usize, list: &str) -> List {
    FIXTURE_TXT
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            (f.len() == 5 && f[0] == i.to_string() && f[1] == list).then(|| {
                let choice = f[2]
                    .chars()
                    .map(|c| {
                        if c == '.' {
                            DEAD
                        } else {
                            c as i16 - '0' as i16
                        }
                    })
                    .collect();
                (choice, f[3].parse().unwrap(), f[4].parse().unwrap())
            })
        })
        .collect()
}

/// The port's starts of one sample: `top_k` (8) and the three `keep` settings, as (choice, probability, head).
/// One list of starts: (choice, probability, head).
type List = Vec<(Choice, f64, usize)>;

fn port(table: &Table, rows: &[Vec<f32>], conf: &[f32]) -> Vec<(String, List)> {
    let m = mixture(table, rows, conf);
    let mut hidden = vec![false; table.vars().len()];
    hidden[FIXTURE_HIDDEN] = true;
    let pb = problem(table, &m, &hidden);
    let found = |s: &Search| {
        s.found
            .iter()
            .map(|f| (f.choice.clone(), f.probability, f.head))
            .collect::<Vec<_>>()
    };
    let mut out = vec![(
        "top_k_8".to_owned(),
        found(&top_k(&pb, 8, &BTreeSet::new(), &mut KeySigner(table))),
    )];
    // A head's own choice with the hidden variable closed, as the reference reads it.
    let own_choice = |h: usize| {
        let mut c = table.head_choice(&rows[h]);
        c[FIXTURE_HIDDEN] = DEAD;
        c
    };
    let own: Vec<Choice> = (0..8).map(|h| table.key(&own_choice(h))).collect();
    for (name, cfg) in LISTS {
        let k = keep(&pb, &own, conf, cfg, &mut KeySigner(table));
        let mut starts: List = k
            .kept
            .iter()
            .map(|&h| (own_choice(h), m.probability(&own_choice(h)), h))
            .collect();
        starts.extend(found(&k.new));
        out.push((name.to_owned(), starts));
    }
    out
}

/// Two choices whose probabilities are this close (relative) may leave the queue in either order: the reference
/// computes `exp` in `f64` (numpy), the port in `f32` (`libm::expf`), about 1e-6 apart.
const TIE: f64 = 1e-5;

#[test]
fn the_port_agrees_with_the_reference_on_v0bs_dev_outputs() {
    let t = Table::of(&OutputLayout::v1());
    let mut swaps = 0;
    for i in 0..20 {
        let (rows, conf) = fixture_sample(i);
        for (name, got) in port(&t, &rows, &conf) {
            let want = reference(i, &name);
            assert_eq!(got.len(), want.len(), "sample {i} {name}");
            for (j, ((gc, gp, gh), (wc, wp, wh))) in got.iter().zip(&want).enumerate() {
                assert!(
                    (gp - wp).abs() <= TIE * wp,
                    "sample {i} {name} #{j}: {gp} against {wp}"
                );
                if gc == wc {
                    assert_eq!(gh, wh, "sample {i} {name} #{j}: the head");
                } else {
                    // A near tie that left in the other order: the other one is the neighbour's.
                    let near = |k: usize| {
                        want.get(k)
                            .is_some_and(|(c, p, _)| c == gc && (p - wp).abs() <= TIE * wp)
                    };
                    assert!(
                        near(j + 1) || (j > 0 && near(j - 1)),
                        "sample {i} {name} #{j}: {gc:?} against {wc:?}"
                    );
                    swaps += 1;
                }
            }
        }
    }
    eprintln!("{swaps} near ties left in the other order");
    assert!(swaps <= 4, "{swaps} near ties left in the other order");
}

/// The port's own bits on the 20 samples (choices, probabilities, heads of `top_k` and the three settings): the same
/// on every run and every platform (the golden workflow runs `--lib propose::`). A deliberate change to the
/// arithmetic moves it, and says so in the commit.
#[test]
fn the_ports_bits_are_pinned() {
    let t = Table::of(&OutputLayout::v1());
    let mut hash = Sha256::new();
    for i in 0..20 {
        let (rows, conf) = fixture_sample(i);
        for (name, starts) in port(&t, &rows, &conf) {
            hash.update(name.as_bytes());
            for (c, p, h) in starts {
                for v in c {
                    hash.update(v.to_le_bytes());
                }
                hash.update(p.to_bits().to_le_bytes());
                hash.update((h as u64).to_le_bytes());
            }
        }
    }
    let got = hex(&hash.finalize());
    assert_eq!(got, PINNED_PORT);
}

const PINNED_PORT: &str = "bad15876d70cf7b5cb3d4d637de63b6e623c6487f68610c81b41696f33b9d554";

/// The production decode on the 20 samples under the held phrase: off is today's decode (the 20-input golden of
/// today's decoded patches, pinned), and each setting keeps today's starts, drops only repeats, and adds decoded
/// choices no head has, distinct, in descending probability.
#[test]
fn the_production_decode_on_v0bs_dev_outputs() {
    let l = OutputLayout::v1();
    let t = Table::of(&l);
    let h = held();
    let mut today_hash = Sha256::new();
    let mut joint_hash = Sha256::new();
    let mut added = 0;
    for i in 0..20 {
        let (rows, conf) = fixture_sample(i);
        let patches: Vec<Patch> = rows.iter().map(|r| l.decode(r, &h).unwrap()).collect();
        let heads: Vec<Head<'_>> = (0..8)
            .map(|k| Head {
                hypothesis: k,
                confidence: conf[k],
                row: &rows[k],
                patch: &patches[k],
            })
            .collect();
        let off = decode_keep(&l, &heads, &h, Reading::Scalar, JointCfg::OFF);
        let mut order: Vec<usize> = (0..8).collect();
        order.sort_by(|a, b| conf[*b].partial_cmp(&conf[*a]).unwrap());
        assert_eq!(off.kept, order);
        assert!(off.dropped.is_empty() && off.added.is_empty());
        for k in &off.kept {
            today_hash.update(exact_hash(&patches[*k]).0);
        }
        let own: BTreeSet<Choice> = patches.iter().map(|p| t.key(&t.read(p))).collect();
        for (r, e) in [(2, 0), (4, 0), (2, 4)] {
            let cfg = JointCfg {
                replace: r,
                extra: e,
            };
            let d = decode_keep(&l, &heads, &h, Reading::Scalar, cfg);
            assert!(!d.capped && d.undecodable == 0);
            let want: Vec<usize> = order
                .iter()
                .copied()
                .filter(|k| !d.dropped.contains(k))
                .collect();
            assert_eq!(d.kept, want, "the kept starts are today's");
            for k in &d.dropped {
                let mine = t.key(&t.read(&patches[*k]));
                assert!(
                    order
                        .iter()
                        .take_while(|x| *x != k)
                        .any(|x| t.key(&t.read(&patches[*x])) == mine),
                    "a dropped head repeats an earlier one"
                );
            }
            assert_eq!(d.added.len(), d.dropped.len() + e);
            let new: BTreeSet<Choice> = d.added.iter().map(|a| t.key(&t.read(&a.patch))).collect();
            assert_eq!(new.len(), d.added.len(), "distinct");
            assert!(new.is_disjoint(&own), "no head's");
            assert!(
                d.added
                    .windows(2)
                    .all(|w| w[0].probability >= w[1].probability)
            );
            added += d.added.len();
            joint_hash.update(cfg.id().as_bytes());
            for a in &d.added {
                joint_hash.update((a.hypothesis as u64).to_le_bytes());
                joint_hash.update(a.probability.to_bits().to_le_bytes());
                joint_hash.update(exact_hash(&a.patch).0);
            }
        }
    }
    assert!(added > 0);
    assert_eq!(hex(&today_hash.finalize()), PINNED_TODAY);
    assert_eq!(hex(&joint_hash.finalize()), PINNED_JOINT);
}

const PINNED_TODAY: &str = "6ff9c6723720551524ddfbc5f361d59b61e39723a4148608b58a7bc62d63873a";
const PINNED_JOINT: &str = "9e229bcb72d62b2ac55ea2af66d3ed1937eb64a79e435f46c9bc658973410a5b";
