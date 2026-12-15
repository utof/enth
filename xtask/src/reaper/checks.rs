//! What the xtask checks after a script ran: the saved state a script dumped, and the audio REAPER rendered. The
//! scripts check what they can see from inside REAPER (parameters, windows, undo); these checks need the plugin's
//! state decoded or the render read.

use std::collections::BTreeMap;
use std::path::Path;

use super::audio::{NoteSides, Notes, Wav, compare_levels, median_at};
use super::chunk::Saved;
use super::{Format, Report, Sandbox};

fn near(a: Option<f64>, want: f64, tolerance: f64) -> bool {
    a.is_some_and(|a| (a - want).abs() <= tolerance)
}

/// The first byte where two texts differ, with a little context, for a failure message.
fn first_difference(a: &str, b: &str) -> String {
    let at = a
        .bytes()
        .zip(b.bytes())
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let around = |s: &str| {
        let from = at.saturating_sub(20);
        s.get(from..(at + 20).min(s.len()))
            .unwrap_or_default()
            .to_owned()
    };
    format!(
        "first difference at byte {at} ({} against {} bytes): …{}… against …{}…",
        a.len(),
        b.len(),
        around(a),
        around(b)
    )
}

/// `filter1.cutoff` of a patch whose slot 1 drives it, at host value `norm` on its log scale from 20 Hz to 20 kHz.
fn cutoff_at(norm: f64) -> f64 {
    20.0 * (20_000.0_f64 / 20.0).powf(norm)
}

// ---- state-create and state-reload -----------------------------------------------------------------------------

/// Decodes the plugin state REAPER saved before and after the reload and compares the values and the patch.
pub fn state(sb: &Sandbox, report: &mut Report, format: Format) {
    let scope = format!("{}/state-reload", format.tag());
    let (created, reloaded) = match (
        Saved::read(&sb.out, format, "create"),
        Saved::read(&sb.out, format, "reload"),
    ) {
        (Ok(a), Ok(b)) => (a.0, b.0),
        (a, b) => {
            let why = a.err().or(b.err()).unwrap_or_default();
            report.add(&scope, "state-decoded", false, why);
            return;
        }
    };
    let param = |state: &serde_json::Value, id: &str| state["params"][id]["f32"].as_f64();
    for (state, name) in [(&created, "saved"), (&reloaded, "reloaded")] {
        let (m, s) = (param(state, "macro_1"), param(state, "slot_1"));
        report.add(
            &scope,
            &format!("{name}-state-values"),
            near(m, 0.7, 0.002) && near(s, 0.3, 0.002),
            format!("macro_1 = {m:?}, slot_1 = {s:?}"),
        );
    }
    product_state(report, &scope, &created, &reloaded);
}

