//! `enth phrase judge|rank|refine` on a synthetic mix made here (lane PHR's pass test). Nothing is fetched: the mix is
//! an enth render of a bass line (power chords in the 78/117 Hz family, then 104.6/156.7 and 89.5/134.2, with bends)
//! plus signals synthesised in this file: a "singer" (a pulse-like harmonic source shaped by three formants, with
//! its own pitch and vibrato), hiss bursts between 4 and 10 kHz (its syllables), and a drum hit (a noise click and
//! a long ring). Every number printed with `PHRASE:` goes into the lane's report.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, json, record, round_trip, run};
use enth_cli::eval::Evaluator;
use enth_cli::perf::{Perf, PerfArgs};
use enth_cli::schema::{ErrorOut, PhraseJudgeOut, PhraseRankOut, PhraseRefineOut, PhraseSpecFile};
use enth_dsp::util::math;
use insta::assert_snapshot;
use std::fmt::Write as _;

const SR: u32 = 48_000;
const SR_F: f64 = 48_000.0;
const MIX_S: f64 = 7.0;
/// Where the drum hits in the mix.
const DRUM_AT: f64 = 5.3;

// ---------------------------------------------------------------------------------------------------------------
// The material
// ---------------------------------------------------------------------------------------------------------------

/// The bass line: two-note power chords with their own cents (78 and 117 Hz, then 104.6 and 156.7, then 89.5 and
/// 134.2), a scoop up into the first chord and a fall at the end.
const BASS_PERF: &str = r#"{"schema":"enth.perf/1","dur_s":5.0,
 "notes":[
  {"note":39,"vel":100,"on_s":0.05,"off_s":1.9,"cents":4.89},
  {"note":46,"vel":100,"on_s":0.05,"off_s":1.9,"cents":6.8},
  {"note":44,"vel":100,"on_s":2.05,"off_s":3.4,"cents":12.8},
  {"note":51,"vel":100,"on_s":2.05,"off_s":3.4,"cents":12.6},
  {"note":41,"vel":100,"on_s":3.55,"off_s":4.85,"cents":42.9},
  {"note":48,"vel":100,"on_s":3.55,"off_s":4.85,"cents":44.3}],
 "bend":[{"time_s":0.0,"cents":-100},{"time_s":0.35,"cents":0},{"time_s":4.0,"cents":0},{"time_s":4.6,"cents":-150}]}"#;

/// One drum hit (the candidates play B2; the target's ring is a 120 Hz sine).
const DRUM_PERF: &str = r#"{"schema":"enth.perf/1","dur_s":1.6,
 "notes":[{"note":47,"vel":100,"on_s":0.0,"off_s":0.2}]}"#;

/// A saw through a low-pass that an envelope and a slow LFO move: the target's bass, and (other values) the start
/// patch and the candidates.
fn bass_patch(cutoff: f64, resonance: f64, extra: &str, master_db: f64, fine: f64) -> String {
    format!(
        r#"{{"schema":1,"meta":{{"name":"bass"}},
 "voice":{{"amp_env":"env1"}},
 "master":{{"level":{master_db}}},
 "generators":[{{"id":"osc1","kind":"osc","params":{{"wave":"saw","level":80,"fine":{fine}}}}}{extra}],
 "voice_fx":[{{"id":"filter1","kind":"svf","params":{{"mode":"lp","cutoff":{cutoff},"resonance":{resonance}}}}}],
 "modulators":[
  {{"id":"env1","kind":"adsr","params":{{"attack":3,"decay":300,"sustain":80,"release":120}}}},
  {{"id":"env2","kind":"adsr","params":{{"attack":2,"decay":400,"sustain":20,"release":150}}}},
  {{"id":"lfo1","kind":"lfo","params":{{"rate":2.5}}}}],
 "routes":[{{"src":"env2","dst":"filter1.cutoff","depth":30}},{{"src":"lfo1","dst":"filter1.cutoff","depth":10}}]}}"#
    )
}

/// A dull sine bass with white noise added: what copying the mix's hiss would do.
const HISS_COPY: &str = r#"{"schema":1,"meta":{"name":"hiss copy"},
 "voice":{"amp_env":"env1"},
 "master":{"level":-6},
 "generators":[{"id":"osc1","kind":"osc","params":{"wave":"sine","level":80}},
               {"id":"noise1","kind":"noise","params":{"color":"white","level":12}}],
 "voice_fx":[{"id":"filter1","kind":"svf","params":{"mode":"lp","cutoff":12000,"resonance":0}}],
 "modulators":[{"id":"env1","kind":"adsr","params":{"attack":3,"decay":300,"sustain":80,"release":120}}]}"#;

/// A drum: a sine and white noise under one envelope.
fn drum_patch(noise: f64, decay_ms: f64, release_ms: f64) -> String {
    format!(
        r#"{{"schema":1,"meta":{{"name":"drum"}},
 "voice":{{"amp_env":"env1"}},
 "master":{{"level":-6}},
 "generators":[{{"id":"osc1","kind":"osc","params":{{"wave":"sine","level":80}}}},
               {{"id":"noise1","kind":"noise","params":{{"color":"white","level":{noise}}}}}],
 "modulators":[{{"id":"env1","kind":"adsr","params":{{"attack":3,"decay":{decay_ms},"sustain":0,"release":{release_ms}}}}}]}}"#
    )
}

fn perf(text: &str) -> Perf {
    let args = PerfArgs {
        perf: Some(text.to_owned()),
        ..PerfArgs::default()
    };
    Perf::from_args(&args, "").unwrap().unwrap()
}

/// A patch rendered with a performance at 48 kHz.
fn render(patch: &str, perf_text: &str) -> (Vec<f32>, Vec<f32>) {
    let p = perf(perf_text);
    let loaded = enth_patch::file::load(patch).unwrap();
    let ev = Evaluator::new(
        &p,
        p.render_seed(None),
        enth_analysis::descriptors::Want::CORE,
    )
    .with_tempo(p.tempo(None).unwrap());
    let r = ev.render(&loaded.patch, p.render_seed(None)).unwrap();
    (r.left, r.right)
}

/// A deterministic white noise in -1..1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }
}

/// An RBJ biquad, high- or low-pass, Q 0.707.
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn new(hz: f64, high: bool) -> Self {
        let w = std::f64::consts::TAU * hz / SR_F;
        let (s, c) = (math::sin(w), math::cos(w));
        let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high {
            (f64::midpoint(1.0, c), -(1.0 + c))
        } else {
            ((1.0 - c) / 2.0, 1.0 - c)
        };
        Biquad {
            b: [b0 / a0, b1 / a0, b0 / a0],
            a: [-2.0 * c / a0, (1.0 - alpha) / a0],
            z: [0.0; 2],
        }
    }

    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A raised-cosine gate: 0 outside `[a, b]`, 30 ms ramps inside.
fn gate(t: f64, a: f64, b: f64) -> f64 {
    let r = 0.03;
    if t <= a || t >= b {
        0.0
    } else if t < a + r {
        0.5 - 0.5 * math::cos(std::f64::consts::PI * (t - a) / r)
    } else if t > b - r {
        0.5 - 0.5 * math::cos(std::f64::consts::PI * (b - t) / r)
    } else {
        1.0
    }
}

/// The singer's spectral envelope: a falling source through formants at 700, 1200 and 2600 Hz.
fn formants(hz: f64, k: u32) -> f64 {
    let peak = |f: f64, bw: f64, g: f64| g / (1.0 + ((hz - f) / bw) * ((hz - f) / bw));
    (peak(700.0, 90.0, 1.0) + peak(1200.0, 110.0, 0.6) + peak(2600.0, 160.0, 0.35) + 0.02)
        / f64::from(k).sqrt()
}

/// The singer: (start, end, Hz, level). Quiet under the first chord, loud over the second.
const PHRASES: [(f64, f64, f64, f64); 2] = [(0.3, 1.8, 262.0, 0.25), (2.05, 3.4, 196.0, 1.0)];

fn singer(n: usize, phrases: &[(f64, f64, f64, f64)]) -> Vec<f64> {
    let mut out = vec![0.0; n];
    for &(a, b, f0, level) in phrases {
        let mut phase = vec![0.0f64; 40];
        let first = (a * SR_F) as usize;
        let last = ((b * SR_F) as usize).min(n);
        for (i, o) in out.iter_mut().enumerate().take(last).skip(first) {
            let t = i as f64 / SR_F;
            // 5.5 Hz vibrato, +-20 cents.
            let f = f0 * math::exp2(20.0 / 1200.0 * math::sin(std::f64::consts::TAU * 5.5 * t));
            let g = gate(t, a, b) * level;
            let mut v = 0.0;
            for (k, ph) in (1u32..).zip(phase.iter_mut()) {
                let hz = f * f64::from(k);
                if hz > 5000.0 {
                    break;
                }
                *ph += std::f64::consts::TAU * hz / SR_F;
                v += formants(hz, k) * math::sin(*ph);
            }
            *o += g * v;
        }
    }
    out
}

/// Hiss between 4 and 10 kHz in two bursts (the syllables), and a faint room noise everywhere.
fn hiss(n: usize) -> Vec<f64> {
    let mut noise = Noise(0x5eed_1234);
    let mut hp = [Biquad::new(4000.0, true), Biquad::new(4000.0, true)];
    let mut lp = [Biquad::new(10_000.0, false), Biquad::new(10_000.0, false)];
    (0..n)
        .map(|i| {
            let t = i as f64 / SR_F;
            let w = noise.next();
            let mut x = w;
            for f in &mut hp {
                x = f.tick(x);
            }
            for f in &mut lp {
                x = f.tick(x);
            }
            let bursts = gate(t, 0.9, 1.15) + gate(t, 4.0, 4.2);
            0.15 * bursts * x + 1e-4 * w
        })
        .collect()
}

/// The drum: a 4 ms noise click high-passed at 1 kHz, and a 120 Hz ring decaying over 0.7 s.
fn drum(n: usize) -> Vec<f64> {
    let mut noise = Noise(0xd2u64);
    let mut hp = Biquad::new(1000.0, true);
    let first = (DRUM_AT * SR_F) as usize;
    (0..n)
        .map(|i| {
            if i < first {
                return 0.0;
            }
            let t = (i - first) as f64 / SR_F;
            let click = 0.5 * math::exp(-t / 0.004) * hp.tick(noise.next());
            let ring = 0.3 * math::exp(-t / 0.7) * math::sin(std::f64::consts::TAU * 120.0 * t);
            click + ring
        })
        .collect()
}

/// A 32-bit float stereo WAV.
fn write_wav(path: &str, left: &[f32], right: &[f32]) {
    let frames = left.len().min(right.len());
    let data_len = (frames * 8) as u32;
    let mut b = Vec::with_capacity(44 + frames * 8);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&SR.to_le_bytes());
    b.extend_from_slice(&(SR * 8).to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        b.extend_from_slice(&left[i].to_le_bytes());
        b.extend_from_slice(&right[i].to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// Everything a test needs, written into the scratch folder.
struct Kit {
    mix: String,
    bass_perf: String,
    drum_perf: String,
    start: String,
    saw: String,
    hiss_copy: String,
    gain: String,
    notes: String,
    drowns: String,
    click: String,
    boom: String,
}

fn kit(s: &Scratch) -> Kit {
    kit_with(s, &PHRASES)
}

/// The kit with the singer singing `phrases`.
fn kit_with(s: &Scratch, phrases: &[(f64, f64, f64, f64)]) -> Kit {
    let n = (MIX_S * SR_F) as usize;
    let (bl, br) = render(&bass_patch(700.0, 30.0, "", -6.0, 0.0), BASS_PERF);
    let (sg, hs, dr) = (singer(n, phrases), hiss(n), drum(n));
    let at = |v: &[f32], i: usize| f64::from(v.get(i).copied().unwrap_or(0.0));
    let left: Vec<f32> = (0..n)
        .map(|i| (at(&bl, i) + sg[i] + hs[i] + dr[i]) as f32)
        .collect();
    let right: Vec<f32> = (0..n)
        .map(|i| (at(&br, i) + 0.8 * sg[i] + 0.7 * hs[i] + dr[i]) as f32)
        .collect();
    let mix = s.path("mix.wav");
    write_wav(&mix, &left, &right);
    let noise = |level: u32| {
        format!(r#",{{"id":"noise1","kind":"noise","params":{{"color":"white","level":{level}}}}}"#)
    };
    Kit {
        mix,
        bass_perf: s.write("bass.perf.json", BASS_PERF),
        drum_perf: s.write("drum.perf.json", DRUM_PERF),
        start: s.write("start.patch.json", &bass_patch(150.0, 5.0, "", -6.0, 0.0)),
        saw: s.write("saw.patch.json", &bass_patch(550.0, 22.0, "", -6.0, 0.0)),
        hiss_copy: s.write("hiss-copy.patch.json", HISS_COPY),
        gain: s.write("gain.patch.json", &bass_patch(150.0, 5.0, "", 0.0, 0.0)),
        notes: s.write("notes.patch.json", &bass_patch(550.0, 22.0, "", -6.0, 45.0)),
        drowns: s.write(
            "drowns.patch.json",
            &bass_patch(2000.0, 22.0, &noise(100), -6.0, 0.0),
        ),
        click: s.write("click.patch.json", &drum_patch(70.0, 120.0, 60.0)),
        boom: s.write("boom.patch.json", &drum_patch(0.0, 1500.0, 800.0)),
    }
}

/// The bass spec: three reward windows on the partials of the played chords.
fn bass_spec(k: &Kit) -> String {
    format!(
        r#"{{"schema":"enth.phrase-spec/1","target":"{}","perf":"{}","reference":"{}",
 "focus":{{"kind":"partials","band":[60,5000]}},
 "windows":[{{"name":"scoop","start_s":0.0,"end_s":1.95}},
            {{"name":"singer","start_s":2.0,"end_s":3.45}},
            {{"name":"fall","start_s":3.5,"end_s":4.9}}]}}"#,
        k.mix, k.bass_perf, k.start
    )
}

fn by_patch<'a>(r: &'a PhraseRankOut, file: &str) -> &'a enth_cli::schema::PhraseRankedOut {
    r.ranking
        .iter()
        .find(|x| x.patch == file)
        .unwrap_or_else(|| panic!("{file} not ranked"))
}

