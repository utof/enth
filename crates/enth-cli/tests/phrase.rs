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

fn singer(n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n];
    for (a, b, f0, level) in PHRASES {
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
    let n = (MIX_S * SR_F) as usize;
    let (bl, br) = render(&bass_patch(700.0, 30.0, "", -6.0, 0.0), BASS_PERF);
    let (sg, hs, dr) = (singer(n), hiss(n), drum(n));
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
    assert_eq!(j.schema, "enth.phrase-judge/1");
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
    assert_eq!(at("3").stdout, one.stdout);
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