/// The product's saved state: the patch loaded in `state-create` came back byte for byte after the reload in a new
/// process, and the host's values set before the save were folded into it (macro 1 = 0.7; slot 1's target,
/// `filter1.cutoff`, at `from_norm(0.3)` = about 159 Hz on its 20 Hz to 20 kHz log scale).
fn product_state(
    report: &mut Report,
    scope: &str,
    created: &serde_json::Value,
    reloaded: &serde_json::Value,
) {
    let patch = |state: &serde_json::Value| -> Option<(String, serde_json::Value)> {
        let text = state["fields"]["patch"].as_str()?.to_owned();
        let value = serde_json::from_str(&text).ok()?;
        Some((text, value))
    };
    let (Some((before, p)), Some((after, _))) = (patch(created), patch(reloaded)) else {
        report.add(
            scope,
            "patch-blob-restored",
            false,
            "no enth patch in the saved state",
        );
        return;
    };
    let name = p["meta"]["name"].as_str().unwrap_or_default();
    report.add(
        scope,
        "patch-blob-restored",
        before == after && name == "reaper-test state" && p["slots"]["64"] == "filter1.resonance",
        format!(
            "{name:?}, {} bytes, identical after reload: {}",
            before.len(),
            before == after
        ),
    );
    let macro1 = p["macros"][0]["value"].as_f64();
    let cutoff = p["voice_fx"][0]["params"]["cutoff"].as_f64();
    report.add(
        scope,
        "patch-folds-host-values",
        near(macro1, 0.7, 0.002) && cutoff.is_some_and(|c| (150.0..170.0).contains(&c)),
        format!(
            "in the saved patch: macro 1 = {macro1:?}, filter1.cutoff (slot 1) = {cutoff:?} Hz"
        ),
    );
    let instance = created["fields"]["enth"].as_str().unwrap_or_default();
    report.add(
        scope,
        "instance-state-saved",
        instance.starts_with(r#"{"schema":"enth.plugin-state/1""#),
        instance.to_owned(),
    );
}

// ---- patch-roundtrip ---------------------------------------------------------------------------------------------

/// The patch `roundtrip.lua` loaded came back byte for byte from the first save, from the reload in a new process and
/// from the reload of the project that process saved. `fixture` is the patch file, in the plugin's own serialisation
/// (the plugin saves exactly `Patch::to_json()`), so a plugin that changes the patch on a load or a save shows here.
pub fn roundtrip(out: &Path, report: &mut Report, format: Format, fixture: &str) {
    let scope = format!("{}/patch-roundtrip", format.tag());
    let labels = ["roundtrip-create", "roundtrip-reload1", "roundtrip-reload2"];
    let mut states = Vec::new();
    for label in labels {
        match Saved::read(out, format, label) {
            Ok(saved) => states.push(saved),
            Err(why) => {
                report.add(&scope, "state-decoded", false, why);
                return;
            }
        }
    }
    let texts: Vec<&str> = states
        .iter()
        .map(|s| s.patch_text().unwrap_or_default())
        .collect();
    let want = fixture.trim_end();
    let mut identical = |name: &str, a: &str, b: &str, what: &str| {
        let ok = !a.is_empty() && a == b;
        let detail = if ok {
            format!("{what}: {} bytes, identical", a.len())
        } else {
            format!("{what}: {}", first_difference(a, b))
        };
        report.add(&scope, name, ok, detail);
    };
    identical(
        "patch-saved-as-loaded",
        texts[0],
        want,
        "the first save against the patch file (regenerate the file from the first save if the patch format changed on purpose)",
    );
    identical(
        "patch-survives-reload",
        texts[0],
        texts[1],
        "reload in a new process",
    );
    identical(
        "patch-survives-second-reload",
        texts[1],
        texts[2],
        "reload of the re-saved project",
    );
    let instance_same = states
        .iter()
        .all(|s| s.instance_text() == states[0].instance_text());
    report.add(
        &scope,
        "instance-state-survives",
        instance_same && states[0].instance_text().starts_with("{\"schema\""),
        states[0].instance_text().to_owned(),
    );
    let params_same = states
        .iter()
        .all(|s| s.0["params"] == states[0].0["params"]);
    let count = states[0].0["params"]
        .as_object()
        .map_or(0, serde_json::Map::len);
    report.add(
        &scope,
        "params-survive",
        params_same && count > 0,
        format!("{count} saved parameters, the same in all three saves"),
    );
    let patch = states[0].patch().unwrap_or_default();
    let len = |section: &str| patch[section].as_array().map_or(0, Vec::len);
    let facts = format!(
        "{:?}: {} generators, {} voice effects, {} effects, {} modulators, {} routes, macro 1 named {:?}, slot 64 = {}",
        patch["meta"]["name"].as_str().unwrap_or_default(),
        len("generators"),
        len("voice_fx"),
        len("fx"),
        len("modulators"),
        len("routes"),
        patch["macros"][0]["name"].as_str().unwrap_or_default(),
        patch["slots"]["64"]
    );
    report.add(
        &scope,
        "patch-is-not-default",
        patch["meta"]["name"] == "reaper-test roundtrip"
            && len("generators") == 3
            && len("voice_fx") == 2
            && len("fx") == 2
            && len("modulators") == 4
            && len("routes") == 4
            && patch["macros"][0]["name"] == "Bright"
            && patch["slots"]["64"] == "reverb1.wet",
        facts,
    );
}

// ---- two-instances -----------------------------------------------------------------------------------------------

/// Two instances each came back with their own patch and values, before and after the reload in a new process.
pub fn two_instances(out: &Path, report: &mut Report, format: Format) {
    let scope = format!("{}/two-instances", format.tag());
    let mut states = BTreeMap::new();
    for label in [
        "two-a-create",
        "two-b-create",
        "two-a-reload",
        "two-b-reload",
    ] {
        match Saved::read(out, format, label) {
            Ok(saved) => {
                states.insert(label, saved);
            }
            Err(why) => {
                report.add(&scope, "state-decoded", false, why);
                return;
            }
        }
    }
    // Instance A: patch "reaper-test state", macro 1 = 0.2, slot 1 = 0.1; instance B: patch "reaper-test roundtrip",
    // macro 1 = 0.9, slot 1 = 0.8. Both patches drive slot 1 to `filter1.cutoff`.
    let want = [
        ("a", "reaper-test state", 0.2, 0.1),
        ("b", "reaper-test roundtrip", 0.9, 0.8),
    ];
    for (instance, name, macro1, slot1) in want {
        for phase in ["create", "reload"] {
            let saved = &states[format!("two-{instance}-{phase}").as_str()];
            let patch = saved.patch().unwrap_or_default();
            let cutoff = patch["voice_fx"][0]["params"]["cutoff"].as_f64();
            let want_cutoff = cutoff_at(slot1);
            report.add(
                &scope,
                &format!("instance-{instance}-{phase}"),
                patch["meta"]["name"] == name
                    && near(saved.param("macro_1"), macro1, 0.002)
                    && near(saved.param("slot_1"), slot1, 0.002)
                    && near(patch["macros"][0]["value"].as_f64(), macro1, 0.002)
                    && cutoff.is_some_and(|c| (c - want_cutoff).abs() < 0.02 * want_cutoff),
                format!(
                    "{:?}, macro_1 = {:?}, slot_1 = {:?}, patch macro 1 = {:?}, cutoff = {cutoff:?} Hz (want {want_cutoff:.1})",
                    patch["meta"]["name"].as_str().unwrap_or_default(),
                    saved.param("macro_1"),
                    saved.param("slot_1"),
                    patch["macros"][0]["value"].as_f64()
                ),
            );
        }
        let (created, reloaded) = (
            &states[format!("two-{instance}-create").as_str()],
            &states[format!("two-{instance}-reload").as_str()],
        );
        let same = created.patch_text() == reloaded.patch_text()
            && created.0["params"] == reloaded.0["params"];
        report.add(
            &scope,
            &format!("instance-{instance}-survives-reload"),
            same,
            "the patch text and the parameters are identical after the reload".to_owned(),
        );
    }
    report.add(
        &scope,
        "instances-differ",
        states["two-a-create"].patch_text() != states["two-b-create"].patch_text(),
        "the two instances hold different patches".to_owned(),
    );
}

// ---- rendered audio ------------------------------------------------------------------------------------------------

fn load_render(
    out: &Path,
    report: &mut Report,
    scope: &str,
    name: &str,
    min_seconds: f64,
) -> Option<Wav> {
    let path = out.join(name);
    let wav = match Wav::read(&path) {
        Ok(wav) => wav,
        Err(e) => {
            report.add(scope, "render-readable", false, e);
            return None;
        }
    };
    report.add(
        scope,
        "render-finite",
        wav.finite(),
        format!("{} frames at {} Hz", wav.left.len(), wav.rate),
    );
    if wav.seconds() < min_seconds {
        report.add(
            scope,
            "render-length",
            false,
            format!("{:.2} s, want at least {min_seconds} s", wav.seconds()),
        );
        return None;
    }
    Some(wav)
}

/// How many notes `render.lua` plays, and the groups the ramps are measured over. The notes alternate between two
/// pitches (48 and 55), which differ in brightness, so a group is made of the even notes (pitch 48) only: three of them,
/// so its median survives one note that REAPER's offline render dropped. `EARLY` and `LATE` are in the first ramp
/// (0-2 s) with `MID` between them; `BEFORE` and `AFTER` are in the second (2-4 s). The first two notes are never
/// measured: the offline render restarts the plugin about 30 ms in. Note n starts at n/8 s.
pub const NOTES: usize = 32;
const EARLY: [usize; 3] = [2, 4, 6];
const MID: [usize; 3] = [8, 10, 12];
const LATE: [usize; 3] = [14, 16, 18];
const BEFORE: [usize; 3] = [18, 20, 22];
const RAMP_START: [usize; 3] = [16, 18, 20];
const AFTER: [usize; 3] = [26, 28, 30];

/// `slot-automation`: slot 1 (the cutoff) ramped 0 to 1 over 0-2 s and made the sound brighter; slot 64 (osc1's level)
/// ramped 1 to 0.25 over 2-4 s and made it quieter, with the brightness unchanged.
pub fn slot_automation(out: &Path, report: &mut Report, format: Format) {
    let scope = format!("{}/slot-automation", format.tag());
    let Some(wav) = load_render(
        out,
        report,
        &scope,
        &format!("render-slot-{}.wav", format.tag()),
        4.0,
    ) else {
        return;
    };
    let notes = Notes::measure(&wav, NOTES);
    let r = |g: [usize; 3]| median_at(&notes.roughness, &g);
    let l = |g: [usize; 3]| median_at(&notes.rms, &g);
    let (early, mid, late) = (r(EARLY), r(MID), r(LATE));
    report.add(
        &scope,
        "slot-1-gets-brighter",
        early > 0.0 && late > 2.0 * early,
        format!("brightness {early:.4} at notes 2-6 (0.25-0.75 s) -> {late:.4} at notes 14-18 (1.75-2.25 s)"),
    );
    report.add(
        &scope,
        "slot-1-rises-steadily",
        early < mid && mid < late,
        format!("brightness {early:.4} -> {mid:.4} at notes 8-12 (1.0-1.5 s) -> {late:.4}"),
    );
    let (loud_before, loud_after) = (l(BEFORE), l(AFTER));
    report.add(
        &scope,
        "slot-64-gets-quieter",
        loud_before > 0.0 && loud_after < 0.75 * loud_before,
        format!("level {loud_before:.4} at notes 18-22 (2.25-2.75 s) -> {loud_after:.4} at notes 26-30 (3.25-3.75 s)"),
    );
    let (bright_before, bright_after) = (r(BEFORE), r(AFTER));
    report.add(
        &scope,
        "slot-64-leaves-brightness",
        bright_before > 0.0 && (0.8..1.25).contains(&(bright_after / bright_before)),
        format!("brightness {bright_before:.4} -> {bright_after:.4} while the level ramps"),
    );
}

/// A lane on slot 64 that never moves (0.25 for the whole render, where the patch says 1): is it applied? The plugin
/// takes the host's values at activation as its baseline and plays the patch until the host moves one, and REAPER's
/// offline render reactivates a CLAP plugin early with the lane's value already set, so CLAP plays the patch's level
/// (about 0.41) and VST3 the lane's (about 0.10). `known_gap` turns the CLAP result into an `info` row instead of a
/// failure; `reaper.rs` holds the switch.
pub fn flat_lane(out: &Path, report: &mut Report, format: Format, known_gap: bool) {
    let scope = format!("{}/slot-automation", format.tag());
    let Some(wav) = load_render(
        out,
        report,
        &scope,
        &format!("render-flat-{}.wav", format.tag()),
        4.0,
    ) else {
        return;
    };
    let notes = Notes::measure(&wav, NOTES);
    let level = median_at(&notes.rms, &[8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28]);
    let applied = level < 0.25;
    let detail = format!(
        "a lane held at 0.25 on slot 64 (osc1's level) sounds at level {level:.3}; {}",
        if applied {
            "the lane's 25 % plays (the patch's 100 % would be about 0.41)"
        } else {
            "the patch's 100 % plays instead of the lane's 25 % (the lane would be about 0.10)"
        }
    );
    if applied {
        report.add(&scope, "slot-flat-lane-applied", true, detail);
    } else if known_gap && format == Format::Clap {
        report.info(
            &scope,
            "slot-flat-lane-applied",
            format!("{detail}: KNOWN GAP in an offline render, a lane that never moves is ignored by CLAP until it moves"),
        );
    } else {
        report.add(&scope, "slot-flat-lane-applied", false, detail);
    }
}

/// `macro-automation`: macro 1 (osc1's level) ramped 0 to 1 over 0-2 s and made the sound louder, with the brightness
/// unchanged; macro 8 (the cutoff) ramped 0 to 1 over 2-4 s and made it brighter.
pub fn macro_automation(out: &Path, report: &mut Report, format: Format) {
    let scope = format!("{}/macro-automation", format.tag());
    let Some(wav) = load_render(
        out,
        report,
        &scope,
        &format!("render-macro-{}.wav", format.tag()),
        4.0,
    ) else {
        return;
    };
    let notes = Notes::measure(&wav, NOTES);
    let r = |g: [usize; 3]| median_at(&notes.roughness, &g);
    let l = |g: [usize; 3]| median_at(&notes.rms, &g);
    let (loud_early, loud_late) = (l(EARLY), l(LATE));
    report.add(
        &scope,
        "macro-1-gets-louder",
        loud_early > 0.0 && loud_late > 3.0 * loud_early,
        format!(
            "level {loud_early:.4} at notes 2-6 (0.25-0.75 s) -> {loud_late:.4} at notes 14-18 (1.75-2.25 s)"
        ),
    );
    let (bright_early, bright_late) = (r(EARLY), r(LATE));
    report.add(
        &scope,
        "macro-1-leaves-brightness",
        bright_early > 0.0 && (0.75..1.33).contains(&(bright_late / bright_early)),
        format!("brightness {bright_early:.4} -> {bright_late:.4} while the level ramps"),
    );
    let (before, after) = (r(RAMP_START), r(AFTER));
    report.add(
        &scope,
        "macro-8-gets-brighter",
        before > 0.0 && after > 2.0 * before,
        format!(
            "brightness {before:.4} at notes 16-20 (2.0-2.5 s) -> {after:.4} at notes 26-30 (3.25-3.75 s)"
        ),
    );
}

/// A second offline render of the `macro-automation` project is the same audio as the first from note 2 (0.25 s) on,
/// sample for sample. REAPER restarted a CLAP plugin about 30 ms (wall clock) into every offline render until the
/// fork's patch 9: the render went on with a fresh instance from a point that depended on the render's speed, so the
/// note sounding there was cut somewhere else each time (the `macro-1-gets-louder` flake when the cut reached the late
/// notes). The first two notes are left out, like everywhere here: REAPER's pre-roll before the render's reset
/// varies, and the first note's start differed in 2 of 8 otherwise identical renders.
pub fn render_repeatable(report: &mut Report, format: Format, first: &Path, second: &Path) {
    let scope = format!("{}/macro-automation", format.tag());
    let (a, b) = match (Wav::read(first), Wav::read(second)) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            report.add(
                &scope,
                "render-repeatable",
                false,
                a.err().or(b.err()).unwrap_or_default(),
            );
            return;
        }
    };
    let from = (0.25 * f64::from(a.rate)) as usize;
    let differ = |x: &[f32], y: &[f32], range: std::ops::Range<usize>| {
        range
            .filter(|&i| x.get(i).map(|v| v.to_bits()) != y.get(i).map(|v| v.to_bits()))
            .collect::<Vec<usize>>()
    };
    let len = a.left.len().max(b.left.len());
    let mut late = differ(&a.left, &b.left, from..len);
    late.extend(differ(&a.right, &b.right, from..len));
    late.sort_unstable();
    let early = differ(&a.left, &b.left, 0..from.min(len)).len();
    let seconds = |i: usize| i as f64 / f64::from(a.rate);
    report.add(
        &scope,
        "render-repeatable",
        a.rate == b.rate && late.is_empty(),
        if late.is_empty() {
            format!(
                "two offline renders of the project are the same from 0.25 s on ({} frames; {early} samples differ before)",
                a.left.len()
            )
        } else {
            format!(
                "two offline renders differ in {} samples from {:.3} s on ({} and {} frames)",
                late.len(),
                seconds(late[0]),
                a.left.len(),
                b.left.len()
            )
        },
    );
}