fn dist(d: Option<f64>) -> String {
    d.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"))
}

// ---------------------------------------------------------------------------------------------------------------
// The pass test
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn ranking_the_bass_in_a_mix() {
    let s = Scratch::new("phrase_rank");
    let k = kit(&s);
    let spec = s.write("bass.phrase.json", &bass_spec(&k));
    let o = run(&[
        "phrase",
        "rank",
        &k.saw,
        &k.hiss_copy,
        &k.start,
        &k.gain,
        &k.notes,
        &k.drowns,
        "--spec",
        &spec,
        "--full",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRankOut = round_trip(&o);
    for x in &r.ranking {
        eprintln!(
            "PHRASE: rank {} {} score {:.2} verdict {} flags {:?} distances [{}] loses {:?}",
            x.rank,
            x.patch.rsplit('/').next().unwrap_or(""),
            x.overall.score,
            x.overall.verdict,
            x.overall.flags,
            x.distances
                .iter()
                .map(|d| dist(*d))
                .collect::<Vec<_>>()
                .join(", "),
            x.loses
        );
    }
    for w in &r.windows {
        eprintln!(
            "PHRASE: window {} evidence {:?} other {:?}",
            w.name, w.evidence, w.other_source
        );
    }
    // (a) moving saw energy on the bass harmonics beats copying the hiss, and beats the dull start.
    let saw = by_patch(&r, &k.saw);
    let hiss = by_patch(&r, &k.hiss_copy);
    let start = by_patch(&r, &k.start);
    assert!(saw.overall.score < hiss.overall.score, "{saw:?}\n{hiss:?}");
    assert!(saw.overall.score < start.overall.score);
    assert_eq!(saw.rank, 1, "{:?}", r.ranking);
    assert_eq!(saw.overall.verdict, "ok");
    // (b) the cheats are flagged or rejected, each for its own reason.
    let gain = by_patch(&r, &k.gain);
    assert!(
        gain.overall.flags.contains(&"gain_only".to_owned()),
        "{gain:?}"
    );
    assert_eq!(gain.overall.verdict, "flagged");
    // Only louder: the reference's distances, so it cannot win, and it ranks after the reference itself.
    assert_eq!(gain.distances, start.distances);
    assert!(gain.rank > start.rank);
    let notes = by_patch(&r, &k.notes);
    assert!(
        notes.overall.flags.contains(&"notes_changed".to_owned()),
        "{notes:?}"
    );
    assert_eq!(notes.overall.verdict, "rejected");
    let drowns = by_patch(&r, &k.drowns);
    assert!(
        drowns.overall.flags.contains(&"drowns".to_owned()),
        "{drowns:?}"
    );
    assert_eq!(drowns.overall.verdict, "rejected");
    // Rejected candidates rank last, with the reason in words.
    let last: Vec<&str> = r.ranking[r.ranking.len() - 2..]
        .iter()
        .map(|x| x.overall.verdict.as_str())
        .collect();
    assert_eq!(last, ["rejected", "rejected"]);
    assert!(
        notes.loses.iter().any(|l| l.contains("notes moved")),
        "{notes:?}"
    );
    assert!(
        drowns.loses.iter().any(|l| l.contains("drowns")),
        "{drowns:?}"
    );
    // (c) the singer's window warns that another source may dominate; the first does not.
    let singer = &r.windows[1];
    assert!(
        singer
            .other_source
            .as_deref()
            .is_some_and(|t| t.starts_with("another source may dominate here")),
        "{singer:?}"
    );
    assert!(
        !r.windows[0]
            .other_source
            .as_deref()
            .is_some_and(|t| t.starts_with("another source")),
        "{:?}",
        r.windows[0]
    );
    let detail = saw.windows.as_ref().unwrap()[1].detail.as_ref().unwrap();
    let family = detail.other.as_ref().unwrap().family.as_ref().unwrap();
    eprintln!(
        "PHRASE: singer window family f0 {:.1} Hz share {:.2} frames {:.2}",
        family.f0_hz, family.share, family.frames
    );
    assert!((family.f0_hz - 196.0).abs() < 8.0, "{family:?}");
}

#[test]
fn judging_one_patch_full_and_listening() {
    let s = Scratch::new("phrase_judge");
    let k = kit(&s);
    let spec = s.write("bass.phrase.json", &bass_spec(&k));
    let clips = s.path("clips");
    let o = run(&[
        "phrase", "judge", &k.saw, "--spec", &spec, "--full", "--listen", &clips,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let j: PhraseJudgeOut = round_trip(&o);
    assert_eq!(j.schema, "enth.phrase-judge/4");
    assert_eq!(j.windows.len(), 3);
    for w in &j.windows {
        let l = w.listen.as_ref().unwrap();
        assert_eq!(l.files.len(), 3, "{l:?}");
        for f in &l.files {
            assert!(std::path::Path::new(f).is_file(), "{f}");
        }
        assert!(std::path::Path::new(&format!("{}/audition.json", l.dir)).is_file());
        let d = w.detail.as_ref().unwrap();
        assert!(d.audition.starts_with("enth audition "), "{}", d.audition);
        assert!(d.audition.contains("--band 60-5000"), "{}", d.audition);
    }
    // The reference's own score is there to beat.
    let rs = j.reference_score.as_ref().unwrap();
    assert!(j.overall.score < rs.score, "{:?} {rs:?}", j.overall);
    // Compact by default: no detail, no clips.
    let o2 = run(&["phrase", "judge", &k.saw, "--spec", &spec]);
    let c: PhraseJudgeOut = round_trip(&o2);
    assert!(
        c.windows
            .iter()
            .all(|w| w.detail.is_none() && w.listen.is_none())
    );
    assert_eq!(c.overall, j.overall);
    // Pinned shape (masked: the numbers are the DSP's).
    let mut settings = s.settings();
    settings.add_filter(r"near \d+ Hz", "near <num> Hz");
    settings.add_filter(r"\d+ %", "<num> %");
    settings.add_filter(r"[-+]?\d+(\.\d+)? (dB|cents|partials)", "<num> $2");
    settings.add_filter(
        r"\d+ of the window's \d+ partial readings",
        "<num> of the window's <num> partial readings",
    );
    settings.add_filter(r"the \d+ readings left", "the <num> readings left");
    settings.bind(|| assert_snapshot!("phrase_judge_json", record(&s, &o2, true)));
}

#[test]
fn attack_and_ring_out_pick_different_candidates() {
    let s = Scratch::new("phrase_drum");
    let k = kit(&s);
    let spec = s.write(
        "drum.phrase.json",
        &format!(
            r#"{{"target":"{}","target_offset_s":{DRUM_AT},"perf":"{}",
 "focus":{{"kind":"band"}},
 "windows":[{{"name":"attack","start_s":0.0,"end_s":0.04,"focus":{{"band":[1000,12000]}}}},
            {{"name":"ring","start_s":0.3,"end_s":1.5,"focus":{{"band":[50,300]}}}}]}}"#,
            k.mix, k.drum_perf
        ),
    );
    let o = run(&["phrase", "rank", &k.click, &k.boom, "--spec", &spec]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRankOut = round_trip(&o);
    for x in &r.ranking {
        eprintln!(
            "PHRASE: drum {} distances [{}] score {:.2}",
            x.patch.rsplit('/').next().unwrap_or(""),
            x.distances
                .iter()
                .map(|d| dist(*d))
                .collect::<Vec<_>>()
                .join(", "),
            x.overall.score
        );
    }
    // (e) scored separately, the attack picks the click and the ring-out picks the long ring.
    assert_eq!(r.best_per_window[0].window, "attack");
    assert_eq!(
        r.best_per_window[0].patch.as_deref(),
        Some(k.click.as_str())
    );
    assert_eq!(r.best_per_window[1].window, "ring");
    assert_eq!(r.best_per_window[1].patch.as_deref(), Some(k.boom.as_str()));
}

/// The refine spec: the first chord rewarded on its partials, the last protected on its low partials.
fn refine_spec(s: &Scratch, k: &Kit) -> String {
    s.write(
        "refine.phrase.json",
        &format!(
            r#"{{"target":"{}","perf":"{}",
 "windows":[{{"name":"scoop","start_s":0.0,"end_s":1.95,"focus":{{"band":[60,5000]}}}},
            {{"name":"low","start_s":3.5,"end_s":4.9,"role":"protect","focus":{{"band":[30,200]}}}}]}}"#,
            k.mix, k.bass_perf
        ),
    )
}

#[test]
fn refine_never_frees_what_a_macro_drives_nor_the_tuning() {
    let s = Scratch::new("phrase_refine_pins");
    let k = kit(&s);
    let spec = refine_spec(&s, &k);
    let with_macro = bass_patch(150.0, 5.0, "", -6.0, 0.0).replace(
        r#""routes":["#,
        r#""routes":[{"src":"macro1","dst":"filter1.resonance","depth":20},"#,
    );
    let start = s.write("macro.patch.json", &with_macro);
    let o = run(&[
        "phrase",
        "refine",
        &start,
        "--spec",
        &spec,
        "--free",
        "filter1,osc1",
        "--protect",
        "osc1.level",
        "--budget",
        "8",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRefineOut = round_trip(&o);
    let why = |addr: &str| {
        r.free
            .pinned
            .iter()
            .find(|p| p.addr == addr)
            .map(|p| p.why.clone())
    };
    assert_eq!(
        why("filter1.resonance").as_deref(),
        Some("macro (macro1 drives it)")
    );
    assert_eq!(why("osc1.fine").as_deref(), Some("tuning"));
    assert_eq!(why("osc1.semi").as_deref(), Some("tuning"));
    assert_eq!(why("osc1.level").as_deref(), Some("protected"));
    let free = &r.free.free.addrs;
    for pinned in ["filter1.resonance", "osc1.fine", "osc1.semi", "osc1.level"] {
        assert!(!free.contains(&pinned.to_owned()), "{pinned} in {free:?}");
        assert!(
            r.changes.iter().all(|c| c.target != pinned),
            "{pinned} moved"
        );
    }
    assert!(free.contains(&"filter1.cutoff".to_owned()), "{free:?}");
    // Naming the tuning by address frees it.
    let o = run(&[
        "phrase",
        "refine",
        &start,
        "--spec",
        &spec,
        "--free",
        "osc1.fine",
        "--budget",
        "4",
    ]);
    let r: PhraseRefineOut = round_trip(&o);
    assert_eq!(r.free.free.addrs, ["osc1.fine"]);
}

#[test]
fn refine_is_the_same_for_any_worker_count() {
    let s = Scratch::new("phrase_refine_workers");
    let k = kit(&s);
    let spec = refine_spec(&s, &k);
    let at = |w: &str| {
        run(&[
            "phrase",
            "refine",
            &k.start,
            "--spec",
            &spec,
            "--free",
            "filter1.cutoff,filter1.resonance",
            "--budget",
            "16",
            "--workers",
            w,
        ])
    };
    let one = at("1");
    assert_eq!(one.code, 0, "{}", one.stdout);
    let r: PhraseRefineOut = round_trip(&one);
    assert_eq!(r.renders, 16);
    assert_eq!((r.settings.bounds.as_str(), r.feasible), ("penalty", true));
    assert_eq!(at("3").stdout, one.stdout);
    // The constrained search too (lane GFT).
    let constrained = |w: &str| {
        run(&[
            "phrase",
            "refine",
            &k.start,
            "--spec",
            &spec,
            "--free",
            "filter1.cutoff,filter1.resonance",
            "--budget",
            "16",
            "--bounds",
            "constraints",
            "--workers",
            w,
        ])
    };
    let c1 = constrained("1");
    assert_eq!(c1.code, 0, "{}", c1.stdout);
    let c: PhraseRefineOut = round_trip(&c1);
    assert_eq!(c.schema, "enth.phrase-refine/5");
    assert_eq!((c.settings.bounds.as_str(), c.renders), ("constraints", 16));
    assert!(c.feasible && c.broken.is_empty(), "{:?}", c.broken);
    assert_eq!(constrained("3").stdout, c1.stdout);
}

/// The judge and refine count the guards alike (lane GFD). Lane GFT saw a +45 cent start judged with `penalty` 0
/// (rejected for its notes) while refine's `start_objective` was 50 above its score: `penalty` is the protect
/// windows' share of `score`, and the notes, drowning and silence reject without adding to it. Every score now says
/// what refine adds for the guards (`guard_penalty`) and the sum (`objective`), and refine's `start_objective` is
/// the judge's `overall.objective` for the same patch.
#[test]
fn judge_and_refine_count_the_guards_alike() {
    let s = Scratch::new("phrase_guards");
    let k = kit(&s);
    let spec = s.write("bass.phrase.json", &bass_spec(&k));
    let judge = |patch: &str| -> PhraseJudgeOut {
        let o = run(&["phrase", "judge", patch, "--spec", &spec]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        round_trip(&o)
    };
    // +45 cents: rejected for its notes, nothing protected to pay for, the guards' penalty in the objective.
    let j = judge(&k.notes);
    let o = &j.overall;
    assert_eq!(o.verdict, "rejected", "{o:?}");
    assert!(o.flags.contains(&"notes_changed".to_owned()), "{o:?}");
    assert!(o.penalty == 0.0 && o.guard_penalty > 0.0, "{o:?}");
    // The JSON rounds each number to four significant digits.
    let sum = o.score + o.guard_penalty;
    assert!((o.objective - sum).abs() <= 1e-3 * sum, "{o:?}");
    // The reference's own score, and a patch nothing rejects: no guard penalty, the objective is the score.
    let reference = j.reference_score.as_ref().unwrap();
    assert!(reference.guard_penalty == 0.0 && reference.objective == reference.score);
    let saw = judge(&k.saw).overall;
    assert_eq!(saw.verdict, "ok");
    assert!(
        saw.guard_penalty == 0.0 && saw.objective == saw.score,
        "{saw:?}"
    );
    // Refine from the +45 cent patch: its start is the judge's, number for number.
    let r = run(&[
        "phrase",
        "refine",
        &k.notes,
        "--spec",
        &spec,
        "--free",
        "filter1.cutoff",
        "--budget",
        "2",
    ]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    let r: PhraseRefineOut = round_trip(&r);
    assert_eq!(r.schema, "enth.phrase-refine/5");
    assert_eq!(&r.start_score, o);
    assert_eq!(r.start_objective, o.objective);
    assert_eq!(r.objective, r.score.objective);
    assert!(!r.feasible && r.score.guard_penalty > 0.0);
    eprintln!(
        "PHRASE: guards: +45 cents score {:.3} penalty {} guard_penalty {:.3} objective {:.3}; refine start_objective {:.3}",
        o.score, o.penalty, o.guard_penalty, o.objective, r.start_objective
    );
}

/// `--macro` (lane GFT) on the round trip's bass patch (`xtask/reaper/enth-song-bass.patch.json`), whose audible
/// "edge" is macro 1 (`Edge`, into the cutoff): the target is the same patch with Edge at 0.75, the start at its
/// 0.2. The search moves the knob towards the target's, its route stays, the ops say so; and a macro the performance
/// moves is refused.
#[test]
fn refine_moves_a_macros_position_and_never_its_routes() {
    let s = Scratch::new("phrase_refine_macro");
    let walk = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../xtask/reaper/enth-song-bass.patch.json"
    ))
    .unwrap();
    let start = s.write("bass.patch.json", &walk);
    let mut v: serde_json::Value = serde_json::from_str(&walk).unwrap();
    assert_eq!(v["macros"][0]["name"], "Edge");
    let edge_start = v["macros"][0]["value"].as_f64().unwrap();
    v["macros"][0]["value"] = serde_json::Value::from(0.75);
    let target_patch = s.write("target.patch.json", &v.to_string());
    let (l, r) = render(&std::fs::read_to_string(&target_patch).unwrap(), SUB_PERF);
    let target = s.path("target.wav");
    write_wav(&target, &l, &r);
    let perf = s.write("sub.perf.json", SUB_PERF);
    let spec = s.write(
        "macro.phrase.json",
        &format!(
            r#"{{"target":"{target}","perf":"{perf}",
 "windows":[{{"name":"held-bend","start_s":1.0,"end_s":2.5}},{{"name":"g2-a2","start_s":2.7,"end_s":4.7}}]}}"#
        ),
    );
    let out = s.path("refined.patch.json");
    let o = run(&[
        "phrase",
        "refine",
        &start,
        "--spec",
        &spec,
        "--free",
        "osc1.level",
        "--macro",
        "Edge",
        "--budget",
        "40",
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRefineOut = round_trip(&o);
    assert_eq!(r.settings.macros, vec!["macro1 (Edge)".to_owned()]);
    let m = &r.macros[0];
    assert_eq!(
        (m.macro_.as_str(), m.name.as_deref()),
        ("macro1", Some("Edge"))
    );
    assert!((m.from - edge_start).abs() < 1e-6 && m.moved, "{m:?}");
    assert!(
        (m.to - 0.75).abs() < (m.from - 0.75).abs() / 2.0,
        "Edge {} -> {}",
        m.from,
        m.to
    );
    assert!(r.score.score < r.start_score.score);
    assert!(
        r.changes
            .iter()
            .any(|c| c.op == "macro" && c.target == "macro1")
    );
    assert!(r.ops.iter().any(|op| op.to_string().contains("macro")));
    // The routes are the start's.
    let a: serde_json::Value = serde_json::from_str(&walk).unwrap();
    let b: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(a["routes"], b["routes"]);
    // A macro the performance moves before the last window ends: refused.
    let moving = s.write(
        "moving.perf.json",
        &SUB_PERF.replace(
            r#""bend":"#,
            r#""controls":[{"control":"macro1","time_s":1.5,"value":0.6}],"bend":"#,
        ),
    );
    let o = run(&[
        "phrase",
        "refine",
        &start,
        "--spec",
        &spec,
        "--perf",
        &moving,
        "--free",
        "osc1.level",
        "--macro",
        "1",
        "--budget",
        "4",
    ]);
    assert_eq!(o.code, 2, "{}", o.stdout);
    assert_eq!(json(&o)["error"], "macro_has_moves");
    let o = run(&[
        "phrase", "refine", &start, "--spec", &spec, "--macro", "Nope", "--budget", "4",
    ]);
    assert_eq!(o.code, 2, "{}", o.stdout);
    assert_eq!(json(&o)["error"], "bad_macro");
}

#[test]
fn refine_improves_the_reward_and_keeps_the_protect_window() {
    let s = Scratch::new("phrase_refine");
    let k = kit(&s);
    let spec = refine_spec(&s, &k);
    let out = s.path("refined.patch.json");
    let o = run(&[
        "phrase",
        "refine",
        &k.start,
        "--spec",
        &spec,
        "--free",
        "filter1,env2",
        "--protect",
        "env2.release",
        "--budget",
        "120",
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRefineOut = round_trip(&o);
    for w in &r.windows {
        eprintln!(
            "PHRASE: refine {} [{}] {} -> {} protect {:?} flags {:?}",
            w.name,
            w.role,
            dist(w.before),
            dist(w.after),
            w.protect,
            w.flags
        );
    }
    eprintln!(
        "PHRASE: refine objective {:.2} -> {:.2} in {} renders; changes {:?}; pinned {:?}",
        r.start_objective,
        r.objective,
        r.renders,
        r.changes
            .iter()
            .map(|c| format!("{} {:?} -> {:?}", c.target, c.from, c.to))
            .collect::<Vec<_>>(),
        r.free.pinned
    );
    // (d) the reward window gets closer and the protect window stays inside its bound.
    let (reward, protect) = (&r.windows[0], &r.windows[1]);
    assert!(
        reward.after.unwrap() < reward.before.unwrap() - 1.0,
        "{reward:?}"
    );
    assert_eq!(
        protect.protect.as_ref().unwrap().ok,
        Some(true),
        "{protect:?}"
    );
    // Lane JDG: it does not drown what plays with it there either (lane PHR's refine put 7.9 dB between the partials).
    assert!(!protect.flags.contains(&"drowns".to_owned()), "{protect:?}");
    let o = run(&[
        "phrase",
        "judge",
        &out,
        "--spec",
        &spec,
        "--reference",
        &k.start,
        "--full",
    ]);
    let j: PhraseJudgeOut = round_trip(&o);
    let drown = j.windows[1].detail.as_ref().unwrap().guards.drown_db;
    eprintln!(
        "PHRASE: refine low drown {drown:?} verdict {}",
        j.overall.verdict
    );
    assert!(drown.is_some_and(|d| d < 3.0), "{drown:?}");
    assert_eq!(j.overall.verdict, "ok");
    assert!(r.objective < r.start_objective);
    // The protected parameter never moved.
    assert!(
        r.free
            .pinned
            .iter()
            .any(|p| p.addr == "env2.release" && p.why == "protected")
    );
    assert!(r.changes.iter().all(|c| c.target != "env2.release"));
    assert!(std::path::Path::new(&out).is_file());
}

// ---------------------------------------------------------------------------------------------------------------
// Real-shaped material (lane JDG): what the first walk through REAPER found (lane DOG)
// ---------------------------------------------------------------------------------------------------------------

/// The round trip's bass line: E2 held and bent up a semitone and back, then G2 and A2.
const SUB_PERF: &str = r#"{"schema":"enth.perf/1","dur_s":5.0,
 "notes":[{"note":40,"vel":100,"on_s":0.0,"off_s":2.5},
          {"note":43,"vel":96,"on_s":2.7,"off_s":3.5},
          {"note":45,"vel":100,"on_s":3.7,"off_s":4.7}],
 "bend":[{"time_s":0.0,"cents":0},{"time_s":0.7,"cents":0},{"time_s":1.3,"cents":100},{"time_s":2.3,"cents":100},
         {"time_s":2.3,"cents":0}]}"#;

/// The round trip's bass (lane DOG's song): two saws 14 cents apart and a sine an octave under (`osc3`, the sub
/// layer), through a low-pass driven by `drive` dB, then `fx` (more voice effects, each with a leading comma);
/// macro1 opens the cutoff. `fine` moves both saws.
fn sub_bass(drive: f64, fine: f64, master_db: f64) -> String {
    sub_bass_fx(drive, fine, master_db, "")
}

fn sub_bass_fx(drive: f64, fine: f64, master_db: f64, fx: &str) -> String {
    format!(
        r#"{{"schema":1,"meta":{{"name":"sub bass"}},
 "voice":{{"amp_env":"env1"}},
 "master":{{"level":{master_db}}},
 "generators":[{{"id":"osc1","kind":"osc","params":{{"wave":"saw","fine":{a},"level":70}}}},
               {{"id":"osc2","kind":"osc","params":{{"wave":"saw","fine":{b},"level":70,"phase":90}}}},
               {{"id":"osc3","kind":"osc","params":{{"wave":"sine","semi":-12,"level":80}}}}],
 "voice_fx":[{{"id":"filter1","kind":"svf","params":{{"mode":"lp","cutoff":300,"resonance":20,"drive":{drive}}}}}{fx}],
 "modulators":[{{"id":"env1","kind":"adsr","params":{{"attack":3,"decay":400,"sustain":85,"release":150}}}}],
 "routes":[{{"src":"macro1","dst":"filter1.cutoff","depth":40}}],
 "macros":[{{"value":0.2,"name":"Edge"}}]}}"#,
        a = fine - 7.0,
        b = fine + 7.0
    )
}

/// What the track does after the instrument: a +3 dB gain stage, then a soft clipper `x (1 + k) / (1 + k |x|)` with
/// `k = 3` (a REAPER JS saturator's curve at 60 %).
fn saturate(x: f32) -> f32 {
    let x = f64::from(x) * math::pow(10.0, 3.0 / 20.0);
    let k = 3.0;
    (x * (1.0 + k) / (1.0 + k * x.abs())) as f32
}

/// The sub bass's song: its dry render, the track (the render through [`saturate`]) and the mix (the track with
/// the hiss bursts and a faint room noise).
struct SubKit {
    perf: String,
    dry: String,
    /// More edge at the same level, as the round trip's `edge` candidate is (lane GFD): 4 dB of drive takes 2.56 dB
    /// off the low end (30 to 120 Hz; the saturator before the low-pass compresses the three layers' sum), so the
    /// master goes up 2.5 dB, to -3.5 dB (the low end within 0.06 dB of the dry bass). It was -7 dB, a trim the wrong
    /// way: 3.56 dB under the dry bass, past the round trip's 1 dB level bound.
    edge: String,
    driven: String,
    detuned: String,
    /// The dry patch with a soft clipper after its filter: what the track's processing does, inside the patch (a
    /// sweep of its drive against the track put 3 dB closest: 0.45 against 0.50 at 6 dB, 0.72 at 0, 2.8 at 12).
    clipped: String,
    track: String,
    mix: String,
}

fn sub_kit(s: &Scratch) -> SubKit {
    let (l, r) = render(&sub_bass(0.0, 0.0, -6.0), SUB_PERF);
    let n = l.len().max((5.0 * SR_F) as usize);
    let hs = hiss(n);
    let at = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
    let (tl, tr): (Vec<f32>, Vec<f32>) = (0..n)
        .map(|i| (saturate(at(&l, i)), saturate(at(&r, i))))
        .unzip();
    let track = s.path("track.wav");
    write_wav(&track, &tl, &tr);
    let ml: Vec<f32> = (0..n).map(|i| tl[i] + hs[i] as f32).collect();
    let mr: Vec<f32> = (0..n).map(|i| tr[i] + 0.7 * hs[i] as f32).collect();
    let mix = s.path("mix.wav");
    write_wav(&mix, &ml, &mr);
    SubKit {
        perf: s.write("sub.perf.json", SUB_PERF),
        dry: s.write("dry.patch.json", &sub_bass(0.0, 0.0, -6.0)),
        edge: s.write("edge.patch.json", &sub_bass(4.0, 0.0, -3.5)),
        driven: s.write("driven.patch.json", &sub_bass(12.0, 0.0, -10.0)),
        detuned: s.write("detuned.patch.json", &sub_bass(0.0, 45.0, -6.0)),
        clipped: s.write(
            "clipped.patch.json",
            &sub_bass_fx(
                0.0,
                0.0,
                -10.0,
                r#",{"id":"dist1","kind":"dist","params":{"mode":"soft","drive":3}}"#,
            ),
        ),
        track,
        mix,
    }
}

/// A spec over the sub bass's held bend and its G2-A2 (the round trip's windows).
fn sub_spec(
    s: &Scratch,
    k: &SubKit,
    name: &str,
    target: &str,
    signal: &str,
    extra: &str,
) -> String {
    s.write(
        name,
        &format!(
            r#"{{"target":"{target}","target_signal":"{signal}","perf":"{}"{extra},
 "windows":[{{"name":"held-bend","start_s":1.0,"end_s":2.5}},{{"name":"g2-a2","start_s":2.7,"end_s":4.7}}]}}"#,
            k.perf
        ),
    )
}

