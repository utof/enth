//! What `enth asset add START click.wav --to MODULE --out OUT` writes, frozen for the editor's drop test (lane TST, F7
//! of the 2026-12-15 test review). `tests/data/editor-drop/` holds the start patch (the init patch with an `attack1`
//! and a `grain1`) and, per module, the file the command writes when the synthesised [`click`] is added to it.
//! `crates/enth-ui/tests/drop_equals_command.rs` drops the same click on the same card of the same patch in the real
//! editor and compares the session's patch with these files; this test runs the command on every build and compares
//! its output with them. Together they say that a drop stores what the command writes, for both kinds that play a
//! sound, with no hand-written copy of either side in between (before, each side was compared with its own call of
//! `enth_import::asset::read` and `store`, and the command was run for `attack1` only).
//!
//! The engine stamp is set aside on both sides (an engine bump does not touch these files). When the command's output
//! changes on purpose, run `cargo test -p enth-cli --test asset_drop -- --ignored` to write the files again, review
//! the diff, and run the editor's test: a drop must then store the new bytes too.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it writes the sound it adds, and its fixtures when run on purpose"
)]

mod common;

use std::path::PathBuf;

use common::{Scratch, run};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch};

/// The modules a sound is dropped on, one fixture each.
const MODULES: [&str; 2] = ["attack1", "grain1"];

/// The click's rate.
const RATE: u32 = 48_000;

/// A synthesised click: a decaying burst of a fixed pseudo-random sequence (an LCG), `len` frames. The same function
/// as `tests/asset.rs` and the editor's tests: the drop test writes the same samples.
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

fn write_click(path: &str) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for s in click(4800) {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/editor-drop")
}

/// The text with its engine stamp (the value of the first `"engine"` key) replaced by `(engine)`.
fn unstamped(text: &str) -> String {
    let key = "\"engine\": \"";
    let Some(at) = text.find(key) else {
        return text.to_owned();
    };
    let start = at + key.len();
    let end = start + text[start..].find('"').unwrap_or(0);
    format!("{}(engine){}", &text[..start], &text[end..])
}

/// Runs the command for each module on the start patch; the files it writes, by module.
fn command_outputs(s: &Scratch) -> Vec<(&'static str, String)> {
    let start = dir().join("start.patch.json");
    let start = start.to_str().unwrap();
    let wav = s.path("click.wav");
    write_click(&wav);
    MODULES
        .iter()
        .map(|module| {
            let out = s.path(&format!("{module}.patch.json"));
            let o = run(&["asset", "add", start, &wav, "--to", module, "--out", &out]);
            assert_eq!(o.code, 0, "{}", o.stdout);
            (*module, std::fs::read_to_string(&out).unwrap())
        })
        .collect()
}

#[test]
fn asset_add_writes_the_frozen_drop_patches() {
    let s = Scratch::new("asset_drop");
    for (module, written) in command_outputs(&s) {
        let path = dir().join(format!("{module}.patch.json"));
        let frozen = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("{}: {e} (the editor's drop test reads it)", path.display())
        });
        assert!(
            unstamped(&written) == unstamped(&frozen),
            "`enth asset add start.patch.json click.wav --to {module}` no longer writes tests/data/editor-drop/{module}.patch.json, \
             which the editor's drop test (crates/enth-ui/tests/drop_equals_command.rs) compares a drop with. If the change \
             is meant, write the files again (`cargo test -p enth-cli --test asset_drop -- --ignored`), review the diff and \
             make the editor's drop store the same.\n--- written\n{written}"
        );
    }
}

/// Writes the start patch (when missing) and what the command writes on it. Run on purpose, then review the diff.
#[test]
#[ignore = "writes tests/data/editor-drop: run on purpose when the command's output changes, and review the diff"]
fn write_the_drop_fixtures() {
    std::fs::create_dir_all(dir()).unwrap();
    let start = dir().join("start.patch.json");
    if !start.exists() {
        let mut p = Patch::init();
        for (id, kind) in [
            ("attack1", ModuleKind::Attack),
            ("grain1", ModuleKind::Grain),
        ] {
            p.generators
                .push(ModuleInstance::new(ModuleId::new(id).unwrap(), kind));
        }
        enth_patch::file::ENGINE_VERSION.clone_into(&mut p.engine);
        std::fs::write(&start, p.to_json_pretty() + "\n").unwrap();
    }
    let s = Scratch::new("asset_drop_write");
    for (module, written) in command_outputs(&s) {
        std::fs::write(dir().join(format!("{module}.patch.json")), written).unwrap();
    }
}