/// `mod-wheel`: MIDI CC 1 in the project's MIDI item goes from 0 to 127 at 2 s, and the patch routes the mod wheel to
/// osc1's level at -100 %, so the notes after 2 s are silent. Wheel down: notes 8-12 (1.0-1.5 s); wheel up: notes 22-26
/// (2.75-3.25 s). VST3 delivers a CC only through the parameter `IMidiMapping` maps it to (the plugin maps CC 1 alone,
/// fork patch 7); CLAP gets it as a MIDI event.
pub fn mod_wheel(out: &Path, report: &mut Report, format: Format) {
    let scope = format!("{}/mod-wheel", format.tag());
    let Some(wav) = load_render(
        out,
        report,
        &scope,
        &format!("render-wheel-{}.wav", format.tag()),
        4.0,
    ) else {
        return;
    };
    let notes = Notes::measure(&wav, NOTES);
    let (down, up) = (
        median_at(&notes.rms, &[8, 10, 12]),
        median_at(&notes.rms, &[22, 24, 26]),
    );
    report.add(
        &scope,
        "wheel-turns-the-level-down",
        down > 0.01 && up < 0.1 * down,
        format!(
            "level {down:.4} with the wheel down (1.0-1.5 s) -> {up:.4} with it up (2.75-3.25 s)"
        ),
    );
}

