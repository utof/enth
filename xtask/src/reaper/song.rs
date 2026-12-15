//! `song-roundtrip` (lane DOG, 2026-12-15): the whole round trip a musician's agent makes, on a song-like project,
//! with the shipped REAPER actions and released `enth` commands only.
//!
//! `song.lua` builds the project and captures both instances (`build`), makes the musician's last change (`edit`),
//! reopens the CLI's copy (`reopen`) and applies a candidate live (`live`). Between the phases this module runs the
//! CLI as a user would, each command fed with what the one before wrote.

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::audio::{Wav, rms};
use super::exchange::{enth, enth_binary};
use super::{Format, Report, Sandbox, chunk_env, run_script};

/// The bass, loaded into track 2's instance: two saws and a sub through a low-pass; macro 1 Edge, macro 2 Tide.
pub const BASS: &str = include_str!("../../reaper/enth-song-bass.patch.json");
/// The lead, loaded into track 3's instance: the hidden `glottis` into the hidden `vocal`; macro 1 Vowel.
pub const LEAD: &str = include_str!("../../reaper/enth-song-lead.patch.json");

/// The song's sample rate and length (s) for the synthesised audio items.
const RATE: u32 = 48_000;
const SONG_S: f64 = 8.0;

pub(super) fn show(p: &Path) -> String {
    p.display().to_string()
}

/// A stereo 16-bit WAV of `x` on both channels.
fn write_wav(path: &Path, x: &[f64]) -> Result<(), String> {
    let data_len = (x.len() * 4) as u32;
    let mut b = Vec::with_capacity(44 + x.len() * 4);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 4).to_le_bytes());
    b.extend_from_slice(&4u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in x {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        b.extend_from_slice(&v.to_le_bytes());
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, b).map_err(|e| format!("{}: {e}", path.display()))
}

/// A small deterministic noise source (xorshift), -1 to 1.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// The "singer": a voice-like tone near G3 (harmonics shaped by two formants, vibrato after each onset) with a hiss
/// at each syllable's start. Synthesised here; no recording is used.
fn singer() -> Vec<f64> {
    let n = (SONG_S * f64::from(RATE)) as usize;
    let mut x = vec![0.0; n];
    let notes = [
        (0.3, 1.6, 196.0),
        (1.8, 3.0, 220.0),
        (3.2, 4.4, 196.0),
        (4.6, 5.8, 174.6),
        (6.0, 7.4, 196.0),
    ];
    let mut noise = Noise(0x5eed_1234_abcd_0001);
    let formant = |f: f64| {
        let peak = |c: f64, bw: f64| 1.0 / (1.0 + ((f - c) / bw).powi(2));
        0.05 + peak(650.0, 160.0) + 0.6 * peak(1100.0, 200.0) + 0.25 * peak(2600.0, 300.0)
    };
    for &(on, off, hz) in &notes {
        let (i0, i1) = (
            (on * f64::from(RATE)) as usize,
            (off * f64::from(RATE)) as usize,
        );
        let mut phase = 0.0_f64;
        let mut hp = (0.0, 0.0);
        for (i, out) in x.iter_mut().enumerate().take(i1.min(n)).skip(i0) {
            let t = (i - i0) as f64 / f64::from(RATE);
            let len = off - on;
            let env = (t / 0.06).min(1.0) * ((len - t) / 0.12).clamp(0.0, 1.0);
            let vib = if t > 0.3 {
                25.0 * (std::f64::consts::TAU * 5.5 * t).sin()
            } else {
                0.0
            };
            let f0 = hz * 2f64.powf(vib / 1200.0);
            phase += f0 / f64::from(RATE);
            let mut v = 0.0;
            for k in 1..=20 {
                let fk = f0 * f64::from(k);
                if fk > 5000.0 {
                    break;
                }
                v += formant(fk) / f64::from(k).sqrt()
                    * (std::f64::consts::TAU * phase * f64::from(k)).sin();
            }
            // The hiss: high-passed noise in the first 80 ms of each syllable.
            let w = noise.next();
            let h = 0.7 * (hp.0 + w - hp.1);
            hp = (h, w);
            let hiss = if t < 0.08 {
                0.6 * h * (1.0 - t / 0.08)
            } else {
                0.0
            };
            *out += 0.08 * env * v + 0.05 * hiss;
        }
    }
    x
}

