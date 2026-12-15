//! `enth asset` (lane TEX, docs/assets.md): add a sound, list, verify, extract, strip, and recover a missing asset by
//! content; every output matches its published type. The sounds are synthesised here (no outside audio).
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::schema::{
    AssetAddOut, AssetExtractOut, AssetListOut, AssetStripOut, AssetVerifyOut, ErrorOut,
};
use enth_patch::asset::AssetId;

/// A synthesised click: a decaying burst of a fixed pseudo-random sequence (an LCG), `len` frames.
fn click(len: usize) -> Vec<i16> {
    let mut x: u32 = 12345;
    (0..len)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16 as i16) / 32768.0;
            let decay = (-(i as f64) / (len as f64 / 6.0)).exp();
            (noise * decay * 24_000.0) as i16
        })
        .collect()
}

fn write_wav(path: &str, rate: u32, channels: u16, frames: &[Vec<i16>]) {
    let spec = hound::WavSpec {
        channels,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames[0].len() {
        for ch in frames {
            w.write_sample(ch[i]).unwrap();
        }
    }
    w.finalize().unwrap();
}

#[test]
fn add_list_extract_strip_verify_and_recover() {
    let s = Scratch::new("asset_cycle");
    let p = s.new_patch("init", "p.patch.json");
    let original = std::fs::read_to_string(&p).unwrap();
    let samples = click(4800);
    let wav = s.path("click.wav");
    write_wav(&wav, 48_000, 1, std::slice::from_ref(&samples));
    let id = AssetId::of(48_000, &samples).to_hex();

    // Add: the id is the hash of the file's own 16-bit samples.
    let o = run(&[
        "asset",
        "add",
        &p,
        &wav,
        "--source",
        "synthesised by the enth-cli tests",
        "--licence",
        "CC0-1.0",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let added: AssetAddOut = round_trip(&o);
    assert_eq!(added.schema, "enth.asset-add/1");
    assert_eq!(added.outcome, "added");
    assert_eq!(added.asset.id, id);
    assert_eq!(added.asset.frames, 4800);
    assert_eq!(added.asset.status, "present");
    assert_eq!(added.asset.name.as_deref(), Some("click.wav"));
    assert!(added.warnings.is_empty(), "{:?}", added.warnings);
    let with = std::fs::read_to_string(&p).unwrap();
    // Everything before `slots` is the text it was; the entry comes last.
    let cut = original.rfind("\"slots\"").unwrap();
    assert_eq!(with[..cut], original[..cut]);
    assert!(with.rfind("\"assets\"").unwrap() > cut);

    // List.
    let o = run(&["asset", "list", &p]);
    assert_eq!(o.code, 0);
    let listed: AssetListOut = round_trip(&o);
    assert_eq!(listed.assets.len(), 1);
    assert_eq!(listed.embedded_frames, 4800);
    assert_eq!(listed.missing, 0);

    // Extract writes the samples exactly; adding them back changes nothing.
    let out = s.path("x.wav");
    let o = run(&["asset", "extract", &p, &id[..10], "--out", &out]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let _: AssetExtractOut = round_trip(&o);
    let o = run(&["asset", "add", &p, &out, "--dry-run"]);
    let again: AssetAddOut = round_trip(&o);
    assert_eq!(again.asset.id, id);
    assert_eq!(again.outcome, "unchanged");
    assert_eq!(again.patch, None);

    // Strip: the entry stays as a reference; verify fails and says how to recover.
    let stripped_path = s.path("stripped.patch.json");
    let o = run(&["asset", "strip", &p, "--out", &stripped_path]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let st: AssetStripOut = round_trip(&o);
    assert_eq!(st.stripped, vec![id.clone()]);
    assert!(st.bytes_after < st.bytes_before / 4);
    let o = run(&["asset", "verify", &stripped_path]);
    assert_eq!(o.code, 1, "{}", o.stdout);
    let v: AssetVerifyOut = round_trip(&o);
    assert!(!v.ok);
    assert_eq!(v.assets[0].asset.status, "missing");
    assert!(
        v.assets[0]
            .recover
            .as_deref()
            .unwrap()
            .starts_with("enth asset add ")
    );
    // A stripped patch still loads, renders and saves.
    let o = run(&["get", &stripped_path]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(o.stderr.contains("is missing") || o.stderr.is_empty());
    let o = run(&[
        "render",
        &stripped_path,
        "--out",
        &s.path("stripped.wav"),
        "--perf",
        "note=C4,dur=0.2s",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);

    // Recover: the same sound puts the data back, and the file is what it was before the strip.
    let o = run(&["asset", "add", &stripped_path, &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let rec: AssetAddOut = round_trip(&o);
    assert_eq!(rec.outcome, "recovered");
    assert_eq!(
        rec.asset.source.as_deref(),
        Some("synthesised by the enth-cli tests")
    );
    assert_eq!(std::fs::read_to_string(&stripped_path).unwrap(), with);
    let o = run(&["asset", "verify", &stripped_path]);
    assert_eq!(o.code, 0, "{}", o.stdout);
}

#[test]
fn stereo_is_the_mean_and_provenance_is_asked_for() {
    let s = Scratch::new("asset_stereo");
    let p = s.new_patch("init", "p.patch.json");
    let l = click(960);
    let r: Vec<i16> = l.iter().map(|x| x / 3).collect();
    let wav = s.path("st.wav");
    write_wav(&wav, 44_100, 2, &[l.clone(), r.clone()]);
    let o = run(&["asset", "add", &p, &wav, "--name", "two"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let added: AssetAddOut = round_trip(&o);
    // The mean in f64, rounded half to even: what the docs promise.
    let mono: Vec<i16> = l
        .iter()
        .zip(&r)
        .map(|(a, b)| {
            let x = f64::midpoint(f64::from(*a) / 32768.0, f64::from(*b) / 32768.0);
            (x * 32768.0).round_ties_even() as i16
        })
        .collect();
    assert_eq!(added.asset.id, AssetId::of(44_100, &mono).to_hex());
    assert!(added.warnings.iter().any(|w| w.contains("2 channels")));
    assert!(
        added
            .warnings
            .iter()
            .any(|w| w.starts_with("provenance_missing"))
    );
    assert!(o.stderr.contains("provenance_missing"));
}

#[test]
fn refusals() {
    let s = Scratch::new("asset_refusals");
    let p = s.new_patch("init", "p.patch.json");
    // Three seconds at 48 kHz: more than an asset holds.
    let long = s.path("long.wav");
    write_wav(&long, 48_000, 1, &[click(144_000)]);
    let o = run(&["asset", "add", &p, &long]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!(
        (o.code, e.error.as_str()),
        (3, "asset_too_long"),
        "{}",
        o.stdout
    );
    // A part of it is fine.
    let o = run(&[
        "asset",
        "add",
        &p,
        &format!("{long}@0.5"),
        "--length",
        "250ms",
        "--dry-run",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(json(&o)["asset"]["frames"], 12_000);
    // An oscillator plays no asset.
    let short = s.path("short.wav");
    write_wav(&short, 48_000, 1, &[click(480)]);
    let o = run(&["asset", "add", &p, &short, "--to", "osc1"]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!(
        (o.code, e.error.as_str()),
        (3, "no_asset_input"),
        "{}",
        o.stdout
    );
    // Unknown ids and bad flags.
    let o = run(&["asset", "extract", &p, "0123456789"]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!((o.code, e.error.as_str()), (3, "unknown_asset"));
    let o = run(&["asset", "add", &p, &short, "--length", "soon"]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!((o.code, e.error.as_str()), (2, "bad_length"));
    let o = run(&["asset", "add", &p, &short, "--name", &"n".repeat(65)]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!((o.code, e.error.as_str()), (2, "bad_text"));
}

#[test]
fn the_asset_verbs_go_through_apply() {
    let s = Scratch::new("asset_apply");
    let p = s.new_patch("init", "p.patch.json");
    let wav = s.path("c.wav");
    write_wav(&wav, 48_000, 1, &[click(240)]);
    let o = run(&[
        "asset",
        "add",
        &p,
        &wav,
        "--licence",
        "CC0-1.0",
        "--source",
        "test",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let id = json(&o)["asset"]["id"].as_str().unwrap().to_owned();
    // Removing the entry is an op like any other, with an inverse.
    let ops = format!(r#"[{{"asset": "{}", "to": null}}]"#, &id[..8]);
    let o = run(&["apply", &p, "--ops", &ops, "--dry-run"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    assert_eq!(v["applied"][0]["op"], "asset");
    assert_eq!(v["inverse"][0]["asset"], id.as_str());
    assert_eq!(v["inverse"][0]["to"]["frames"], 240);
}

/// Lane UIC: the editor's drop on an `attack` card stores what this command stores. The editor runs the same code
/// (`enth_import::asset::read` and `store`, then the ops); this pins that the command adds nothing on top (the file it
/// writes is that patch, stamped with the engine version, and a newline), and the asset id
/// `crates/enth-ui/tests/sounds.rs` pins for the editor's store of the same synthesised click.
#[test]
fn the_editors_drop_stores_the_bytes_this_command_writes() {
    use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch};
    let s = Scratch::new("asset_editor_equal");
    let mut start = Patch::init();
    let attack = ModuleId::new("attack1").unwrap();
    start
        .generators
        .push(ModuleInstance::new(attack.clone(), ModuleKind::Attack));
    let p = s.path("start.patch.json");
    std::fs::write(&p, start.to_json_pretty() + "\n").unwrap();
    let wav = s.path("click.wav");
    write_wav(&wav, 48_000, 1, &[click(4800)]);
    let out = s.path("out.patch.json");
    let o = run(&["asset", "add", &p, &wav, "--to", "attack1", "--out", &out]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let written = std::fs::read_to_string(&out).unwrap();
    // The editor's path, on the same patch and file.
    let path = std::path::Path::new(&wav);
    let sound = enth_import::asset::read(path, "click.wav", 0.0, None, &|| false).unwrap();
    let stored = enth_import::asset::store(
        &start,
        sound,
        enth_import::asset::Provenance::default(),
        Some(&attack),
    )
    .unwrap();
    let mut editor = start.clone();
    enth_patch::apply_all(&mut editor, &stored.ops).unwrap();
    enth_patch::file::ENGINE_VERSION.clone_into(&mut editor.engine);
    assert_eq!(written, editor.to_json_pretty() + "\n");
    assert_eq!(
        stored.id.to_hex(),
        "e8d68ebfbc20111aefaa8464fe8ed32adebdf24b1665d56d294bf54634f6249c"
    );
}