// ---- pitch-bend (lane PB) ------------------------------------------------------------------------------------------

/// What `pitch.lua`'s bends mean at the plugin's default range of 2 semitones, in cents: 12288 is
/// `4096 / 8191 * 2` semitones, 0 is exactly -2.
const BEND_UP_CENTS: f64 = 4096.0 / 8191.0 * 200.0;
const BEND_DOWN_CENTS: f64 = -200.0;
/// A3, the key every note of `pitch.lua` plays.
const A3_HZ: f64 = 220.0;

/// The median cents of the notes `at` that sounded.
fn median_cents(cents: &[Option<f64>], at: &[usize]) -> Option<f64> {
    let mut part: Vec<f64> = at
        .iter()
        .filter_map(|&i| cents.get(i).copied().flatten())
        .collect();
    part.sort_by(f64::total_cmp);
    (!part.is_empty()).then(|| part[part.len() / 2])
}

/// `pitch-bend`: the notes of the first render play at the centre, +1 semitone after 1 s, -2 after 2 s and the centre
/// again after 3 s; the render of the reopened project does the same; the mid-phrase render (2.5-3.0 s) plays -2: REAPER
/// 7.82 chases the bend set at 2 s, and the plugin's transport-start reset comes before the host's events, so the chased
/// value wins.
pub fn pitch_bend(out: &Path, report: &mut Report, format: Format) {
    let scope = format!("{}/pitch-bend", format.tag());
    let tag = format.tag();
    let groups: [(&str, [usize; 3], f64); 4] = [
        ("centre", [2, 4, 6], 0.0),
        ("up", [10, 12, 14], BEND_UP_CENTS),
        ("down", [18, 20, 22], BEND_DOWN_CENTS),
        ("back", [26, 28, 30], 0.0),
    ];
    for (render, name) in [("a", "bends-follow-the-midi"), ("b", "bends-after-reopen")] {
        let Some(wav) = load_render(
            out,
            report,
            &scope,
            &format!("render-pitch-{tag}-{render}.wav"),
            4.0,
        ) else {
            continue;
        };
        let cents = Notes::cents(&wav, NOTES, A3_HZ);
        let mut ok = true;
        let mut detail = Vec::new();
        for (label, at, want) in groups {
            let got = median_cents(&cents, &at);
            ok &= got.is_some_and(|c| (c - want).abs() < 2.0);
            detail.push(match got {
                Some(c) => format!("{label} {c:+.2} ct (want {want:+.2})"),
                None => format!("{label} silent"),
            });
        }
        report.add(&scope, name, ok, detail.join(", "));
    }
    // From mid-phrase: notes 1-3 of the 0.5 s render (2.625-2.875 s of the project), under the -2 semitones set at 2 s.
    let Some(wav) = load_render(
        out,
        report,
        &scope,
        &format!("render-pitch-{tag}-mid.wav"),
        0.45,
    ) else {
        return;
    };
    let cents = Notes::cents(&wav, 4, A3_HZ);
    let got = median_cents(&cents, &[1, 2, 3]);
    let chased = got.is_some_and(|c| (c - BEND_DOWN_CENTS).abs() < 2.0);
    let detail = match got {
        Some(c) if chased => format!(
            "{c:+.2} ct: REAPER chases the bend set at 2 s into a render that starts at 2.5 s"
        ),
        Some(c) => format!(
            "{c:+.2} ct, want {BEND_DOWN_CENTS:+.2}: the bend REAPER chases into a render that starts at 2.5 s is lost \
             (it chased in REAPER 7.82; did the plugin's transport-start reset move after the host's events?)"
        ),
        None => "the notes are silent".to_owned(),
    };
    report.add(&scope, "mid-phrase-bend", chased, detail);
}