/// The "drums": a kick on every beat at 120 bpm (a falling sine with a click) and a noise snare with a ring on beats 2
/// and 4. Synthesised here.
fn drums() -> Vec<f64> {
    let n = (SONG_S * f64::from(RATE)) as usize;
    let mut x = vec![0.0; n];
    let mut noise = Noise(0xd2d2_7777_0000_0042);
    for beat in 0..16 {
        let at = (f64::from(beat) * 0.5 * f64::from(RATE)) as usize;
        let snare = beat % 2 == 1;
        let mut phase = 0.0_f64;
        for i in 0..(0.4 * f64::from(RATE)) as usize {
            let Some(out) = x.get_mut(at + i) else { break };
            let t = i as f64 / f64::from(RATE);
            let kick = {
                let f = 50.0 + 70.0 * (-t / 0.04).exp();
                phase += f / f64::from(RATE);
                0.5 * (-t / 0.18).exp() * (std::f64::consts::TAU * phase).sin()
                    + if t < 0.002 { 0.3 * noise.next() } else { 0.0 }
            };
            let s = if snare {
                0.25 * (-t / 0.09).exp() * noise.next()
                    + 0.12 * (-t / 0.12).exp() * (std::f64::consts::TAU * 190.0 * t).sin()
            } else {
                0.0
            };
            *out += 0.6 * kick + s;
        }
    }
    x
}

/// Where the span starts and ends in the project (s), as `song.lua` sets the time selection.
pub(super) const SPAN: (f64, f64) = (1.5, 6.0);
/// The musician's last change: macro 1's point at 4.0 s, 0.7 -> 0.55 (`song.lua`'s `edit` phase).
const EDGE_EDITED: &str = "4.000=0.5500/0";

pub(super) fn read_json(path: &Path) -> serde_json::Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(serde_json::Value::Null)
}

pub(super) fn file(base: &Path, ext: &str) -> PathBuf {
    PathBuf::from(format!("{}.{ext}", base.display()))
}