fn rank_of(spec: &str, patches: &[&str]) -> PhraseRankOut {
    let mut args = vec!["phrase", "rank"];
    args.extend_from_slice(patches);
    args.extend_from_slice(&["--spec", spec, "--full"]);
    let o = run(&args);
    assert_eq!(o.code, 0, "{}", o.stdout);
    round_trip(&o)
}

/// A ranking as `PHRASE:` lines, for the test log.
fn rank_lines(tag: &str, r: &PhraseRankOut) -> String {
    let mut out = String::new();
    for x in &r.ranking {
        let _ = writeln!(
            out,
            "PHRASE: {tag} {} score {:.3} {} {:?}",
            x.patch.rsplit('/').next().unwrap_or(""),
            x.overall.score,
            x.overall.verdict,
            x.overall.flags
        );
        for w in x.windows.iter().flatten() {
            let d = w.detail.as_ref().unwrap();
            let fam = d.other.as_ref().and_then(|o| o.family.as_ref());
            let _ = writeln!(
                out,
                "PHRASE: {tag}   {} distance {} cells {} scored {} ambiguous {} family {:?} drown {:?} sub {:?} flags {:?}",
                w.name,
                dist(w.distance),
                d.cells,
                d.scored,
                d.ambiguous,
                fam.map(|f| (f.f0_hz, f.share, f.shared_partials)),
                d.guards.drown_db,
                d.guards.sub_octave,
                w.flags
            );
        }
    }
    for w in &r.windows {
        let _ = writeln!(
            out,
            "PHRASE: {tag} window {} evidence {:?} other {:?}",
            w.name, w.evidence, w.other_source
        );
    }
    out
}