// ---- mpe (lane MPE) -------------------------------------------------------------------------------------------------

/// What `mpe.lua`'s member bends (8192, 8064, 7936, 7680 on channels 2 to 5; note i plays on channel 2 + i mod 4) mean
/// at MPE's member range of 48 semitones, in cents.
const MPE_MEMBER_CENTS: [f64; 4] = [0.0, -75.0, -150.0, -300.0];
/// The same bends on plain channels at the default range of 2 (VST3, where the MCM never arrives).
const MPE_PLAIN_CENTS: [f64; 4] = [0.0, -3.125, -6.25, -12.5];
/// Channel 3's pressure (127) turns osc1's level down by 50 %: its notes' level over channel 2's.
const MPE_PRESSED_LEVEL: f64 = 0.5;
/// Channel 4's CC 74 (127, timbre +1) pans by +50 %: the constant-power pan's right over left, `tan(3π/8)`.
const MPE_TIMBRE_PAN: f64 = 2.414_213_562_373_095;
/// The notes `mpe.lua` measures per member channel `k` (0 to 3): three before the master's bend at 2 s, from the
/// fifth note on (the member values arrive at 0.365 s), and three after it.
fn mpe_groups(k: usize) -> ([usize; 3], [usize; 3]) {
    ([4 + k, 8 + k, 12 + k], [20 + k, 24 + k, 28 + k])
}

fn median_of(
    notes: &[NoteSides],
    at: &[usize],
    f: impl Fn(&NoteSides) -> Option<f64>,
) -> Option<f64> {
    let mut part: Vec<f64> = at
        .iter()
        .filter_map(|&i| notes.get(i).and_then(&f))
        .collect();
    part.sort_by(f64::total_cmp);
    (!part.is_empty()).then(|| part[part.len() / 2])
}

fn ratio_near(got: Option<f64>, want: f64, tolerance: f64) -> bool {
    got.is_some_and(|g| (g / want - 1.0).abs() < tolerance)
}