pub(super) fn f(v: &serde_json::Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// The CLI, timed: every call a user would type, in order, with its wall-clock time (release or debug, as `ENTH_BIN`
/// is). The steps' times are the scenario's timing table.
pub(super) struct Cli {
    bin: PathBuf,
    times: Vec<(String, f64)>,
}

impl Cli {
    pub(super) fn run(&mut self, step: &str, args: &[&str]) -> (i32, serde_json::Value) {
        let t = Instant::now();
        let out = enth(&self.bin, args);
        self.times
            .push((step.to_owned(), t.elapsed().as_secs_f64()));
        out
    }
}

/// The level of `x` over windows of `w` s from `from` to `to` (s), in dB.
pub(super) fn levels(x: &Wav, from: f64, to: f64, w: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut t = from;
    while t + w <= to + 1e-9 {
        out.push(db(rms(x.window(t, t + w))));
        t += w;
    }
    out
}

pub(super) fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// REAPER's render of the instance alone (from the performance's start) against `enth render` of the capture: the
/// level of every 250 ms window over the performance.
pub(super) fn same_as_capture(
    report: &mut Report,
    scope: &str,
    name: &str,
    reaper: &Path,
    cli: &Path,
    dur: f64,
) {
    match (Wav::read(reaper), Wav::read(cli)) {
        (Ok(r), Ok(c)) => {
            let (a, b) = (levels(&r, 0.0, dur, 0.25), levels(&c, 0.0, dur, 0.25));
            let diffs: Vec<f64> = a
                .iter()
                .zip(&b)
                .filter(|(x, y)| **x > -60.0 || **y > -60.0)
                .map(|(x, y)| (x - y).abs())
                .collect();
            let worst = diffs.iter().copied().fold(0.0, f64::max);
            report.add(
                scope,
                name,
                diffs.len() >= (dur / 0.25) as usize - 2 && median(diffs.clone()) < 0.2 && worst < 1.0,
                format!(
                    "{} windows of 250 ms over {dur} s: |REAPER - CLI| median {:.3} dB, largest {worst:.3} dB",
                    diffs.len(),
                    median(diffs.clone())
                ),
            );
        }
        (r, c) => report.add(
            scope,
            name,
            false,
            format!(
                "REAPER: {}, CLI: {}",
                r.err().unwrap_or_default(),
                c.err().unwrap_or_default()
            ),
        ),
    }
}

/// The phrase spec an agent writes from the capture: the target is REAPER's render of the mix, the performance the
/// capture's, the reference the exported patch; the windows come from the performance's notes (the held, bent E2 from
/// the span's start, G2 to A2) and a protect window on the low end over the whole span.
fn spec(
    perf: &serde_json::Value,
    receipt: &serde_json::Value,
    target: &Path,
    offset: f64,
    perf_file: &Path,
    reference: &Path,
) -> serde_json::Value {
    let notes = perf["notes"].as_array().cloned().unwrap_or_default();
    let n = |i: usize, k: &str| notes.get(i).map_or(f64::NAN, |x| f(&x[k]));
    let lead_in = f(&receipt["lead_in_s"]);
    serde_json::json!({
        "schema": "enth.phrase-spec/1",
        "target": show(target), "target_offset_s": offset, "target_signal": "mix",
        "perf": show(perf_file), "reference": show(reference),
        "windows": [
            {"name": "held-bend", "start_s": lead_in, "end_s": n(0, "off_s")},
            {"name": "g2-a2", "start_s": n(1, "on_s"), "end_s": n(2, "off_s")},
            {"name": "low-end", "start_s": lead_in, "end_s": f(&perf["dur_s"]), "role": "protect",
             "focus": {"kind": "band", "band": [30, 120]}}
        ]
    })
}

/// The note `rpp audition` gives with a receipt: where the performance's time 0 sits in every render (s).
fn perf_offset(v: &serde_json::Value) -> Option<f64> {
    v["notes"].as_array()?.iter().find_map(|n| {
        let n = n.as_str()?;
        let rest = n.split("into every render").next()?;
        let at = rest.trim_end().strip_suffix(" s")?.rsplit(' ').next()?;
        n.contains("the performance's time 0")
            .then(|| at.parse().ok())?
    })
}

#[expect(
    clippy::too_many_lines,
    reason = "the round trip in the order a user walks it, one command after the other"
)]
pub(super) fn run(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    bass: Option<&String>,
    lead: Option<&String>,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/song-roundtrip");
    let mut cli = Cli {
        bin: enth_binary(sb)?,
        times: Vec::new(),
    };
    let work = sb.out.join(format!("song-{tag}-agent"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let w = |name: &str| work.join(name);
    let singer_wav = sb.out.join(format!("song-{tag}-singer.wav"));
    let drums_wav = sb.out.join(format!("song-{tag}-drums.wav"));
    write_wav(&singer_wav, &singer())?;
    write_wav(&drums_wav, &drums())?;
    let mut extra = chunk_env(bass, lead);
    extra.push(("ENTH_BIN", show(&cli.bin)));
    extra.push(("ENTH_SONG_SINGER", show(&singer_wav)));
    extra.push(("ENTH_SONG_DRUMS", show(&drums_wav)));
    let built = run_script(
        sb,
        report,
        format,
        "song-roundtrip",
        "song",
        "build",
        &extra,
    );
    let get = |log: &super::Log, k: &str| log.data.get(k).cloned().unwrap_or_default();
    let (Some(project), Some(b1), Some(l1)) = (
        built.data.get("project").map(PathBuf::from),
        built.data.get("capture-bass-1").map(PathBuf::from),
        built.data.get("capture-lead-1").map(PathBuf::from),
    ) else {
        report.add(
            &scope,
            "built",
            false,
            "the build phase saved no project or captures",
        );
        return Ok(());
    };
    let p = show(&project);
    let bass_guid = format!("{{{}}}", get(&built, "bass-guid").to_uppercase());
    let lead_guid = format!("{{{}}}", get(&built, "lead-guid").to_uppercase());

    // 1. Which instances the project holds.
    let (code, list) = cli.run("rpp list", &["rpp", "list", &p]);
    let inst = |v: &serde_json::Value, g: &str| -> serde_json::Value {
        v["instances"]
            .as_array()
            .and_then(|a| a.iter().find(|i| i["fx_guid"] == g).cloned())
            .unwrap_or_default()
    };
    report.add(
        &scope,
        "list-both-instances",
        code == 0
            && list["instances"].as_array().is_some_and(|a| a.len() == 2)
            && inst(&list, &bass_guid)["host_driven"] == serde_json::json!(["macro1", "macro2"])
            && inst(&list, &lead_guid)["host_driven"] == serde_json::json!(["macro1"]),
        format!(
            "exit {code}: bass {}, lead {}",
            inst(&list, &bass_guid),
            inst(&list, &lead_guid)
        ),
    );

    // 2. The capture: the sent notes with the lead-in, the bend, both macros, and the chain after the instance.
    let receipt = read_json(&file(&b1, "receipt.json"));
    let perf = read_json(&file(&b1, "perf.json"));
    let unrep: Vec<String> = receipt["unrepresented"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|u| {
                    format!(
                        "{} {}",
                        u["what"].as_str().unwrap_or(""),
                        u["detail"].as_str().unwrap_or("")
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let carried: Vec<String> = receipt["envelopes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|e| e["carried"] == true)
                .map(|e| e["target"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default();
    report.add(
        &scope,
        "capture-bass",
        perf["notes"].as_array().is_some_and(|n| n.len() == 4)
            && receipt["counts"]["held_at_span_start"] == 1
            && (f(&receipt["lead_in_s"]) - 1.0).abs() < 1e-6
            && receipt["sources"]
                .as_array()
                .is_some_and(|s| s.iter().any(|x| x["route"] == "send 1 -> 2"))
            && perf["bend"]
                .as_array()
                .is_some_and(|b| b.iter().any(|x| (f(&x["cents"]) - 100.0).abs() < 0.1))
            && carried == ["macro1", "macro2"]
            && receipt["project"].as_str().is_some_and(|x| !x.is_empty()),
        format!(
            "{} notes, lead-in {} s, held {}, routes {}, envelopes carried {carried:?}, project {}",
            perf["notes"].as_array().map_or(0, Vec::len),
            receipt["lead_in_s"],
            receipt["counts"]["held_at_span_start"],
            receipt["sources"]
                .as_array()
                .map(|s| s
                    .iter()
                    .map(|x| x["route"].to_string())
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default(),
            receipt["project"]
        ),
    );
    report.add(
        &scope,
        "capture-names-the-chain",
        unrep.len() == 2 && unrep.iter().all(|u| u.starts_with("fx_after")),
        format!("{unrep:?}"),
    );

    // 3. The captured performance rendered offline, and REAPER's render of the same passage from the same receipt.
    let passage = w("passage.wav");
    let (code, v) = cli.run(
        "render the capture",
        &[
            "render",
            &show(&file(&b1, "patch.json")),
            "--perf",
            &show(&file(&b1, "perf.json")),
            "--out",
            &show(&passage),
        ],
    );
    report.add(
        &scope,
        "cli-render",
        code == 0,
        format!("exit {code} {}", v["error"]),
    );
    let target_dir = w("target");
    let (code, tv) = cli.run(
        "rpp audition (baseline: synth, track, mix)",
        &[
            "rpp",
            "audition",
            &p,
            "--performance",
            &show(&file(&b1, "receipt.json")),
            "--reaper-command",
            &super::rpp_audition::template(sb, &format!("{tag}-song-target-reaper"))?,
            "--out",
            &show(&target_dir),
        ],
    );
    // The performance's time 0 in the renders: a field since lane ENV (`time0_s`), and still the note.
    let offset = tv["time0_s"].as_f64();
    report.add(
        &scope,
        "audition-takes-the-receipt",
        code == 0
            && tv["instance"]["fx_guid"] == bass_guid
            && (f(&tv["span"]["start_s"]) - SPAN.0).abs() < 1e-6
            && (f(&tv["span"]["end_s"]) - SPAN.1).abs() < 1e-6
            && (f(&tv["window"]["pre_s"]) - 1.0).abs() < 1e-6
            && offset == Some(0.0)
            && perf_offset(&tv) == offset
            && tv["played"]["fingerprint"].as_str().is_some(),
        format!(
            "exit {code} {} {}; instance {}, span {}, window {}, time 0 at {offset:?} (note: {:?}), played {}",
            tv["error"],
            tv["message"],
            tv["instance"]["fx_guid"],
            tv["span"],
            tv["window"],
            perf_offset(&tv),
            tv["played"]
        ),
    );
    let render_of = |v: &serde_json::Value, label: &str| -> PathBuf {
        v["clips"]
            .as_array()
            .and_then(|a| a.iter().find(|c| c["label"] == label))
            .and_then(|c| c["render"].as_str())
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    let dur = f(&perf["dur_s"]);
    same_as_capture(
        report,
        &scope,
        "reaper-synth-is-the-capture",
        &render_of(&tv, "baseline synth"),
        &passage,
        dur,
    );
    let mix = render_of(&tv, "baseline mix");
    let track = render_of(&tv, "baseline track");

    // 4. The patch with its fingerprint: the same from the project, the receipt and the action's export.
    let bass_patch = w("bass.patch.json");
    let (code, ex) = cli.run(
        "rpp export",
        &[
            "rpp",
            "export",
            &p,
            "--fx",
            &bass_guid,
            "--out",
            &show(&bass_patch),
        ],
    );
    let fp = ex["fingerprint"].as_str().unwrap_or_default().to_owned();
    report.add(
        &scope,
        "export-fingerprint-everywhere",
        code == 0
            && fp == receipt["fingerprints"]["patch"].as_str().unwrap_or("-")
            && fp == get(&built, "fingerprint-bass-1")
            && std::fs::read(&bass_patch).ok() == std::fs::read(file(&b1, "patch.json")).ok(),
        format!(
            "export {fp}, receipt {}, live {}",
            receipt["fingerprints"]["patch"],
            get(&built, "fingerprint-bass-1")
        ),
    );

    // 5. Two candidates by ordinary ops: more edge (the filter's drive, its level kept) and a cheat (gain only).
    let edge = w("edge.patch.json");
    let loud = w("loud.patch.json");
    let (c1, _) = cli.run(
        "apply (edge)",
        &[
            "apply",
            &show(&bass_patch),
            "--set",
            "filter1.drive=2dB",
            "--set",
            "master.level=-4dB",
            "--out",
            &show(&edge),
        ],
    );
    let (c2, _) = cli.run(
        "apply (loud)",
        &[
            "apply",
            &show(&bass_patch),
            "--set",
            "master.level=0dB",
            "--out",
            &show(&loud),
        ],
    );
    report.add(
        &scope,
        "candidates",
        c1 == 0 && c2 == 0,
        format!("exit {c1}, {c2}"),
    );

    // 6. Judged and ranked against REAPER's render of the mix, over windows taken from the capture.
    let spec_file = w("phrase.json");
    let spec_v = spec(
        &perf,
        &receipt,
        &mix,
        offset.unwrap_or(0.0),
        &file(&b1, "perf.json"),
        &bass_patch,
    );
    std::fs::write(
        &spec_file,
        serde_json::to_string_pretty(&spec_v).unwrap_or_default(),
    )
    .map_err(|e| format!("{}: {e}", spec_file.display()))?;
    let sp = show(&spec_file);
    let (code, j) = cli.run(
        "phrase judge (edge)",
        &["phrase", "judge", &show(&edge), "--spec", &sp],
    );
    // More edge at the same level (lane GFD): the drive takes level off the low end and the master makes up for it,
    // so the candidate keeps its own spec's protect window, its level within the bound.
    let protect_kept = j["windows"].as_array().is_some_and(|a| {
        a.iter()
            .filter(|w| w["role"] == "protect")
            .all(|w| w["protect"]["ok"] == true)
    });
    report.add(
        &scope,
        "judge-edge-beats-baseline",
        code == 0
            && j["overall"]["verdict"] == "ok"
            && protect_kept
            && f(&j["overall"]["score"]) < f(&j["reference_score"]["score"]),
        format!(
            "exit {code} {}: score {} against the baseline's {}; windows {}",
            j["error"],
            j["overall"]["score"],
            j["reference_score"]["score"],
            j["windows"]
                .as_array()
                .map(|a| a
                    .iter()
                    .map(|w| if w["role"] == "protect" {
                        format!(
                            "{} {} (level {} dB, bound {}; kept {})",
                            w["name"],
                            w["distance"],
                            w["level_db"],
                            w["protect"]["level_bound_db"],
                            w["protect"]["ok"]
                        )
                    } else {
                        format!(
                            "{} {} ({})",
                            w["name"],
                            w["distance"],
                            w["evidence"]
                                .as_str()
                                .unwrap_or("")
                                .split(':')
                                .next()
                                .unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; "))
                .unwrap_or_default()
        ),
    );
    let (code, rank) = cli.run(
        "phrase rank (edge, loud)",
        &["phrase", "rank", &show(&loud), &show(&edge), "--spec", &sp],
    );
    let ranked = |i: usize, k: &str| rank["ranking"][i][k].clone();
    report.add(
        &scope,
        "rank-edge-first-loud-flagged",
        code == 0
            && ranked(0, "patch")
                .as_str()
                .is_some_and(|x| x.ends_with("edge.patch.json"))
            && ranked(1, "overall")["flags"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == "gain_only")),
        format!(
            "exit {code}: {} {} / {} {} loses {}",
            ranked(0, "patch"),
            ranked(0, "overall"),
            ranked(1, "patch"),
            ranked(1, "overall"),
            ranked(1, "loses")
        ),
    );

    // 7. Refined with the judge, never moving what a macro drives.
    let refined = w("refined.patch.json");
    let (code, rf) = cli.run(
        "phrase refine (200 renders)",
        &[
            "phrase",
            "refine",
            &show(&edge),
            "--spec",
            &sp,
            "--free",
            "filter1,osc1.level,osc2.level",
            "--out",
            &show(&refined),
        ],
    );
    report.add(
        &scope,
        "refine-keeps-the-macro",
        code == 0
            && f(&rf["score"]["score"]) <= f(&rf["start_score"]["score"])
            && rf["free"]["pinned"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x["addr"] == "filter1.cutoff")),
        format!(
            "exit {code} {}: {} -> {} ({}, feasible {}), pinned {}, changes {}",
            rf["error"],
            rf["start_score"]["score"],
            rf["score"]["score"],
            rf["score"]["verdict"],
            rf["feasible"],
            rf["free"]["pinned"],
            rf["changes"]
        ),
    );

    // 8. A macro curve fitted to the bass as REAPER plays it (its track), merged into the performance.
    let g = w("gesture");
    let (code, gv) = cli.run(
        "gesture (Edge, on the track render)",
        &[
            "gesture",
            &show(&refined),
            "--target",
            &format!("{}@{}", show(&track), offset.unwrap_or(0.0)),
            "--perf",
            &show(&file(&b1, "perf.json")),
            "--controls",
            "Edge",
            "--replace",
            "--out",
            &show(&g),
        ],
    );
    let (code2, jg) = cli.run(
        "phrase judge (refined, gesture performance)",
        &[
            "phrase",
            "judge",
            &show(&refined),
            "--spec",
            &sp,
            "--perf",
            &show(&g.join("gesture.perf.json")),
        ],
    );
    report.add(
        &scope,
        "gesture-merges-into-the-performance",
        code == 0
            && f(&gv["distances"]["simplified"]) < f(&gv["distances"]["unmoved"])
            && gv["kept"]
                .as_array()
                .is_some_and(|k| k.iter().any(|x| x["control"] == "macro2"))
            && code2 == 0,
        format!(
            "exit {code} {} / judge exit {code2} {}: distances {}, lanes {}, kept {}",
            gv["error"], jg["error"], gv["distances"], gv["lanes"]["text"], gv["kept"]
        ),
    );

    // 9. Heard in the song: the baseline and the three candidates as the synth, its track and the mix.
    let clips = w("clips");
    let receipt_1 = w("receipt-1.json");
    let _ = std::fs::copy(file(&b1, "receipt.json"), &receipt_1);
    let (code, au) = cli.run(
        "rpp audition (3 candidates x synth, track, mix)",
        &[
            "rpp",
            "audition",
            &p,
            &show(&edge),
            &show(&loud),
            &show(&refined),
            "--labels",
            "edge,loud,refined",
            "--performance",
            &show(&file(&b1, "receipt.json")),
            "--reaper-command",
            &super::rpp_audition::template(sb, &format!("{tag}-song-clips-reaper"))?,
            "--out",
            &show(&clips),
        ],
    );
    let gain = |label: &str| -> f64 {
        au["clips"]
            .as_array()
            .and_then(|a| a.iter().find(|c| c["label"] == label))
            .map_or(f64::NAN, |c| f(&c["original"]["lufs"]))
    };
    report.add(
        &scope,
        "audition-in-the-song",
        code == 0
            && au["clips"].as_array().is_some_and(|a| a.len() == 12)
            && au["project_unchanged"] == true,
        format!(
            "exit {code} {} {}; {} renders in {} s",
            au["error"], au["message"], au["renders"]["count"], au["renders"]["seconds"]
        ),
    );
    report.info(
        &scope,
        "loud-gains",
        format!(
            "the gain-only candidate, LUFS over the baseline: synth {:+.2}, track {:+.2}, mix {:+.2} (the saturator and the limiter take most of it)",
            gain("loud synth") - gain("baseline synth"),
            gain("loud track") - gain("baseline track"),
            gain("loud mix") - gain("baseline mix")
        ),
    );
    let (code, fresh) = cli.run(
        "rpp check (nothing changed)",
        &[
            "rpp",
            "check",
            &show(&clips),
            "--performance",
            &show(&file(&b1, "receipt.json")),
        ],
    );
    report.add(
        &scope,
        "check-fresh",
        code == 0 && fresh["all_fresh"] == true,
        format!(
            "exit {code}: fresh {}, stale {}",
            fresh["fresh"], fresh["stale"]
        ),
    );

    // 10. The musician's last change: one point of the Edge curve moved in REAPER, saved, the span captured again.
    let edited = run_script(sb, report, format, "song-roundtrip", "song", "edit", &extra);
    let (code, list2) = cli.run("rpp list (after the change)", &["rpp", "list", &p]);
    let receipt2 = read_json(&file(&b1, "receipt.json"));
    report.add(
        &scope,
        "change-keeps-the-patch-fingerprint",
        code == 0
            && get(&edited, "edge-after-edit").contains(EDGE_EDITED)
            && inst(&list2, &bass_guid)["fingerprint"] == fp.as_str()
            && receipt2["fingerprints"]["patch"] == fp.as_str()
            && receipt2["fingerprints"]["perf"] != receipt["fingerprints"]["perf"],
        format!(
            "edge {}; patch {} -> {}; performance {} -> {}",
            get(&edited, "edge-after-edit"),
            fp,
            inst(&list2, &bass_guid)["fingerprint"],
            receipt["fingerprints"]["perf"],
            receipt2["fingerprints"]["perf"]
        ),
    );
    let (code, stale) = cli.run(
        "rpp check (after the change)",
        &[
            "rpp",
            "check",
            &show(&clips),
            "--performance",
            &show(&file(&b1, "receipt.json")),
        ],
    );
    report.add(
        &scope,
        "check-stale-for-the-performance",
        code == 0
            && stale["stale"] == 12
            && stale["clips"].as_array().is_some_and(|c| {
                c.iter()
                    .all(|x| x["why"] == serde_json::json!(["performance_changed"]))
            })
            && stale["patch_now"]["fingerprint"] == fp.as_str(),
        format!(
            "exit {code}: stale {}, why {:?}, patch now {}",
            stale["stale"],
            stale["clips"].as_array().map(|c| c
                .iter()
                .map(|x| x["why"].to_string())
                .collect::<std::collections::BTreeSet<_>>()),
            stale["patch_now"]["fingerprint"]
        ),
    );
    let (_, old) = cli.run(
        "rpp check (the first receipt)",
        &[
            "rpp",
            "check",
            &show(&clips),
            "--performance",
            &show(&receipt_1),
        ],
    );
    // Lane ENV: the record keeps what the project plays the instance (`played`), so the moved point shows without a
    // new capture: with the receipt from before the change, and with no receipt at all.
    let (_, bare) = cli.run("rpp check (no receipt)", &["rpp", "check", &show(&clips)]);
    let all_perf = |v: &serde_json::Value| {
        v["stale"] == 12
            && v["clips"].as_array().is_some_and(|c| {
                c.iter()
                    .all(|x| x["why"] == serde_json::json!(["performance_changed"]))
            })
    };
    report.add(
        &scope,
        "check-sees-the-change-without-a-capture",
        all_perf(&old) && all_perf(&bare) && old["played_now"]["fingerprint"] != au["played"]["fingerprint"],
        format!(
            "with the first receipt: fresh {}, stale {}; with none: fresh {}, stale {}; played {} -> {}",
            old["fresh"],
            old["stale"],
            bare["fresh"],
            bare["stale"],
            au["played"]["fingerprint"],
            old["played_now"]["fingerprint"]
        ),
    );

    // 11. The chosen candidate applied to a copy of the changed project, with the export's fingerprint.
    let (code, ap) = cli.run(
        "rpp apply (bass)",
        &[
            "rpp",
            "apply",
            &p,
            &show(&edge),
            "--fx",
            &bass_guid,
            "--fingerprint",
            &fp,
        ],
    );
    let applied_fp = ap["fingerprint"].as_str().unwrap_or_default().to_owned();
    report.add(
        &scope,
        "apply-verified",
        code == 0 && ap["verified"] == true && ap["fingerprint_before"] == fp.as_str(),
        format!(
            "exit {code} {} {}: {} -> {}",
            ap["error"], ap["message"], ap["fingerprint_before"], applied_fp
        ),
    );

    // 12. The lead, the short way: its capture, a candidate on its hidden kinds, heard in the song, applied to the copy.
    let lreceipt = read_json(&file(&l1, "receipt.json"));
    let lpassage = w("lead-passage.wav");
    let lead_patch = w("lead.patch.json");
    let lead_cand = w("lead-pressed.patch.json");
    let (c1, lex) = cli.run(
        "rpp export (lead)",
        &[
            "rpp",
            "export",
            &p,
            "--fx",
            &lead_guid,
            "--out",
            &show(&lead_patch),
        ],
    );
    let lfp = lex["fingerprint"].as_str().unwrap_or_default().to_owned();
    let (c2, _) = cli.run(
        "render the lead's capture",
        &[
            "render",
            &show(&lead_patch),
            "--perf",
            &show(&file(&l1, "perf.json")),
            "--out",
            &show(&lpassage),
        ],
    );
    let (c3, _) = cli.run(
        "apply (lead)",
        &[
            "apply",
            &show(&lead_patch),
            "--set",
            "glottis1.rd=0.6",
            "--set",
            "vocal1.resonance=70",
            "--out",
            &show(&lead_cand),
        ],
    );
    let lclips = w("lead-clips");
    let (c4, la) = cli.run(
        "rpp audition (lead: track, mix)",
        &[
            "rpp",
            "audition",
            &p,
            &show(&lead_cand),
            "--labels",
            "pressed",
            "--performance",
            &show(&file(&l1, "receipt.json")),
            "--reaper-command",
            &super::rpp_audition::template(sb, &format!("{tag}-song-lead-reaper"))?,
            "--out",
            &show(&lclips),
        ],
    );
    report.add(
        &scope,
        "lead-capture-and-audition",
        c1 == 0
            && c2 == 0
            && c3 == 0
            && c4 == 0
            && lfp == lreceipt["fingerprints"]["patch"].as_str().unwrap_or("-")
            && la["clips"].as_array().is_some_and(|a| a.len() == 4)
            && la["instance"]["fx_guid"] == lead_guid,
        format!(
            "exits {c1} {c2} {c3} {c4} {}; fingerprint {lfp} (receipt {}); {} clips",
            la["error"],
            lreceipt["fingerprints"]["patch"],
            la["clips"].as_array().map_or(0, Vec::len)
        ),
    );
    same_as_capture(
        report,
        &scope,
        "reaper-lead-is-the-capture",
        &render_of(&la, "baseline track"),
        &lpassage,
        f(&lreceipt["window"]["dur_s"]),
    );
    let copy = project.with_file_name(format!("song-{tag}.enth.rpp"));
    let both = project.with_file_name(format!("song-{tag}.both.rpp"));
    let (code, lap) = cli.run(
        "rpp apply (lead, on the copy)",
        &[
            "rpp",
            "apply",
            &show(&copy),
            &show(&lead_cand),
            "--fx",
            &lead_guid,
            "--fingerprint",
            &lfp,
            "--out",
            &show(&both),
        ],
    );
    let lead_applied = lap["fingerprint"].as_str().unwrap_or_default().to_owned();
    report.add(
        &scope,
        "lead-apply-verified",
        code == 0 && lap["verified"] == true,
        format!(
            "exit {code} {}: {} -> {lead_applied}",
            lap["error"], lap["fingerprint_before"]
        ),
    );

    // 13. Both copies reopened in REAPER: the candidates are in, the musician's change and everything else are not touched.
    let mut ex2 = extra.clone();
    ex2.push(("ENTH_SONG_COPY", show(&both)));
    let reopened = run_script(sb, report, format, "song-roundtrip", "song", "reopen", &ex2);
    let same = |k: &str| get(&built, &format!("built-{k}")) == get(&reopened, &format!("copy-{k}"));
    let untouched = [
        "items-bass notes",
        "items-bass",
        "items-lead",
        "items-singer",
        "items-drums",
        "chain-bass",
        "chain-lead",
        "chain-master",
        "sends-bass notes",
        "macro2-bass",
        "macro1-lead",
    ];
    let changed: Vec<&str> = untouched.iter().copied().filter(|k| !same(k)).collect();
    report.add(
        &scope,
        "reopen-candidates-in",
        get(&reopened, "copy-fingerprint-bass") == applied_fp
            && get(&reopened, "copy-fingerprint-lead") == lead_applied,
        format!(
            "bass {} (applied {applied_fp}), lead {} (applied {lead_applied})",
            get(&reopened, "copy-fingerprint-bass"),
            get(&reopened, "copy-fingerprint-lead")
        ),
    );
    report.add(
        &scope,
        "reopen-last-change-kept",
        get(&reopened, "copy-macro1-bass") == get(&edited, "edge-after-edit")
            && get(&reopened, "copy-macro1-bass").contains(EDGE_EDITED),
        format!("Edge: {}", get(&reopened, "copy-macro1-bass")),
    );
    report.add(
        &scope,
        "reopen-rest-untouched",
        changed.is_empty() && !get(&reopened, "copy-items-singer").is_empty(),
        if changed.is_empty() {
            format!(
                "items, chains, sends and envelopes as built: singer {}, drums {}",
                get(&reopened, "copy-items-singer"),
                get(&reopened, "copy-items-drums")
            )
        } else {
            changed
                .iter()
                .map(|k| {
                    format!(
                        "{k}: {} -> {}",
                        get(&built, &format!("built-{k}")),
                        get(&reopened, &format!("copy-{k}"))
                    )
                })
                .collect::<Vec<_>>()
                .join("; ")
        },
    );

    // 14. Live: the candidate put in the exchange folder as the bass's patch file, "enth: apply patch", one undo.
    let _ = std::fs::copy(&edge, file(&b1, "patch.json"));
    let mut ex3 = extra.clone();
    ex3.push(("ENTH_SONG_CANDIDATE_FP", applied_fp.clone()));
    let live = run_script(sb, report, format, "song-roundtrip", "song", "live", &ex3);
    report.add(
        &scope,
        "live-apply-and-undo",
        get(&live, "live-after") == applied_fp
            && get(&live, "live-undone") == fp
            && get(&live, "live-edge-after") == get(&live, "live-edge-before"),
        format!(
            "{} -> {} -> undo {}; Edge kept: {}",
            get(&live, "live-before"),
            get(&live, "live-after"),
            get(&live, "live-undone"),
            get(&live, "live-edge-after")
        ),
    );
    let (code, ck) = cli.run(
        "rpp check --exchange (after the live apply)",
        &[
            "rpp",
            "check",
            &show(&clips),
            "--exchange",
            &show(&file(&b1, "exchange.json")),
        ],
    );
    let now: Vec<String> = ck["clips"]
        .as_array()
        .map(|c| {
            c.iter()
                .filter(|x| x["is_patch_now"] == true)
                .map(|x| x["label"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default();
    // Lane ENV: the apply action watches the instance after the apply, so the undo is in the record.
    report.add(
        &scope,
        "exchange-record-after-undo",
        code == 0
            && ck["patch_now"]["event"] == "undone"
            && ck["patch_now"]["fingerprint"] == fp.as_str()
            && now.len() == 3
            && now.iter().all(|l| l.starts_with("baseline")),
        format!(
            "exit {code}: the record says {} {} ({}), clips it calls the instance's sound now: {now:?}; in REAPER: {}",
            ck["patch_now"]["event"],
            ck["patch_now"]["applied"],
            ck["patch_now"]["fingerprint"],
            get(&live, "live-record-event")
        ),
    );

    // 15-16. The gesture's Edge curve written into REAPER (lane ENV): offline into a copy, then live, one undo.
    super::song_automate::run(
        sb,
        report,
        format,
        &mut cli,
        &super::song_automate::Song {
            scope: &scope,
            project: &p,
            bass_guid: &bass_guid,
            capture: &b1,
            gesture: &g.join("gesture.perf.json"),
            work: &work,
            extra: &extra,
            built: &built,
        },
    );

    // The timing table.
    let mut rows: Vec<String> = cli
        .times
        .iter()
        .map(|(s, t)| format!("{s} {t:.2} s"))
        .collect();
    report.info(&scope, "timing", rows.join("; "));
    let mut slow = cli.times.clone();
    slow.sort_by(|a, b| b.1.total_cmp(&a.1));
    rows = slow
        .iter()
        .take(3)
        .map(|(s, t)| format!("{s} {t:.2} s"))
        .collect();
    report.info(&scope, "slowest", rows.join("; "));
    Ok(())
}