/// Item 1: a target that went through a saturator after the instrument. The saturator makes the sub layer's sine
/// harmonic, a family an octave under the played notes whose partials include every played partial: before, nearly
/// every cell was left out as shared with "another source" (lane DOG: 844 of 880).
#[test]
fn a_saturated_track_is_scored_as_the_instrument() {
    let s = Scratch::new("phrase_saturated");
    let k = sub_kit(&s);
    let reference = format!(r#","reference":"{}""#, k.dry);
    for (tag, target, signal) in [("track", &k.track, "track"), ("mix", &k.mix, "mix")] {
        let spec = sub_spec(
            &s,
            &k,
            &format!("{tag}.phrase.json"),
            target,
            signal,
            &reference,
        );
        let r = rank_of(&spec, &[&k.dry, &k.edge, &k.driven, &k.clipped]);
        eprint!("{}", rank_lines(tag, &r));
        let dry = by_patch(&r, &k.dry);
        let clipped = by_patch(&r, &k.clipped);
        for (wi, w) in dry.windows.as_ref().unwrap().iter().enumerate() {
            let d = w.detail.as_ref().unwrap();
            // The played partials are this instrument's: scored, not left out as another source's.
            assert!(
                d.ambiguous * 20 <= d.cells,
                "{tag} {}: {} of {} cells ambiguous",
                w.name,
                d.ambiguous,
                d.cells
            );
            assert!(d.scored * 10 >= d.cells * 7, "{tag} {}: {d:?}", w.name);
            // The words say what the family is and that something after the instrument made it.
            let words = r.windows[wi].other_source.as_deref().unwrap_or("");
            assert!(
                words.contains("processing after the instrument may be present")
                    && words.contains("osc3"),
                "{tag} {}: {words}",
                w.name
            );
            // A soft clipper after the filter, what the track does after the instrument, is closer in every window.
            let dc = clipped.windows.as_ref().unwrap()[wi].distance.unwrap();
            assert!(dc < w.distance.unwrap(), "{tag} {}: {dc}", w.name);
        }
        assert_eq!(r.ranking[0].patch, k.clipped, "{tag}");
    }
    // Without a reference nothing says the instrument has a layer an octave under: the shared partials stay left out,
    // and the words say why and what would tell.
    let spec = sub_spec(&s, &k, "bare.phrase.json", &k.mix, "mix", "");
    let r = rank_of(&spec, &[&k.dry]);
    eprint!("{}", rank_lines("bare", &r));
    let words = r.windows[0].other_source.as_deref().unwrap_or("");
    assert!(
        words.contains("an octave under the played notes") && words.contains("reference"),
        "{words}"
    );
}

/// Item 2: with the focus above the sub layer's fundamental, a driven candidate's intermodulation puts the sub
/// layer's partials half-way between the played ones. Its tuning is the reference's, so its notes are too.
#[test]
fn a_driven_candidate_keeps_its_notes_in_a_narrow_focus() {
    let s = Scratch::new("phrase_narrow_notes");
    let k = sub_kit(&s);
    let spec = sub_spec(
        &s,
        &k,
        "narrow.phrase.json",
        &k.mix,
        "mix",
        &format!(
            r#","reference":"{}","focus":{{"kind":"partials","band":[160,4000]}}"#,
            k.dry
        ),
    );
    let r = rank_of(&spec, &[&k.dry, &k.edge, &k.driven, &k.detuned]);
    eprint!("{}", rank_lines("narrow", &r));
    for p in [&k.edge, &k.driven] {
        let x = by_patch(&r, p);
        assert!(
            !x.overall.flags.contains(&"notes_changed".to_owned()),
            "{p}: {x:?}"
        );
    }
    // The true positive stays: 45 cents up is caught.
    let det = by_patch(&r, &k.detuned);
    assert!(
        det.overall.flags.contains(&"notes_changed".to_owned()),
        "{det:?}"
    );
    assert_eq!(det.overall.verdict, "rejected");
}

/// The round trip's spec (lane DOG's windows and its 30 to 120 Hz low-end protect window, the dry bass as reference)
/// on the sub bass (lane GFD). Drive before the low-pass compresses the three layers' sum, so more edge takes level
/// off the low end; an `edge` candidate keeps that window only when its master makes up for it: the walk's (2 dB of
/// drive, master -6 to -4 dB) and the kit's (4 dB, -3.5 dB) do, the kit's old one (4 dB, -7 dB) did not.
#[test]
fn more_edge_keeps_the_low_end_only_at_the_same_level() {
    let s = Scratch::new("phrase_edge_level");
    let sk = sub_kit(&s);
    let spec = s.write(
        "walk.phrase.json",
        &format!(
            r#"{{"target":"{}","target_signal":"mix","perf":"{}","reference":"{}",
 "windows":[{{"name":"held-bend","start_s":1.0,"end_s":2.5}},{{"name":"g2-a2","start_s":2.7,"end_s":4.7}},
            {{"name":"low-end","start_s":1.0,"end_s":4.7,"role":"protect","focus":{{"kind":"band","band":[30,120]}}}}]}}"#,
            sk.mix, sk.perf, sk.dry
        ),
    );
    let low_end = |patch: &str| {
        let o = run(&["phrase", "judge", patch, "--spec", &spec]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let j: PhraseJudgeOut = round_trip(&o);
        let w = &j.windows[2];
        eprintln!(
            "PHRASE: edge {}: low-end level {:?} distance {:?}, {} {:?}",
            patch.rsplit('/').next().unwrap_or(""),
            w.level_db,
            w.distance,
            j.overall.verdict,
            j.overall.flags
        );
        (w.level_db.unwrap(), j.overall.verdict)
    };
    // Drive alone, the master as the dry bass's: 1.6 dB under at 2 dB of drive, 2.6 dB under at 4.
    let (l2, _) = low_end(&s.write("d2.patch.json", &sub_bass(2.0, 0.0, -6.0)));
    let (l4, _) = low_end(&s.write("d4.patch.json", &sub_bass(4.0, 0.0, -6.0)));
    assert!(l2 < -1.0 && l4 < l2, "{l2} {l4}");
    // The walk's candidate and the kit's keep the window; the old trim the wrong way broke it.
    for p in [
        s.write("walk-edge.patch.json", &sub_bass(2.0, 0.0, -4.0)),
        sk.edge.clone(),
    ] {
        let (l, verdict) = low_end(&p);
        assert!(l.abs() < 0.5 && verdict == "ok", "{p}: {l} {verdict}");
    }
    let (old, verdict) = low_end(&s.write("old-edge.patch.json", &sub_bass(4.0, 0.0, -7.0)));
    assert!(old < -3.0 && verdict == "rejected", "{old} {verdict}");
}

/// Lane MPE's pressure and timbre curves (`enth.perf/1`): the judge renders them, and a patch whose pitch a pressure
/// route moves is not taken to play the notes as written (its notes are read from its sound).
#[test]
fn pressure_and_timbre_reach_the_judge() {
    let s = Scratch::new("phrase_pressure");
    let k = sub_kit(&s);
    let perf = SUB_PERF
        .replace(
            r#"{"note":40,"vel":100,"on_s":0.0,"off_s":2.5}"#,
            r#"{"note":40,"vel":100,"on_s":0.0,"off_s":2.5,
              "pressure":[{"time_s":0.2,"value":0},{"time_s":1.5,"value":0.8}],
              "timbre":[{"time_s":0.0,"value":-0.5},{"time_s":2.0,"value":0.5}]}"#,
        )
        .replace(
            r#""bend":["#,
            r#""pressure":[{"time_s":2.7,"value":0.3}],"timbre":[{"time_s":3.0,"value":0.2}],"bend":["#,
        );
    let perf = s.write("expr.perf.json", &perf);
    let pressed = s.write(
        "pressed.patch.json",
        &sub_bass(0.0, 0.0, -6.0).replace(
            r#""routes":["#,
            r#""routes":[{"src":"pressure","dst":"osc1.fine","depth":20},"#,
        ),
    );
    let spec = s.write(
        "expr.phrase.json",
        &format!(
            r#"{{"target":"{}","target_signal":"track","perf":"{perf}","reference":"{}",
 "windows":[{{"name":"held-bend","start_s":1.0,"end_s":2.5}},{{"name":"g2-a2","start_s":2.7,"end_s":4.7}}]}}"#,
            k.track, k.dry
        ),
    );
    let r = rank_of(&spec, &[&k.dry, &k.clipped, &pressed]);
    eprint!("{}", rank_lines("expr", &r));
    for p in [&k.dry, &k.clipped] {
        let x = by_patch(&r, p);
        assert_eq!(x.overall.notes, "kept", "{p}: {x:?}");
        assert!(
            x.windows.iter().flatten().all(|w| w.distance.is_some()),
            "{x:?}"
        );
    }
    let x = by_patch(&r, &pressed);
    assert_eq!(x.overall.notes, "estimate", "{x:?}");
    assert!(
        x.overall
            .tuning_differs
            .iter()
            .any(|d| d.contains("pressure")),
        "{x:?}"
    );
}