/// One MPE render judged: every channel's pitch before and after the master's bend, the pressed channel's level and
/// the timbre channel's pan. `member` is the cents each channel's own bend means, `master` what the master's adds.
fn mpe_render(
    report: &mut Report,
    scope: &str,
    name: &str,
    notes: &[NoteSides],
    member: [f64; 4],
    master: f64,
) {
    let mut ok = true;
    let mut detail = Vec::new();
    for (k, want) in member.iter().enumerate() {
        let (before, after) = mpe_groups(k);
        for (label, at, want) in [("", before, *want), (" +master", after, want + master)] {
            let got = median_of(notes, &at, |n| n.cents);
            ok &= near(got, want, 2.0);
            detail.push(match got {
                Some(c) => format!("ch{}{label} {c:+.2} ct (want {want:+.2})", k + 2),
                None => format!("ch{}{label} silent", k + 2),
            });
        }
    }
    report.add(scope, &format!("{name}-pitches"), ok, detail.join(", "));
    // A channel's six measured notes, before and after the master's bend (which moves no level).
    let on = |k: usize| {
        let (a, b) = mpe_groups(k);
        [a, b].concat()
    };
    let level = |k: usize| median_of(notes, &on(k), |n| Some(n.left));
    let pan = |k: usize| median_of(notes, &on(k), |n| (n.left > 0.0).then(|| n.right / n.left));
    let (plain, pressed, other) = (level(0), level(1), level(3));
    let pressure = |a: Option<f64>, b: Option<f64>| a.zip(b).map(|(a, b)| a / b);
    let (pressed_ratio, other_ratio) = (pressure(pressed, plain), pressure(other, plain));
    report.add(
        scope,
        &format!("{name}-pressure"),
        ratio_near(pressed_ratio, MPE_PRESSED_LEVEL, 0.05) && ratio_near(other_ratio, 1.0, 0.05),
        format!(
            "channel 3's notes at {:.4} of channel 2's level (want {MPE_PRESSED_LEVEL}), channel 5's at {:.4} (want 1)",
            pressed_ratio.unwrap_or(f64::NAN),
            other_ratio.unwrap_or(f64::NAN)
        ),
    );
    let (bright, centre) = (pan(2), pan(0));
    report.add(
        scope,
        &format!("{name}-timbre"),
        ratio_near(bright, MPE_TIMBRE_PAN, 0.05) && ratio_near(centre, 1.0, 0.05),
        format!(
            "right/left of channel 4's notes {:.4} (want {MPE_TIMBRE_PAN:.4}: CC 74 pans +50 %), of channel 2's {:.4} \
             (want 1)",
            bright.unwrap_or(f64::NAN),
            centre.unwrap_or(f64::NAN)
        ),
    );
}

/// Which reading of a render from mid-item the measured cents match: notes 1 to 3 of the 0.5 s render.
fn chased(got: &[Option<f64>], readings: &[(&str, Vec<f64>)]) -> String {
    let shown: Vec<String> = got
        .iter()
        .map(|c| c.map_or_else(|| "silent".to_owned(), |c| format!("{c:+.2}")))
        .collect();
    let found = readings
        .iter()
        .find(|(_, want)| want.iter().zip(got).all(|(w, g)| near(*g, *w, 2.0)));
    format!(
        "notes 1-3 at {} ct: {}",
        shown.join(" / "),
        found.map_or("none of the expected readings", |(what, _)| what)
    )
}

/// `mpe`: the MPE item plays as MPE says from the saved mode (render a) and after a reopen (render b); with the MCM in
/// the item instead, CLAP plays the same and VST3 plain channels at ±2 (it maps no RPN controller); RPN 0 sets channel
/// 1's range to 12 on CLAP (VST3: the default 2). The renders from mid-item are measurements (stage 0's Q2): what REAPER
/// chases into a render that starts at 2.5 s.
pub fn mpe(out: &Path, report: &mut Report, format: Format) {
    let scope = format!("{}/mpe", format.tag());
    let tag = format.tag();
    let master = BEND_UP_CENTS;
    let load = |report: &mut Report, render: &str, seconds: f64| {
        load_render(
            out,
            report,
            &scope,
            &format!("render-mpe-{tag}-{render}.wav"),
            seconds,
        )
    };
    for (render, name) in [("a", "state"), ("b", "reopened")] {
        if let Some(wav) = load(report, render, 4.0) {
            mpe_render(
                report,
                &scope,
                name,
                &NoteSides::measure(&wav, NOTES, A3_HZ),
                MPE_MEMBER_CENTS,
                master,
            );
        }
    }
    if let Some(wav) = load(report, "mcm", 4.0) {
        let notes = NoteSides::measure(&wav, NOTES, A3_HZ);
        match format {
            Format::Clap => mpe_render(report, &scope, "mcm", &notes, MPE_MEMBER_CENTS, master),
            Format::Vst3 => mpe_render(report, &scope, "mcm-plain", &notes, MPE_PLAIN_CENTS, 0.0),
        }
    }
    // RPN 0 = 12 on channel 1, then a full bend up from 1 s to 3 s: +12 semitones where the RPN arrives, +2 where not.
    let rpn_cents = if format == Format::Clap {
        1200.0
    } else {
        200.0
    };
    if let Some(wav) = load(report, "rpn", 4.0) {
        let cents = Notes::cents(&wav, NOTES, A3_HZ);
        let groups = [
            ("centre", [3, 4, 5], 0.0),
            ("up", [10, 13, 16], rpn_cents),
            ("back", [26, 28, 30], 0.0),
        ];
        let mut ok = true;
        let mut detail = Vec::new();
        for (label, at, want) in groups {
            let got = median_cents(&cents, &at);
            ok &= near(got, want, 2.0);
            detail.push(got.map_or_else(
                || format!("{label} silent"),
                |c| format!("{label} {c:+.2} ct (want {want:+.2})"),
            ));
        }
        report.add(&scope, "rpn-0-range", ok, detail.join(", "));
    }
    // From mid-item: notes 1 to 3 of the render play on channels 3, 4 and 5 (project notes 21 to 23). With the mode in
    // the state, REAPER 7.82's chased bends play as MPE (each member's own plus the master's) and its chased CC 74 pans;
    // it does not chase channel pressure, so the pressed channel plays unpressed until its next pressure message.
    if let Some(wav) = load(report, "mid", 0.45) {
        let notes = NoteSides::measure(&wav, 4, A3_HZ);
        let mut ok = true;
        let mut detail = Vec::new();
        for (i, note) in notes.iter().enumerate().skip(1) {
            let want = MPE_MEMBER_CENTS[i] + master;
            ok &= near(note.cents, want, 2.0);
            detail.push(note.cents.map_or_else(
                || format!("ch{} silent", i + 2),
                |c| format!("ch{} {c:+.2} ct (want {want:+.2})", i + 2),
            ));
        }
        let pan = notes[2].right / notes[2].left.max(f64::MIN_POSITIVE);
        ok &= ratio_near(Some(pan), MPE_TIMBRE_PAN, 0.05);
        detail.push(format!(
            "ch4 right/left {pan:.4} (want {MPE_TIMBRE_PAN:.4})"
        ));
        report.add(&scope, "mid-item-state", ok, detail.join(", "));
        report.info(
            &scope,
            "mid-item-pressure",
            format!(
                "channel 3's level {:.3} of channel 5's (0.5 if REAPER chased its pressure; 7.82 does not)",
                notes[1].left / notes[3].left.max(f64::MIN_POSITIVE)
            ),
        );
    }
    if let Some(wav) = load(report, "mcm-mid", 0.45) {
        let notes = NoteSides::measure(&wav, 4, A3_HZ);
        let got: Vec<Option<f64>> = notes[1..4].iter().map(|n| n.cents).collect();
        let mpe: Vec<f64> = (1..4).map(|k| MPE_MEMBER_CENTS[k] + master).collect();
        let plain: Vec<f64> = MPE_PLAIN_CENTS[1..4].to_vec();
        let reading = chased(
            &got,
            &[
                (
                    "REAPER chases the MCM, the member bends and the master's bend",
                    mpe,
                ),
                (
                    "REAPER chases the bends but not the MCM: plain channels at ±2",
                    plain,
                ),
                ("REAPER chases no bend", vec![0.0; 3]),
            ],
        );
        let level = notes[3].left.max(f64::MIN_POSITIVE);
        report.info(
            &scope,
            "mcm-mid-chase",
            format!(
                "{reading}; channel 3's level {:.3} of channel 5's (pressure chased if 0.5), channel 4's right/left {:.3} \
                 (CC 74 chased if {MPE_TIMBRE_PAN:.3})",
                notes[1].left / level,
                notes[2].right / notes[2].left.max(f64::MIN_POSITIVE)
            ),
        );
    }
    if let Some(wav) = load(report, "rpn-mid", 0.45) {
        let cents = Notes::cents(&wav, 4, A3_HZ);
        let reading = chased(
            &cents[1..4],
            &[
                ("REAPER chases RPN 0 and the bend", vec![1200.0; 3]),
                (
                    "REAPER chases the bend but not RPN 0: the range is 2",
                    vec![200.0; 3],
                ),
                ("REAPER chases no bend", vec![0.0; 3]),
            ],
        );
        report.info(&scope, "rpn-mid-chase", reading);
    }
}