/// Item 3: lane PHR's refine put 7.9 dB more energy between the partials of its protect window than the start does,
/// and passed. Measured against the reference's own render, that now drowns.
#[test]
fn protect_windows_catch_drowning() {
    let s = Scratch::new("phrase_protect_drowns");
    let k = kit(&s);
    let spec = refine_spec(&s, &k);
    // What lane PHR's refine wrote (its report): a resonant notch at 56 Hz, env2 without sustain.
    let refined = bass_patch(55.837_13, 83.853_325, "", -6.0, 0.0)
        .replace(r#""mode":"lp""#, r#""mode":"notch""#)
        .replace(
            r#""attack":2,"decay":400,"sustain":20"#,
            r#""attack":0,"decay":1894.6583,"sustain":0"#,
        );
    let refined = s.write("phr-refined.patch.json", &refined);
    let o = run(&[
        "phrase",
        "judge",
        &refined,
        "--spec",
        &spec,
        "--reference",
        &k.start,
        "--full",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let j: PhraseJudgeOut = round_trip(&o);
    let low = &j.windows[1];
    let drown = low.detail.as_ref().unwrap().guards.drown_db;
    eprintln!(
        "PHRASE: protect low distance {} level {:?} drown {drown:?} flags {:?}",
        dist(low.distance),
        low.level_db,
        low.flags
    );
    assert!(low.flags.contains(&"drowns".to_owned()), "{low:?}");
    assert_eq!(j.overall.verdict, "rejected");
}

/// Item 4: a singer whose partials land on the bass's (233 Hz against the bass's 3 x 78 Hz): the cells they share
/// are left out, and the window says how much of it that is.
#[test]
fn shared_partials_are_counted_per_window() {
    let s = Scratch::new("phrase_shared");
    let k = kit_with(&s, &[(0.3, 1.8, 233.0, 1.0), (2.05, 3.4, 196.0, 1.0)]);
    let spec = s.write("bass.phrase.json", &bass_spec(&k));
    let o = run(&["phrase", "judge", &k.saw, "--spec", &spec, "--full"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let j: PhraseJudgeOut = round_trip(&o);
    for w in &j.windows {
        let d = w.detail.as_ref().unwrap();
        eprintln!(
            "PHRASE: shared {} cells {} scored {} ambiguous {} other {:?}",
            w.name, d.cells, d.scored, d.ambiguous, w.other_source
        );
    }
    let scoop = &j.windows[0];
    let d = scoop.detail.as_ref().unwrap();
    assert!(d.ambiguous > 0, "{d:?}");
    let words = scoop.other_source.as_deref().unwrap_or("");
    assert!(words.contains("left out") && words.contains('%'), "{words}");
}

/// Item 5: refine may move the base of a parameter a macro drives, only when asked, with the route kept.
#[test]
fn refine_moves_a_macro_driven_base_only_when_asked() {
    let s = Scratch::new("phrase_macro_base");
    let k = kit(&s);
    let spec = refine_spec(&s, &k);
    let with_macro = bass_patch(150.0, 5.0, "", -6.0, 0.0).replace(
        r#""routes":["#,
        r#""routes":[{"src":"macro1","dst":"filter1.cutoff","depth":30},"#,
    );
    let start = s.write("macro.patch.json", &with_macro);
    let out = s.path("moved.patch.json");
    let o = run(&[
        "phrase",
        "refine",
        &start,
        "--spec",
        &spec,
        "--free",
        "filter1",
        "--macro-base",
        "filter1.cutoff",
        "--budget",
        "40",
        "--out",
        &out,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRefineOut = round_trip(&o);
    assert!(
        r.free.free.addrs.contains(&"filter1.cutoff".to_owned()),
        "{:?}",
        r.free
    );
    assert!(r.free.pinned.iter().all(|p| p.addr != "filter1.cutoff"));
    // The route is kept.
    let written = std::fs::read_to_string(&out).unwrap();
    assert!(
        written.contains(r#""src": "macro1""#) && written.contains(r#""dst": "filter1.cutoff""#),
        "{written}"
    );
    // What it did to the macro's sweep.
    let mb = &r.free.macro_base;
    eprintln!("PHRASE: macro_base {mb:?}");
    assert_eq!(mb.len(), 1, "{mb:?}");
    assert_eq!(mb[0].addr, "filter1.cutoff");
    assert_eq!(mb[0].sweeps.len(), 1, "{mb:?}");
    assert_eq!(mb[0].sweeps[0].played, [0.0, 0.0]);
    assert!(
        mb[0].moved && mb[0].sweeps[0].words.contains("now sweeps"),
        "{mb:?}"
    );
    assert!(r.changes.iter().any(|c| c.target == "filter1.cutoff"));
    // Asked for something no macro drives, or protected too: an error that says so.
    for extra in [
        vec!["--macro-base", "filter1.resonance"],
        vec![
            "--macro-base",
            "filter1.cutoff",
            "--protect",
            "filter1.cutoff",
        ],
    ] {
        let mut args = vec!["phrase", "refine", &start, "--spec", &spec, "--budget", "4"];
        args.extend(extra);
        err(&s, &args, 2, "bad_macro_base");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The spec as a fixture, and the errors
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn the_spec_fixture_round_trips() {
    let path = format!("{}/tests/data/phrase-spec.json", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    let spec: PhraseSpecFile = serde_json::from_str(&text).unwrap();
    assert_eq!(spec.schema.as_deref(), Some("enth.phrase-spec/1"));
    assert_eq!(spec.windows.len(), 3);
    let again: PhraseSpecFile =
        serde_json::from_value(serde_json::to_value(&spec).unwrap()).unwrap();
    assert_eq!(again, spec);
}

fn err(s: &Scratch, args: &[&str], exit: i32, code: &str) -> String {
    let o = run(args);
    let e: ErrorOut = round_trip(&o);
    assert_eq!(
        (o.code, e.exit, e.error.as_str()),
        (exit, exit, code),
        "{args:?}: {}",
        o.stdout
    );
    assert_ne!(e.hint, "", "{args:?}");
    record(s, &o, false)
}

#[test]
fn errors_say_what_to_do() {
    let s = Scratch::new("phrase_errors");
    let p = s.new_patch("init", "p.patch.json");
    let wav = s.path("t.wav");
    write_wav(&wav, &vec![0.1; 48_000], &vec![0.1; 48_000]);
    let perf_file = s.write(
        "p.perf.json",
        r#"{"schema":"enth.perf/1","dur_s":1.0,"notes":[{"note":45,"on_s":0,"off_s":0.8}]}"#,
    );
    let no_perf = format!(r#"{{"target":"{wav}","windows":[{{"start_s":0,"end_s":0.5}}]}}"#);
    let protect = format!(
        r#"{{"target":"{wav}","perf":"{perf_file}","windows":[{{"start_s":0,"end_s":0.5,"role":"protect"}}]}}"#
    );
    let late = format!(
        r#"{{"target":"{wav}","target_offset_s":0.8,"perf":"{perf_file}","windows":[{{"start_s":0,"end_s":0.5}}]}}"#
    );
    let bad_role = format!(
        r#"{{"target":"{wav}","perf":"{perf_file}","windows":[{{"start_s":0,"end_s":0.5,"role":"keep"}}]}}"#
    );
    s.settings().bind(|| {
        assert_snapshot!(
            "err_phrase_perf_required",
            err(
                &s,
                &["phrase", "judge", &p, "--spec", &no_perf],
                2,
                "perf_required"
            )
        );
        assert_snapshot!(
            "err_phrase_reference_required",
            err(
                &s,
                &["phrase", "judge", &p, "--spec", &protect],
                2,
                "reference_required"
            )
        );
        assert_snapshot!(
            "err_phrase_past_the_end",
            err(
                &s,
                &["phrase", "judge", &p, "--spec", &late],
                3,
                "past_the_end"
            )
        );
        assert_snapshot!(
            "err_phrase_bad_spec",
            err(
                &s,
                &["phrase", "judge", &p, "--spec", &bad_role],
                2,
                "bad_spec"
            )
        );
    });
    // Not JSON at all.
    let o = run(&["phrase", "rank", &p, "--spec", "{nope"]);
    assert_eq!(json(&o)["error"], "bad_spec");
}

// ---------------------------------------------------------------------------------------------------------------
// Where the pitch comes from (lane JDT): voice effects that ring at a pitch, partials that are not harmonics
// ---------------------------------------------------------------------------------------------------------------

/// A2, D3 and G2: far from middle C, where a key tracking under 100 % moves a note most.
const PLUCK_PERF: &str = r#"{"schema":"enth.perf/1","dur_s":3.6,
 "notes":[{"note":45,"vel":100,"on_s":0.0,"off_s":1.0},
          {"note":50,"vel":100,"on_s":1.2,"off_s":2.2},
          {"note":43,"vel":100,"on_s":2.4,"off_s":3.4}]}"#;

/// White noise into the voice effect `fx` (one JSON object): the voice has no pitched generator, its pitch is the
/// effect's.
fn excited(fx: &str) -> String {
    format!(
        r#"{{"schema":1,"meta":{{"name":"excited"}},
 "voice":{{"amp_env":"env1"}},
 "master":{{"level":-6}},
 "generators":[{{"id":"noise1","kind":"noise","params":{{"color":"white","level":80}}}}],
 "voice_fx":[{fx}],
 "modulators":[{{"id":"env1","kind":"adsr","params":{{"attack":1,"decay":300,"sustain":100,"release":200}}}}]}}"#
    )
}

/// `kind` with `params` (the inside of its params object) as a voice effect `{kind}1`.
fn fx(kind: &str, params: &str) -> String {
    format!(r#"{{"id":"{kind}1","kind":"{kind}","params":{{{params}}}}}"#)
}

/// A free-free bar's first four modes (1, 2.756, 5.404, 8.933), the other twelve off.
const BAR: &str = r#""r2":2.756,"r3":5.404,"r4":8.933,"l5":-60,"l6":-60,"l7":-60,"l8":-60,"l9":-60,"l10":-60,
 "l11":-60,"l12":-60,"l13":-60,"l14":-60,"l15":-60,"l16":-60"#;

/// The instrument `patch` rendered over [`PLUCK_PERF`] as the target (`{tag}.wav`), the performance, and a spec over
/// two windows with `extra` (a leading comma) in it.
fn excited_spec(s: &Scratch, tag: &str, patch: &str, extra: &str) -> (String, String) {
    let (l, r) = render(patch, PLUCK_PERF);
    let track = s.path(&format!("{tag}.wav"));
    write_wav(&track, &l, &r);
    let perf = s.write("pluck.perf.json", PLUCK_PERF);
    let spec = format!(
        r#"{{"target":"{track}","target_signal":"track","perf":"{perf}"{extra},
 "windows":[{{"name":"a2-d3","start_s":0.0,"end_s":2.2}},{{"name":"g2","start_s":2.4,"end_s":3.4}}]}}"#
    );
    (spec, perf)
}

fn has_flag(x: &enth_cli::schema::PhraseRankedOut, flag: &str) -> bool {
    x.overall.flags.iter().any(|f| f == flag)
}

/// Noise plucks a `string`: the voice is pitched by the string. Its `semi` and `keytrack` decide the notes (before
/// lane JDT a candidate a semitone up was "kept", as no generator's `semi` or `fine` had moved), with the size.
#[test]
fn a_string_plucked_by_noise_keeps_its_notes_from_the_string() {
    let s = Scratch::new("phrase_string_notes");
    let reference = excited(&fx("string", ""));
    let refp = s.write("string.patch.json", &reference);
    let (spec, _) = excited_spec(
        &s,
        "string",
        &reference,
        &format!(r#","reference":"{refp}""#),
    );
    let spec = s.write("string.phrase.json", &spec);
    let damped = s.write(
        "damped.patch.json",
        &excited(&fx("string", r#""damping":60"#)),
    );
    let up = s.write("up.patch.json", &excited(&fx("string", r#""semi":1"#)));
    let half = s.write(
        "half.patch.json",
        &excited(&fx("string", r#""keytrack":50"#)),
    );
    let r = rank_of(&spec, &[&refp, &damped, &up, &half]);
    eprint!("{}", rank_lines("string", &r));
    for x in &r.ranking {
        eprintln!(
            "PHRASE: string {} notes {} differs {:?}",
            x.patch.rsplit('/').next().unwrap_or(""),
            x.overall.notes,
            x.overall.tuning_differs
        );
    }
    for p in [&refp, &damped] {
        let x = by_patch(&r, p);
        assert_eq!(x.overall.notes, "kept", "{p}: {x:?}");
        assert!(!has_flag(x, "notes_changed"), "{p}: {x:?}");
    }
    let x = by_patch(&r, &up);
    // Lane FXJ (rv3 F1): its own tuning sizes the move, +100 cents, so that decides (it was `estimate`).
    assert_eq!(x.overall.notes, "exact", "{x:?}");
    assert_eq!(x.overall.notes_cents, Some(100.0), "{x:?}");
    assert_eq!(
        x.overall.tuning_differs,
        ["string1.semi 0 -> 1 (+100 cents)"]
    );
    assert!(has_flag(x, "notes_changed"), "{x:?}");
    assert_eq!(x.overall.verdict, "rejected");
    let x = by_patch(&r, &half);
    assert_eq!(
        x.overall.tuning_differs,
        ["string1.keytrack 100 -> 50 (-600 cents per octave from middle C)"]
    );
    assert!(has_flag(x, "notes_changed"), "{x:?}");
    assert_eq!(x.overall.verdict, "rejected");
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("is pitched by its voice effects: string1")),
        "{:?}",
        r.notes
    );
    // Without a reference: a string on the note plays the notes as written; one a semitone up does not, and says so.
    let (bare, _) = excited_spec(&s, "string", &reference, "");
    let bare = s.write("bare.phrase.json", &bare);
    let r = rank_of(&bare, &[&refp, &up]);
    eprint!("{}", rank_lines("string-bare", &r));
    let x = by_patch(&r, &refp);
    assert_eq!(x.overall.notes, "kept", "{x:?}");
    let x = by_patch(&r, &up);
    eprintln!(
        "PHRASE: string-bare up differs {:?}",
        x.overall.tuning_differs
    );
    assert_eq!(x.overall.notes, "exact", "{x:?}");
    assert_eq!(x.overall.notes_cents, Some(100.0), "{x:?}");
    assert!(
        x.overall.tuning_differs[0].contains("string1 plays 100 cents from the note"),
        "{x:?}"
    );
    // A refine keeps the string's tuning unless named.
    let o = run(&[
        "phrase", "refine", &refp, "--spec", &spec, "--free", "string1", "--budget", "4",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let rf: PhraseRefineOut = round_trip(&o);
    for addr in ["string1.semi", "string1.keytrack"] {
        let why = rf.free.pinned.iter().find(|p| p.addr == addr);
        assert_eq!(
            why.map(|p| p.why.as_str()),
            Some("tuning"),
            "{addr}: {:?}",
            rf.free
        );
    }
}

/// Noise through a `comb`: the comb's `semi` moves the notes.
#[test]
fn a_comb_rings_noise_at_its_pitch() {
    let s = Scratch::new("phrase_comb_notes");
    let reference = excited(&fx("comb", r#""feedback":95"#));
    let refp = s.write("comb.patch.json", &reference);
    let (spec, _) = excited_spec(&s, "comb", &reference, &format!(r#","reference":"{refp}""#));
    let spec = s.write("comb.phrase.json", &spec);
    let up = s.write(
        "up.patch.json",
        &excited(&fx("comb", r#""feedback":95,"semi":2"#)),
    );
    let r = rank_of(&spec, &[&refp, &up]);
    eprint!("{}", rank_lines("comb", &r));
    let x = by_patch(&r, &refp);
    assert_eq!(x.overall.notes, "kept", "{x:?}");
    let x = by_patch(&r, &up);
    eprintln!("PHRASE: comb up differs {:?}", x.overall.tuning_differs);
    assert_eq!(x.overall.tuning_differs, ["comb1.semi 0 -> 2 (+200 cents)"]);
    // Lane FXJ: one size for its one layer, so it decides.
    assert_eq!(
        (x.overall.notes.as_str(), x.overall.notes_cents),
        ("exact", Some(200.0))
    );
    assert!(has_flag(x, "notes_changed"), "{x:?}");
    assert_eq!(x.overall.verdict, "rejected");
}

/// One window of a judgement, in numbers, for the test log.
fn window_line(tag: &str, w: &enth_cli::schema::PhraseWindowOut) -> String {
    let d = w.detail.as_ref().unwrap();
    let e = d.evidence.as_ref();
    format!(
        "PHRASE: {tag} {} distance {} cells {} scored {} masked {} fft {} on_share {:?} coverage {:?} supported {:?} contrast {:?} grade {:?} model {:?}",
        w.name,
        dist(w.distance),
        d.cells,
        d.scored,
        d.masked,
        d.focus.fft,
        e.map(|e| e.on_share),
        e.map(|e| e.coverage),
        e.map(|e| e.supported),
        e.map(|e| e.contrast_db),
        e.map(|e| e.grade.clone()),
        d.focus.model
    )
}

fn judge_full(patch: &str, spec: &str, reference: Option<&str>) -> PhraseJudgeOut {
    let mut args = vec!["phrase", "judge", patch, "--spec", spec, "--full"];
    if let Some(r) = reference {
        args.extend_from_slice(&["--reference", r]);
    }
    let o = run(&args);
    assert_eq!(o.code, 0, "{}", o.stdout);
    round_trip(&o)
}

/// A `modal` bell (a free-free bar's modes, struck by noise) and a stiff `string`: with the instrument as the
/// reference, the bands sit on its partials (the ratio list; the stiff-string law), and the target's energy is
/// found on them; on the harmonics most of it is between the bands.
#[test]
fn a_bell_and_a_stiff_string_are_heard_on_their_own_partials() {
    let s = Scratch::new("phrase_partials_model");
    for (tag, instrument, model) in [
        (
            "bell",
            excited(&fx("modal", BAR)),
            "modal1 ratios 1, 2.756, 5.404, 8.933",
        ),
        (
            "stiff",
            excited(&fx("string", r#""stiffness":80"#)),
            "string1 stiff string, B 0.002048, partials 1 to 8 by the law",
        ),
    ] {
        let p = s.write(&format!("{tag}.patch.json"), &instrument);
        let (spec, _) = excited_spec(&s, tag, &instrument, "");
        let spec = s.write(&format!("{tag}.phrase.json"), &spec);
        let placed = judge_full(&p, &spec, Some(&p));
        let harmonic = judge_full(&p, &spec, None);
        for (w, h) in placed.windows.iter().zip(&harmonic.windows) {
            eprintln!("{}", window_line(&format!("{tag}-model"), w));
            eprintln!("{}", window_line(&format!("{tag}-harmonic"), h));
            let (dw, dh) = (w.detail.as_ref().unwrap(), h.detail.as_ref().unwrap());
            assert_eq!(dw.focus.model.as_deref(), Some(model), "{tag} {}", w.name);
            assert_eq!(dh.focus.model, None);
            let (ew, eh) = (dw.evidence.as_ref().unwrap(), dh.evidence.as_ref().unwrap());
            // On its own partials the target's partials stand over the energy between them: strong evidence. On the
            // harmonics most bands hold none of its partials. The share of the window's energy on the bands moves
            // less: the fundamental, the strongest partial, is the first harmonic, and a pluck's onset falls in
            // frames before its note sounds (lane JDT measured 0.77 against 0.72 for the stiff string; 99.7 % of a
            // held A2's energy lies within 30 cents of the law's partials 1 to 8).
            assert!(
                ew.supported >= 0.8 && ew.grade == "strong",
                "{tag} {}: {ew:?}",
                w.name
            );
            assert!(
                ew.supported >= eh.supported + 0.4,
                "{tag} {}: {ew:?} {eh:?}",
                w.name
            );
            assert!(
                ew.on_share >= eh.on_share,
                "{tag} {}: {ew:?} {eh:?}",
                w.name
            );
            // The instrument against its own render: no distance.
            assert!(
                w.distance.is_some_and(|d| d < 0.01),
                "{tag} {}: {w:?}",
                w.name
            );
        }
        assert!(
            placed
                .notes
                .iter()
                .any(|n| n.contains("follows its partials")),
            "{:?}",
            placed.notes
        );
        assert!(
            harmonic
                .notes
                .iter()
                .any(|n| n.contains("is not harmonic") && n.contains("--reference")),
            "{:?}",
            harmonic.notes
        );
    }
    // A bell a semitone up is rejected for its notes, with the size; one whose second mode moved keeps its notes and
    // is told that the bands stay on the reference's partials.
    let bell = s.path("bell.patch.json");
    let spec = s.path("bell.phrase.json");
    let up = s.write(
        "bell-up.patch.json",
        &excited(&fx("modal", &format!(r#"{BAR},"semi":1"#))),
    );
    let moved = s.write(
        "bell-moved.patch.json",
        &excited(&fx("modal", &BAR.replace("2.756", "3.2"))),
    );
    let j = judge_full(&up, &spec, Some(&bell));
    eprintln!(
        "PHRASE: bell-up score {:.3} {} {:?} differs {:?}",
        j.overall.score, j.overall.verdict, j.overall.flags, j.overall.tuning_differs
    );
    assert_eq!(
        j.overall.tuning_differs,
        ["modal1.semi 0 -> 1 (+100 cents)"]
    );
    assert_eq!(
        (j.overall.notes.as_str(), j.overall.notes_cents),
        ("exact", Some(100.0))
    );
    assert_eq!(j.overall.verdict, "rejected");
    // The ear zoom follows the model too.
    let zoom = s.path("zoom");
    let o = run(&[
        "phrase",
        "judge",
        &bell,
        "--spec",
        &spec,
        "--reference",
        &bell,
        "--listen",
        &zoom,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let j: PhraseJudgeOut = round_trip(&o);
    for w in &j.windows {
        let l = w.listen.as_ref().unwrap();
        assert!(l.files.len() >= 3, "{l:?}");
    }
    let j = judge_full(&moved, &spec, Some(&bell));
    for w in &j.windows {
        eprintln!("{}", window_line("bell-moved", w));
    }
    assert_eq!(j.overall.notes, "kept", "{:?}", j.overall);
    assert!(
        j.notes
            .iter()
            .any(|n| n.contains("moves partials the focus follows")
                && n.contains("modal1.r2 2.756 -> 3.2")),
        "{:?}",
        j.notes
    );
    assert!(
        j.windows
            .iter()
            .all(|w| w.distance.is_some_and(|d| d > 1.0)),
        "{:?}",
        j.windows
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Penalty against constraints (lane GFT; ignored, prints the A/B of rule 14)
// ---------------------------------------------------------------------------------------------------------------

/// One refine run's result for the A/B.
struct AbRun {
    reward: f64,
    objective: f64,
    rejected: bool,
    flags: Vec<String>,
    /// `(renders, best)` per batch (`--full`): the penalised objective, or the constrained rank.
    trace: Vec<(usize, f64)>,
}

fn ab_run(args: &[&str], bounds: &str, seed: u64, budget: usize) -> AbRun {
    let (seed, budget) = (seed.to_string(), budget.to_string());
    let mut all = vec!["phrase", "refine"];
    all.extend_from_slice(args);
    all.extend_from_slice(&[
        "--bounds",
        bounds,
        "--seed",
        &seed,
        "--budget",
        &budget,
        "--full",
        "--workers",
        "4",
    ]);
    let o = run(&all);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r: PhraseRefineOut = serde_json::from_str(&o.stdout).unwrap();
    AbRun {
        reward: r.score.reward.unwrap_or(0.0),
        objective: r.objective,
        rejected: r.score.verdict == "rejected",
        flags: r.score.flags.clone(),
        trace: r.trace.steps.iter().map(|s| (s.renders, s.best)).collect(),
    }
}

/// The renders a run's trace needed to get at or under `goal` (None: never).
fn renders_to(trace: &[(usize, f64)], goal: f64) -> Option<usize> {
    trace
        .iter()
        .find(|(_, b)| *b <= goal + 1e-9 * goal.abs().max(1.0))
        .map(|(r, _)| *r)
}

/// Rule 14's A/B for `--bounds` (lane GFT): paired runs (same start, spec, seed and budget) with the guards as a
/// penalty and as constraints, on PHR's kit (the scoop and its protect window, from the start and from a patch that
/// drowns; the three partial windows against the start as reference, from the patch that drowns with its noise free
/// and from the +45 cent patch with its tuning free), JDG's sub-bass kit with the round trip's spec (held-bend,
/// g2-a2, the low-end protect window, the dry bass as reference; from the kit's `edge` candidate, more drive at the
/// same level as the walk's, and from the trimmed one it had until lane GFD, which breaks the low end; each once
/// with the saws' tuning free too), seeds 1 to 5, budgets 60, 120 and 200. `GFT_AB` appends the per-run lines to a
/// file, `GFT_AB_CASES` (comma-separated prefixes) picks cases.
#[test]
#[ignore = "lane GFT's A/B: several minutes; run with --ignored --nocapture"]
fn refine_bounds_ab() {
    let s = Scratch::new("phrase_refine_ab");
    let k = kit(&s);
    let phr_spec = refine_spec(&s, &k);
    let sk = sub_kit(&s);
    let walk_spec = s.write(
        "walk.phrase.json",
        &format!(
            r#"{{"target":"{}","target_signal":"mix","perf":"{}","reference":"{}",
 "windows":[{{"name":"held-bend","start_s":1.0,"end_s":2.5}},{{"name":"g2-a2","start_s":2.7,"end_s":4.7}},
            {{"name":"low-end","start_s":1.0,"end_s":4.7,"role":"protect","focus":{{"kind":"band","band":[30,120]}}}}]}}"#,
            sk.mix, sk.perf, sk.dry
        ),
    );
    let partial_spec = s.write("bass.phrase.json", &bass_spec(&k));
    // The kit's `edge` until lane GFD: its master trimmed the wrong way, so its low end sits 3.56 dB under the dry
    // bass and the start breaks the protect window's level bound (GFT's "from edge" rows; kept as an infeasible start).
    let trimmed = s.write("edge-trimmed.patch.json", &sub_bass(4.0, 0.0, -7.0));
    let cases: Vec<(&str, Vec<&str>)> = vec![
        (
            "PHR scoop, from the start",
            vec![
                &k.start,
                "--spec",
                &phr_spec,
                "--free",
                "filter1,env2",
                "--protect",
                "env2.release",
            ],
        ),
        (
            "PHR scoop, from a patch that drowns",
            vec![
                &k.drowns,
                "--spec",
                &phr_spec,
                "--free",
                "filter1,env2,noise1.level",
            ],
        ),
        (
            "PHR partials, from a patch that drowns",
            vec![
                &k.drowns,
                "--spec",
                &partial_spec,
                "--free",
                "filter1,noise1.level",
            ],
        ),
        (
            "PHR partials, from a +45 cent patch, tuning free",
            vec![
                &k.notes,
                "--spec",
                &partial_spec,
                "--free",
                "filter1,osc1.fine",
            ],
        ),
        (
            "walk spec, from edge",
            vec![
                &sk.edge,
                "--spec",
                &walk_spec,
                "--free",
                "filter1,osc1.level,osc2.level",
            ],
        ),
        (
            "walk spec, from edge, tuning free",
            vec![
                &sk.edge,
                "--spec",
                &walk_spec,
                "--free",
                "filter1,osc1.level,osc2.level,osc1.fine,osc2.fine",
            ],
        ),
        (
            "walk spec, from a trimmed edge",
            vec![
                &trimmed,
                "--spec",
                &walk_spec,
                "--free",
                "filter1,osc1.level,osc2.level",
            ],
        ),
        (
            "walk spec, from a trimmed edge, tuning free",
            vec![
                &trimmed,
                "--spec",
                &walk_spec,
                "--free",
                "filter1,osc1.level,osc2.level,osc1.fine,osc2.fine",
            ],
        ),
    ];
    let file = std::env::var("GFT_AB").ok();
    let log = |line: &str| {
        println!("{line}");
        if let Some(path) = &file {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .unwrap();
            writeln!(f, "{line}").unwrap();
        }
    };
    log(
        "| case | budget | reward, penalty: median (each seed) | reward, constraints | rejected, penalty | rejected, constraints | constraints' renders to reach penalty's result | penalty's renders to reach constraints' |",
    );
    log("|---|---|---|---|---|---|---|---|");
    let pick = std::env::var("GFT_AB_CASES").unwrap_or_default();
    for (name, args) in &cases {
        if !pick.is_empty() && !pick.split(',').any(|p| name.starts_with(p)) {
            continue;
        }
        for budget in [60usize, 120, 200] {
            let (mut rp, mut rc) = (Vec::new(), Vec::new());
            let (mut jp, mut jc) = (0, 0);
            let (mut reach_c, mut reach_p) = (Vec::new(), Vec::new());
            for seed in 1..=5u64 {
                let p = ab_run(args, "penalty", seed, budget);
                let c = ab_run(args, "constraints", seed, budget);
                log(&format!(
                    "RUN {name} budget {budget} seed {seed}: penalty reward {:.4} objective {:.4} {:?} | constraints reward {:.4} objective {:.4} {:?}",
                    p.reward, p.objective, p.flags, c.reward, c.objective, c.flags
                ));
                rp.push(p.reward);
                rc.push(c.reward);
                jp += usize::from(p.rejected);
                jc += usize::from(c.rejected);
                // Each mode's trace is in its own ranking: a feasible constrained rank is the reward, which within
                // every bound is the penalised objective too.
                reach_c.push(if p.rejected {
                    "n/a".to_owned()
                } else {
                    renders_to(&c.trace, p.objective).map_or("never".to_owned(), |r| r.to_string())
                });
                reach_p.push(if c.rejected {
                    "n/a".to_owned()
                } else {
                    renders_to(&p.trace, c.objective).map_or("never".to_owned(), |r| r.to_string())
                });
            }
            let med = |v: &[f64]| {
                let mut w = v.to_vec();
                w.sort_by(f64::total_cmp);
                w[w.len() / 2]
            };
            let each = |v: &[f64]| {
                v.iter()
                    .map(|x| format!("{x:.3}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            log(&format!(
                "| {name} | {budget} | {:.4} ({}) | {:.4} ({}) | {jp}/5 | {jc}/5 | {} | {} |",
                med(&rp),
                each(&rp),
                med(&rc),
                each(&rc),
                reach_c.join(" "),
                reach_p.join(" ")
            ));
        }
    }
}

/// Lane FIX (2026-12-15): a refine the `--max-seconds` cap stopped says how to repeat it (`--budget N` in place of the
/// cap), and that repeats it.
#[test]
fn a_capped_refine_says_how_to_repeat_it() {
    let s = Scratch::new("phrase_refine_capped");
    let k = kit(&s);
    let spec = refine_spec(&s, &k);
    let base = [
        "phrase",
        "refine",
        &k.start,
        "--spec",
        &spec,
        "--free",
        "filter1.cutoff,filter1.resonance",
        "--budget",
        "200",
    ];
    let mut capped = base.to_vec();
    capped.extend(["--max-seconds", "0.000001"]);
    let o = run(&capped);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let a: PhraseRefineOut = round_trip(&o);
    let repeat = format!("--budget {} in place of --max-seconds", a.renders);
    assert!(a.notes.iter().any(|n| n.contains(&repeat)), "{:?}", a.notes);
    assert!(a.hint.contains(&repeat), "{}", a.hint);
    let n = a.renders.to_string();
    let mut again = base.to_vec();
    *again.last_mut().unwrap() = &n;
    let b: PhraseRefineOut = round_trip(&run(&again));
    assert_eq!(b.renders, a.renders);
    assert_eq!(
        serde_json::to_value(&b.ops).unwrap(),
        serde_json::to_value(&a.ops).unwrap()
    );
    assert_eq!(b.objective, a.objective);
}

/// The review of lane UIC's decoder fix: `--offset` has no upper bound and raises the decode cap with it; a huge one
/// reads the whole target (the cap saturates, nothing is reserved from it) and fails cleanly: past the target's end.
#[test]
fn a_huge_offset_fails_with_past_the_end_not_a_crash() {
    let s = Scratch::new("phrase_huge_offset");
    let k = kit(&s);
    let spec = s.write("bass.phrase.json", &bass_spec(&k));
    for offset in ["1e300", "1e18"] {
        let o = run(&[
            "phrase", "judge", &k.saw, "--spec", &spec, "--offset", offset,
        ]);
        assert_eq!(o.code, 3, "{offset}: {}", o.stdout);
        let e: ErrorOut = round_trip(&o);
        assert_eq!(e.error, "past_the_end", "{offset}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Lane FXJ: verdicts the judging review (rv3) found wrong, each reproduced before its fix
// ---------------------------------------------------------------------------------------------------------------

/// One saw (or the generators `gens`, a JSON list's inside) through a low-pass at 2.5 kHz on [`SUB_PERF`]'s notes;
/// `routes` and `macros` are the insides of those arrays, `voice` more fields of the voice (each with a leading
/// comma). `env2` (attack 0, sustain 100 %) is there to be routed.
fn saw_with(gens: &str, routes: &str, macros: &str, voice: &str) -> String {
    format!(
        r#"{{"schema":1,"meta":{{"name":"saw"}},
 "voice":{{"amp_env":"env1"{voice}}},
 "master":{{"level":-6}},
 "generators":[{gens}],
 "voice_fx":[{{"id":"filter1","kind":"svf","params":{{"mode":"lp","cutoff":2500,"resonance":10}}}}],
 "modulators":[{{"id":"env1","kind":"adsr","params":{{"attack":3,"decay":400,"sustain":85,"release":150}}}},
               {{"id":"env2","kind":"adsr","params":{{"attack":0,"decay":10,"sustain":100,"release":10}}}},
               {{"id":"lfo1","kind":"lfo","params":{{"rate":5}}}}],
 "routes":[{routes}]{}}}"#,
        if macros.is_empty() {
            String::new()
        } else {
            format!(r#","macros":[{macros}]"#)
        }
    )
}

/// A saw oscillator `id` at `semi` and `level`.
fn saw_osc(id: &str, semi: f64, level: f64) -> String {
    format!(
        r#"{{"id":"{id}","kind":"osc","params":{{"wave":"saw","semi":{semi},"level":{level}}}}}"#
    )
}

/// One saw on the note.
fn one_saw(semi: f64) -> String {
    saw_with(&saw_osc("osc1", semi, 80.0), "", "", "")
}

/// The one-saw instrument over [`SUB_PERF`] as the target (a track), its patch, and a spec over the round trip's two
/// windows without a reference (`bare`).
struct SawKit {
    reference: String,
    bare: String,
}

fn saw_kit(s: &Scratch) -> SawKit {
    let reference = one_saw(0.0);
    let (l, r) = render(&reference, SUB_PERF);
    let track = s.path("saw.wav");
    write_wav(&track, &l, &r);
    let perf = s.write("sub.perf.json", SUB_PERF);
    let bare = s.write(
        "saw.phrase.json",
        &format!(
            r#"{{"target":"{track}","target_signal":"track","perf":"{perf}",
 "windows":[{{"name":"held-bend","start_s":1.0,"end_s":2.5}},{{"name":"g2-a2","start_s":2.7,"end_s":4.7}}]}}"#
        ),
    );
    SawKit {
        reference: s.write("saw.patch.json", &reference),
        bare,
    }
}

/// A judgement in one line, for the test log.
fn verdict_line(tag: &str, o: &enth_cli::schema::PhraseScoreOut, pitch: &[Option<f64>]) -> String {
    format!(
        "PHRASE: {tag}: {} {:?} notes {} differs {:?} score {:.3} guard {:.3} pitch {pitch:?}",
        o.verdict, o.flags, o.notes, o.tuning_differs, o.score, o.guard_penalty
    )
}

/// F1 (rv3): a candidate transposed up a whole octave is not rejected as "notes changed" under `notes: estimate`,
/// though the tuning table knows the exact +1200 cents. With the one-saw reference and without one.
#[test]
fn an_octave_up_changes_the_notes() {
    let s = Scratch::new("phrase_octave_up");
    let k = saw_kit(&s);
    let up = s.write("up.patch.json", &one_saw(12.0));
    for (tag, reference) in [("reference", Some(k.reference.as_str())), ("bare", None)] {
        let j = judge_full(&up, &k.bare, reference);
        let pitch: Vec<Option<f64>> = j
            .windows
            .iter()
            .map(|w| w.detail.as_ref().and_then(|d| d.guards.pitch_offset_cents))
            .collect();
        eprintln!(
            "{}",
            verdict_line(&format!("octave-up {tag}"), &j.overall, &pitch)
        );
        if reference.is_some() {
            assert!(
                j.overall
                    .tuning_differs
                    .iter()
                    .any(|d| d.contains("+1200 cents")),
                "{:?}",
                j.overall
            );
        }
        assert!(
            j.overall.flags.contains(&"notes_changed".to_owned()),
            "{tag}: {:?}",
            j.overall
        );
        assert_eq!(j.overall.verdict, "rejected", "{tag}");
    }
}

/// F1's neighbours (rv3): an octave down, a fifth and a fourth up, +12 semitones through a macro and through an
/// envelope (routes: the tuning table cannot size them, so the estimate decides), a layer that is only part of the
/// patch moved an octave while another keeps the notes (and the reverse: the layer on the note moved), and the mirror
/// case that must stay: a brighter candidate whose even harmonics grew (an octave layer added, also with a vibrato
/// route so that the estimate decides). Every verdict is printed before any is checked.
#[test]
fn the_octaves_neighbours_and_its_mirror() {
    let s = Scratch::new("phrase_octave_neighbours");
    let k = saw_kit(&s);
    let w = |name: &str, text: &str| s.write(&format!("{name}.patch.json"), text);
    let macro_up = saw_with(
        &saw_osc("osc1", 0.0, 80.0),
        r#"{"src":"macro1","dst":"osc1.semi","depth":12.5}"#,
        r#"{"value":1.0,"name":"Up"}"#,
        "",
    );
    let env_up = saw_with(
        &saw_osc("osc1", 0.0, 80.0),
        r#"{"src":"env2","dst":"osc1.semi","depth":12.5}"#,
        "",
        "",
    );
    let octave_layer = format!(
        "{},{}",
        saw_osc("osc1", 0.0, 80.0),
        saw_osc("osc2", 12.0, 80.0)
    );
    let added = saw_with(&octave_layer, "", "", "");
    let added_vibrato = saw_with(
        &octave_layer,
        r#"{"src":"lfo1","dst":"osc1.fine","depth":0.5}"#,
        "",
        "",
    );
    let cases = [
        ("up", w("up", &one_saw(12.0)), true),
        ("down", w("down", &one_saw(-12.0)), true),
        ("fifth", w("fifth", &one_saw(7.0)), true),
        ("fourth", w("fourth", &one_saw(5.0)), true),
        ("macro-up", w("macro-up", &macro_up), true),
        ("env-up", w("env-up", &env_up), true),
        ("octave-layer", w("octave-layer", &added), false),
        (
            "octave-layer-vibrato",
            w("octave-layer-vibrato", &added_vibrato),
            false,
        ),
    ];
    let mut wrong = Vec::new();
    let mut check = |tag: &str, x: &enth_cli::schema::PhraseRankedOut, rejected: bool| {
        let pitch: Vec<Option<f64>> = x
            .windows
            .iter()
            .flatten()
            .map(|w| w.detail.as_ref().and_then(|d| d.guards.pitch_offset_cents))
            .collect();
        eprintln!("{}", verdict_line(tag, &x.overall, &pitch));
        if (x.overall.verdict == "rejected") != rejected || has_flag(x, "notes_changed") != rejected
        {
            wrong.push(format!(
                "{tag}: {} {:?}",
                x.overall.verdict, x.overall.flags
            ));
        }
    };
    let with_ref = s.write(
        "ref.phrase.json",
        &std::fs::read_to_string(&k.bare).unwrap().replace(
            r#""perf":"#,
            &format!(r#""reference":"{}","perf":"#, k.reference),
        ),
    );
    let paths: Vec<&str> = cases.iter().map(|c| c.1.as_str()).collect();
    for (tag, spec) in [("reference", &with_ref), ("bare", &k.bare)] {
        let r = rank_of(spec, &paths);
        for (name, p, rejected) in &cases {
            check(&format!("{tag} {name}"), by_patch(&r, p), *rejected);
        }
    }
    // Part of the patch: two saws on the note, the second moved an octave (the first keeps the notes); both moved; and
    // against a reference whose second saw is an octave up, the first moved there too (the note's layer is gone).
    let two = w(
        "two",
        &saw_with(
            &format!(
                "{},{}",
                saw_osc("osc1", 0.0, 80.0),
                saw_osc("osc2", 0.0, 60.0)
            ),
            "",
            "",
            "",
        ),
    );
    let part = w(
        "part",
        &saw_with(
            &format!(
                "{},{}",
                saw_osc("osc1", 0.0, 80.0),
                saw_osc("osc2", 12.0, 60.0)
            ),
            "",
            "",
            "",
        ),
    );
    let both = w(
        "both",
        &saw_with(
            &format!(
                "{},{}",
                saw_osc("osc1", 12.0, 80.0),
                saw_osc("osc2", 12.0, 60.0)
            ),
            "",
            "",
            "",
        ),
    );
    let spec_two = s.write(
        "two.phrase.json",
        &std::fs::read_to_string(&k.bare)
            .unwrap()
            .replace(r#""perf":"#, &format!(r#""reference":"{two}","perf":"#)),
    );
    let r = rank_of(&spec_two, &[&part, &both]);
    check("two part-up", by_patch(&r, &part), false);
    check("two both-up", by_patch(&r, &both), true);
    let spec_part = s.write(
        "part.phrase.json",
        &std::fs::read_to_string(&k.bare)
            .unwrap()
            .replace(r#""perf":"#, &format!(r#""reference":"{part}","perf":"#)),
    );
    let r = rank_of(&spec_part, &[&both]);
    check("part low-up", by_patch(&r, &both), true);
    assert!(wrong.is_empty(), "wrong verdicts: {wrong:#?}");
}

/// F3 (rv3): `phrase refine` without a reference in the spec judges against its own start, while `phrase judge`
/// judges absolutely; the schema promised refine's `start_objective` is judge's `overall.objective`. A start the
/// judge rejects (+45 cents) must not be reported as a feasible start by refine without saying so.
#[test]
fn refine_without_a_reference_says_what_it_judged_against() {
    let s = Scratch::new("phrase_refine_bare");
    let k = kit(&s);
    let bare = s.write(
        "bare.phrase.json",
        &bass_spec(&k).replace(&format!(r#""reference":"{}","#, k.start), ""),
    );
    let o = run(&["phrase", "judge", &k.notes, "--spec", &bare]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let j = json(&o);
    eprintln!(
        "PHRASE: bare judge +45: {} {} objective {}",
        j["overall"]["verdict"], j["overall"]["flags"], j["overall"]["objective"]
    );
    assert_eq!(j["overall"]["verdict"], "rejected");
    let o = run(&[
        "phrase",
        "refine",
        &k.notes,
        "--spec",
        &bare,
        "--free",
        "filter1.cutoff",
        "--budget",
        "2",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r = json(&o);
    eprintln!(
        "PHRASE: bare refine +45: start_score {} {} start_objective {} reference {} reference_from {} as_judged {}",
        r["start_score"]["verdict"],
        r["start_score"]["flags"],
        r["start_objective"],
        r["reference"],
        r["reference_from"],
        r["as_judged"]
    );
    // Either refine judges as judge does, or it says (in fields) that it judged against the start and what judge
    // says of the start.
    let same = r["start_objective"] == j["overall"]["objective"]
        && r["start_score"]["verdict"] == j["overall"]["verdict"];
    let said = r["reference_from"] == "start" && r["as_judged"]["start_score"] == j["overall"];
    assert!(same || said, "{}", o.stdout);
    // Against the start as the reference, the start's numbers are judge's with --reference START.
    let o = run(&[
        "phrase",
        "judge",
        &k.notes,
        "--spec",
        &bare,
        "--reference",
        &k.notes,
    ]);
    let jr = json(&o);
    assert_eq!(r["start_score"], jr["overall"], "{}", o.stdout);
}

/// F4 (rv3): when no reward window has anything to score (a side focus on a target with L = R, a target that is
/// silent over the windows), every candidate got score 0 and verdict `ok`, a silent one included. Now an error that
/// names the windows.
#[test]
fn nothing_to_score_is_an_error_not_ok() {
    let s = Scratch::new("phrase_nothing_to_score");
    let (bl, _) = render(&bass_patch(700.0, 30.0, "", -6.0, 0.0), BASS_PERF);
    let mono = s.path("mono.wav");
    write_wav(&mono, &bl, &bl);
    let silence = s.path("silence.wav");
    let zeros = vec![0.0f32; bl.len()];
    write_wav(&silence, &zeros, &zeros);
    let perf = s.write("bass.perf.json", BASS_PERF);
    let saw = s.write("saw.patch.json", &bass_patch(550.0, 22.0, "", -6.0, 0.0));
    let silent = s.write(
        "silent.patch.json",
        &bass_patch(550.0, 22.0, "", -6.0, 0.0).replace(r#""level":80"#, r#""level":0"#),
    );
    let side = s.write(
        "side.phrase.json",
        &format!(
            r#"{{"target":"{mono}","perf":"{perf}","windows":[{{"name":"scoop","start_s":0.0,"end_s":1.95,"focus":{{"channel":"side"}}}}]}}"#
        ),
    );
    let quiet = s.write(
        "quiet.phrase.json",
        &format!(
            r#"{{"target":"{silence}","perf":"{perf}","windows":[{{"name":"scoop","start_s":0.0,"end_s":1.95}},{{"name":"fall","start_s":3.5,"end_s":4.9,"focus":{{"kind":"band"}}}}]}}"#
        ),
    );
    let mut wrong = Vec::new();
    for (tag, spec) in [("side", &side), ("silence", &quiet)] {
        for p in [&saw, &silent] {
            let o = run(&["phrase", "judge", p, "--spec", spec]);
            let v = json(&o);
            eprintln!(
                "PHRASE: nothing to score {tag} {}: exit {} {} {} score {} error {} {}",
                p.rsplit('/').next().unwrap_or(""),
                o.code,
                v["overall"]["verdict"],
                v["overall"]["flags"],
                v["overall"]["score"],
                v["error"],
                v["message"]
            );
            let named = v["message"].as_str().is_some_and(|m| m.contains("scoop"));
            if o.code != 3 || v["error"] != "nothing_to_score" || !named {
                wrong.push(format!("{tag} {p}: {}", o.stdout));
            }
        }
        let o = run(&["phrase", "rank", &saw, &silent, "--spec", spec]);
        if o.code != 3 {
            wrong.push(format!("{tag} rank: {}", o.stdout));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// F5 (rv3): voice mode and polyphony are not part of the tuning, so a mono candidate against a poly reference on
/// the bass kit's power chords (it drops one note of each pair) comes back `notes: kept`.
#[test]
fn a_mono_voice_on_chords_changes_the_notes() {
    let s = Scratch::new("phrase_mono_chords");
    let k = kit(&s);
    let spec = s.write("bass.phrase.json", &bass_spec(&k));
    let bare = s.write(
        "bare.phrase.json",
        &bass_spec(&k).replace(&format!(r#""reference":"{}","#, k.start), ""),
    );
    let voice = |v: &str| {
        bass_patch(550.0, 22.0, "", -6.0, 0.0).replace(
            r#""voice":{"amp_env":"env1"}"#,
            &format!(r#""voice":{{"amp_env":"env1",{v}}}"#),
        )
    };
    let mono = s.write("mono.patch.json", &voice(r#""mode":"mono""#));
    let legato = s.write("legato.patch.json", &voice(r#""mode":"legato""#));
    let one = s.write("one.patch.json", &voice(r#""polyphony":1"#));
    let four = s.write("four.patch.json", &voice(r#""polyphony":4"#));
    let mut wrong = Vec::new();
    for (tag, spec) in [("reference", &spec), ("bare", &bare)] {
        let r = rank_of(spec, &[&mono, &legato, &one, &four, &k.saw]);
        for (p, drops) in [
            (&mono, true),
            (&legato, true),
            (&one, true),
            (&four, false),
            (&k.saw, false),
        ] {
            let x = by_patch(&r, p);
            let name = p.rsplit('/').next().unwrap_or("");
            eprintln!(
                "{}",
                verdict_line(&format!("voice {tag} {name}"), &x.overall, &[])
            );
            if has_flag(x, "notes_changed") != drops || (drops && x.overall.verdict != "rejected") {
                wrong.push(format!("{tag} {name}: {:?}", x.overall));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A sine at `hz`, 2.5 s, mono 16-bit at 48 kHz (a pitched asset; the cap is 131,072 frames).
fn sine_asset(path: &str, hz: f64) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..120_000 {
        let t = f64::from(i) / SR_F;
        let v = 0.5 * math::sin(std::f64::consts::TAU * hz * t);
        w.write_sample((v * 32_767.0) as i16).unwrap();
    }
    w.finalize().unwrap();
}

/// A patch with an `attack` layer (`params` the inside of its params) playing a sine asset on middle C, alone (`osc`
/// false) or over the one saw, written to `file`.
fn attack_patch(s: &Scratch, file: &str, params: &str, osc: bool) -> String {
    let gens = format!(
        r#"{}{{"id":"attack1","kind":"attack","params":{{"level":80,{params}}}}}"#,
        if osc {
            format!("{},", saw_osc("osc1", 0.0, 80.0))
        } else {
            String::new()
        }
    );
    let p = s.write(file, &saw_with(&gens, "", "", ""));
    let wav = s.path("sine.wav");
    if !std::path::Path::new(&wav).is_file() {
        sine_asset(&wav, 261.625_565_300_598_6);
    }
    let o = run(&[
        "asset",
        "add",
        &p,
        &wav,
        "--to",
        "attack1",
        "--source",
        "synthesised by the enth-cli tests",
        "--licence",
        "CC0-1.0",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

/// F6 (rv3): an `attack` (or `grain`) layer always counted as following the note, so a pitched asset with `track`
/// off (one pitch on every note), or with `track` on from a `root` the judge cannot check against the asset's own
/// pitch, was taken to play the notes as written (`kept`) with no reference.
#[test]
fn an_asset_layer_is_not_taken_to_play_the_notes() {
    let s = Scratch::new("phrase_asset_notes");
    let k = saw_kit(&s);
    let off = attack_patch(&s, "off.patch.json", r#""track":false"#, false);
    let on = attack_patch(&s, "on.patch.json", r#""track":true,"root":60"#, false);
    let r = rank_of(&k.bare, &[&off, &on]);
    let mut wrong = Vec::new();
    for p in [&off, &on] {
        let x = by_patch(&r, p);
        let name = p.rsplit('/').next().unwrap_or("");
        eprintln!(
            "{}",
            verdict_line(&format!("asset bare {name}"), &x.overall, &[])
        );
        let says = x
            .overall
            .tuning_differs
            .iter()
            .any(|d| d.contains("attack1"));
        if x.overall.notes == "kept" || !says {
            wrong.push(format!("{name}: {:?}", x.overall));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// F7 (rv3): refine pinned only `Offset`/`Keytrack` pitch keys; an `attack` layer's `root` and `track` stayed free
/// and were guarded only by the estimate, which misses an octave. The judge first: the attack layer alone, `root` 48
/// against the reference's 60 (an octave up, the whole patch). Then refine with `--free attack1` from the saw and the
/// attack layer towards a target that is the same patch with the attack layer an octave up.
#[test]
fn refine_never_moves_an_asset_layer_an_octave_unseen() {
    let s = Scratch::new("phrase_refine_root");
    let k = saw_kit(&s);
    let alone = attack_patch(&s, "alone.patch.json", r#""track":true,"root":60"#, false);
    let alone_up = attack_patch(
        &s,
        "alone-up.patch.json",
        r#""track":true,"root":48"#,
        false,
    );
    let j = judge_full(&alone_up, &k.bare, Some(&alone));
    eprintln!("{}", verdict_line("root 60 -> 48 judged", &j.overall, &[]));
    let start = attack_patch(&s, "start.patch.json", r#""track":true,"root":60"#, true);
    let up = attack_patch(&s, "up.patch.json", r#""track":true,"root":48"#, true);
    let target_patch = std::fs::read_to_string(&up).unwrap();
    let (l, r) = render(&target_patch, SUB_PERF);
    let track = s.path("up.wav");
    write_wav(&track, &l, &r);
    let spec = s.write(
        "root.phrase.json",
        &std::fs::read_to_string(&k.bare)
            .unwrap()
            .replace(&s.path("saw.wav"), &track),
    );
    let o = run(&[
        "phrase", "refine", &start, "--spec", &spec, "--free", "attack1", "--budget", "60",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let rf: PhraseRefineOut = serde_json::from_str(&o.stdout).unwrap();
    let pinned: Vec<String> = rf
        .free
        .pinned
        .iter()
        .map(|p| format!("{} ({})", p.addr, p.why))
        .collect();
    eprintln!(
        "PHRASE: refine --free attack1: free {:?} pinned {pinned:?} changes {:?} -> {} {:?} feasible {}",
        rf.free.free.addrs,
        rf.changes
            .iter()
            .map(|c| format!("{} {:?} -> {:?}", c.target, c.from, c.to))
            .collect::<Vec<_>>(),
        rf.score.verdict,
        rf.score.flags,
        rf.feasible
    );
    let mut wrong = Vec::new();
    if !j.overall.flags.contains(&"notes_changed".to_owned()) {
        wrong.push(format!(
            "judge: the layer an octave up kept its notes: {:?}",
            j.overall
        ));
    }
    for key in ["attack1.root", "attack1.track"] {
        let why = rf
            .free
            .pinned
            .iter()
            .find(|p| p.addr == key)
            .map(|p| p.why.as_str());
        if why != Some("tuning") {
            wrong.push(format!("refine: {key} not pinned as tuning ({why:?})"));
        }
        if rf.changes.iter().any(|c| c.target == key) {
            wrong.push(format!("refine moved {key}: {:?}", rf.score));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// F2 (rv3): placement decides "harmonic" without a component's own `cents`, so a reference tuned off the note by
/// `fine` keeps its bands on the note's harmonics and its partials sit at or past their edges. Measured on a
/// reference at -32 cents against the same instrument in tune; fixed only if it changes a verdict.
#[test]
fn a_reference_off_the_note_and_its_bands() {
    let s = Scratch::new("phrase_off_note");
    let perf = s.write("bass.perf.json", BASS_PERF);
    let mut lines = Vec::new();
    let mut verdicts = Vec::new();
    for fine in [0.0, -32.0] {
        let reference = bass_patch(700.0, 30.0, "", -6.0, fine);
        let (l, r) = render(&reference, BASS_PERF);
        let track = s.path(&format!("track{fine}.wav"));
        write_wav(&track, &l, &r);
        let refp = s.write(&format!("ref{fine}.patch.json"), &reference);
        let bright = s.write(
            &format!("bright{fine}.patch.json"),
            &bass_patch(2500.0, 30.0, "", -6.0, fine),
        );
        let dull = s.write(
            &format!("dull{fine}.patch.json"),
            &bass_patch(250.0, 10.0, "", -6.0, fine),
        );
        let spec = s.write(
            &format!("off{fine}.phrase.json"),
            &format!(
                r#"{{"target":"{track}","target_signal":"track","perf":"{perf}","reference":"{refp}",
 "focus":{{"kind":"partials","band":[60,5000]}},
 "windows":[{{"name":"scoop","start_s":0.0,"end_s":1.95}},{{"name":"singer","start_s":2.0,"end_s":3.45}},{{"name":"fall","start_s":3.5,"end_s":4.9}}]}}"#
            ),
        );
        let r = rank_of(&spec, &[&refp, &bright, &dull]);
        for x in &r.ranking {
            let name = x.patch.rsplit('/').next().unwrap_or("").to_owned();
            for w in x.windows.iter().flatten() {
                let d = w.detail.as_ref().unwrap();
                let e = d.evidence.as_ref();
                lines.push(format!(
                    "PHRASE: off-note {name} {} distance {} cells {} scored {} masked {} supported {:?} grade {:?} another {:?} drown {:?} model {:?} flags {:?}",
                    w.name,
                    dist(w.distance),
                    d.cells,
                    d.scored,
                    d.masked,
                    e.map(|e| e.supported),
                    e.map(|e| e.grade.clone()),
                    w.another_source,
                    d.guards.drown_db,
                    d.focus.model,
                    w.flags
                ));
            }
            verdicts.push((
                fine,
                name.replace(&format!("{fine}"), ""),
                x.overall.verdict.clone(),
                x.overall.flags.clone(),
            ));
        }
    }
    for l in &lines {
        eprintln!("{l}");
    }
    for v in &verdicts {
        eprintln!("PHRASE: off-note verdict {v:?}");
    }
    // The same instruments in tune and off the note by 32 cents: the same verdicts.
    let tuned: Vec<_> = verdicts
        .iter()
        .filter(|v| v.0 == 0.0)
        .map(|v| (&v.1, &v.2, &v.3))
        .collect();
    let off: Vec<_> = verdicts
        .iter()
        .filter(|v| v.0 != 0.0)
        .map(|v| (&v.1, &v.2, &v.3))
        .collect();
    assert_eq!(tuned, off);
}

/// F8 (rv3): the output schema said `drown_db` "0 or more drowns it", while the guard fires at 3 dB (and, with a
/// reference, 3 dB over the reference's).
#[test]
fn the_schema_says_where_drowning_starts() {
    let o = run(&["schema", "phrase-judge"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let text = o.stdout.clone();
    let at = text.find("\"drown_db\"").unwrap_or(0);
    let near = &text[at..text.len().min(at + 900)];
    eprintln!("PHRASE: drown_db schema: {near}");
    assert!(!text.contains("0 or more drowns it"), "{near}");
    assert!(near.contains("3 dB"), "{near}");
}