// ---- wt ------------------------------------------------------------------------------------------------------------

/// The notes of `wt.lua` that are measured: the even ones play key 48 (C3) and the odd ones key 55 (G3), from the third
/// note on (the offline render restarts the plugin about 30 ms in, so the first two are never judged). Fifteen notes of a
/// pitch, so the median survives a few that REAPER dropped.
const WT_KEY_48: [usize; 15] = [2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30];
const WT_KEY_55: [usize; 15] = [3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29, 31];

/// What the engine renders for `enth-wt.patch.json` played by `wt.lua`'s notes (`enth render --perf` with the same 32
/// notes at 48 kHz, each note measured over 0.01 to 0.10 s after its start as `Notes::measure` does): the median RMS and
/// the median roughness of the notes of key 48 and of key 55. The plugin renders the same samples as the CLI at every
/// host block size (`cli-equal`), so a host that adds nothing gets these numbers.
///
/// `WT_ROUGHNESS_WITHOUT_ROUTE` is the roughness of the same patch with the audio route removed. The route phase-modulates
/// the wavetable by 1.8 rad, which adds sidebands: the sound is about 40 % rougher with it than without it, so the
/// roughness tells a host that dropped the route (a wavetable alone) from one that kept it.
const WT_LEVEL: [f64; 2] = [0.1719, 0.1741];
const WT_ROUGHNESS: [f64; 2] = [0.0782, 0.1081];
const WT_ROUGHNESS_WITHOUT_ROUTE: [f64; 2] = [0.0554, 0.0751];

/// `wt`: a patch with a wavetable oscillator and an audio route survives the load, a save, a reload in a new process and
/// a second render, and sounds as the engine renders it. `fixture` is the patch file in the plugin's own serialisation.
pub fn wt(out: &Path, report: &mut Report, format: Format, fixture: &str) {
    let scope = format!("{}/wt", format.tag());
    let (created, reloaded) = match (
        Saved::read(out, format, "wt-create"),
        Saved::read(out, format, "wt-reload"),
    ) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            let why = a.err().or(b.err()).unwrap_or_default();
            report.add(&scope, "state-decoded", false, why);
            return;
        }
    };
    let text = |s: &Saved| s.patch_text().unwrap_or_default().to_owned();
    let (before, after, want) = (text(&created), text(&reloaded), fixture.trim_end());
    report.add(
        &scope,
        "patch-saved-as-loaded",
        !before.is_empty() && before == want,
        if before == want {
            format!("{} bytes, identical to the patch file", before.len())
        } else {
            first_difference(&before, want)
        },
    );
    report.add(
        &scope,
        "patch-survives-reload",
        !before.is_empty() && before == after,
        if before == after {
            format!("{} bytes, identical after the reload", before.len())
        } else {
            first_difference(&before, &after)
        },
    );
    let count = created.0["params"]
        .as_object()
        .map_or(0, serde_json::Map::len);
    report.add(
        &scope,
        "params-survive",
        count > 0 && created.0["params"] == reloaded.0["params"],
        format!("{count} saved parameters, the same after the reload"),
    );
    let patch = reloaded.patch().unwrap_or_default();
    let wt = patch["generators"]
        .as_array()
        .and_then(|g| g.iter().find(|g| g["kind"] == "wt"));
    let route = patch["routes"]
        .as_array()
        .and_then(|r| r.iter().find(|r| r["dst"] == "wt1.pm"));
    report.add(
        &scope,
        "wt-and-audio-route-kept",
        wt.is_some_and(|g| g["id"] == "wt1" && g["params"]["table"] == "formant")
            && route.is_some_and(|r| r["src"] == "osc1" && near(r["depth"].as_f64(), 60.0, 1e-9)),
        format!(
            "after the reload: wt {:?}, route {} -> {} at {:?} %",
            wt.map(|g| g["id"].as_str().unwrap_or_default()),
            route.map_or("-", |r| r["src"].as_str().unwrap_or_default()),
            route.map_or("-", |r| r["dst"].as_str().unwrap_or_default()),
            route.and_then(|r| r["depth"].as_f64())
        ),
    );
    let tag = format.tag();
    let mut heard = Vec::new();
    for (label, file) in [
        ("first", format!("render-wt-{tag}.wav")),
        ("reloaded", format!("render-wt-{tag}-reload.wav")),
    ] {
        let Some(wav) = load_render(out, report, &format!("{scope}/{label}"), &file, 4.0) else {
            return;
        };
        let notes = Notes::measure(&wav, NOTES);
        let level = [
            median_at(&notes.rms, &WT_KEY_48),
            median_at(&notes.rms, &WT_KEY_55),
        ];
        let rough = [
            median_at(&notes.roughness, &WT_KEY_48),
            median_at(&notes.roughness, &WT_KEY_55),
        ];
        report.add(
            &scope,
            &format!("wt-sounds-{label}"),
            level.iter().all(|l| *l > 0.01),
            format!("level {:.4} (key 48), {:.4} (key 55)", level[0], level[1]),
        );
        let level_error: Vec<f64> = (0..2).map(|i| level[i] / WT_LEVEL[i] - 1.0).collect();
        report.add(
            &scope,
            &format!("wt-level-is-the-engines-{label}"),
            level_error.iter().all(|e| e.abs() < 0.05),
            format!(
                "level {:.4} and {:.4} against the engine's {:.4} and {:.4} ({:+.1} %, {:+.1} %)",
                level[0],
                level[1],
                WT_LEVEL[0],
                WT_LEVEL[1],
                100.0 * level_error[0],
                100.0 * level_error[1]
            ),
        );
        let rough_error: Vec<f64> = (0..2).map(|i| rough[i] / WT_ROUGHNESS[i] - 1.0).collect();
        let with_route = (0..2).all(|i| {
            (rough[i] - WT_ROUGHNESS[i]).abs() < (rough[i] - WT_ROUGHNESS_WITHOUT_ROUTE[i]).abs()
        });
        report.add(
            &scope,
            &format!("audio-route-is-heard-{label}"),
            with_route && rough_error.iter().all(|e| e.abs() < 0.10),
            format!(
                "roughness {:.4} and {:.4} against the engine's {:.4} and {:.4} with the route ({:+.1} %, {:+.1} %), {:.4} and {:.4} without it",
                rough[0],
                rough[1],
                WT_ROUGHNESS[0],
                WT_ROUGHNESS[1],
                100.0 * rough_error[0],
                100.0 * rough_error[1],
                WT_ROUGHNESS_WITHOUT_ROUTE[0],
                WT_ROUGHNESS_WITHOUT_ROUTE[1]
            ),
        );
        heard.push(notes);
    }
    let (median_difference, outliers) = compare_levels(&heard[0], &heard[1], 2, 0.05);
    report.add(
        &scope,
        "reloaded-project-sounds-the-same",
        median_difference < 0.02 && outliers <= 2,
        format!(
            "notes 3-32 of the two renders differ in level by {:.2} % (median), {outliers} notes by more than 5 %",
            median_difference * 100.0
        ),
    );
}

/// CLAP and VST3 sound the same: the notes' levels agree from the third note on (a dropped note is tolerated, up to
/// two). The first notes are reported, not judged: see the `info` row.
pub fn renders_agree(out: &Path, report: &mut Report, kind: &str, first: Format, second: Format) {
    let scope = "clap+vst3";
    let name = format!("{kind}-render-same-in-both-formats");
    let read = |format: Format| {
        Wav::read(&out.join(format!("render-{kind}-{}.wav", format.tag())))
            .map(|wav| Notes::measure(&wav, NOTES))
    };
    let (a, b) = match (read(first), read(second)) {
        (Ok(a), Ok(b)) => (a, b),
        (a, b) => {
            report.add(scope, &name, false, a.err().or(b.err()).unwrap_or_default());
            return;
        }
    };
    let (median_difference, outliers) = compare_levels(&a, &b, 2, 0.05);
    report.add(
        scope,
        &name,
        median_difference < 0.02 && outliers <= 2,
        format!(
            "the {kind} render's notes 3-32 differ in level by {:.2} % (median), {outliers} notes by more than 5 %",
            median_difference * 100.0
        ),
    );
    report.info(
        scope,
        &format!("{kind}-first-note-level"),
        format!(
            "the first note's level is {:.3} in {} and {:.3} in {}{}",
            a.rms[0],
            first.tag(),
            b.rms[0],
            second.tag(),
            if kind == "slot" && (a.rms[0] - b.rms[0]).abs() > 0.5 * a.rms[0].max(b.rms[0]) {
                ": a lane that starts at the slot's default 0.0 is not applied until it moves (the patch plays meanwhile), by CLAP only"
            } else {
                ""
            }
        ),
    );
}
