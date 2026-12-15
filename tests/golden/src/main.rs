//! `enth-golden [--update]`: run every golden case and print the report. `cargo xtask golden` drives this binary.
//!
//! `enth-golden --challenges [--update] [--only <case>]` runs the golden challenges instead
//! (`tests/golden/challenges/`, `cargo xtask golden --challenges`); `--challenges --propose <code or settings>` prints
//! the helper for writing a new case.
//!
//! `enth-golden --dump <dir> [<case>...]` writes each case's render (every case when none is named) to `<dir>/<case>.f32`:
//! raw little-endian `f32`, channels interleaved, the samples the expected hash is taken of. `enth-test-host cli-equal
//! --engine-samples <dir>` reads them to say how a plugin render differs (lane TST).
#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "command-line tool"
)]

use std::process::ExitCode;

use enth_golden::challenges;
use enth_golden::{Options, run};

const USAGE: &str = "usage: enth-golden [--update]\n       enth-golden --challenges [--update] [--only <case>]\n       enth-golden --challenges --propose <code or settings>\n       enth-golden --dump <dir> [<case>...]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--challenges") {
        return golden_challenges(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "--dump") {
        return match dump(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(msg) => {
                eprintln!("golden dump: {msg}");
                ExitCode::FAILURE
            }
        };
    }
    let opts = match args.as_slice() {
        [] => Options::check(),
        [flag] if flag == "--update" => Options::update(),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&opts) {
        Ok(report) => {
            print!("{}", report.render());
            if report.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(msg) => {
            eprintln!("golden: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn golden_challenges(args: &[String]) -> ExitCode {
    if let [flag, input] = args
        && flag == "--propose"
    {
        return match challenges::propose::propose(input) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(msg) => {
                eprintln!("golden challenges: {msg}");
                ExitCode::FAILURE
            }
        };
    }
    let mut opts = challenges::Options::check();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--update" => opts.update = true,
            "--only" => {
                let Some(name) = rest.next() else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                opts.only = Some(name.clone());
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match challenges::run(&opts) {
        Ok(report) => {
            print!("{}", report.render());
            if report.is_ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(msg) => {
            eprintln!("golden challenges: {msg}");
            ExitCode::FAILURE
        }
    }
}

/// `--dump <dir> [<case>...]`: each case's samples as raw little-endian `f32`, channels interleaved.
fn dump(args: &[String]) -> Result<(), String> {
    let (dir, only) = args.split_first().ok_or(USAGE)?;
    let dir = std::path::Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let cases = enth_golden::root().join("cases");
    let mut names: Vec<String> = std::fs::read_dir(&cases)
        .map_err(|e| format!("{}: {e}", cases.display()))?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "toml").then(|| path.file_stem()?.to_str().map(str::to_owned))?
        })
        .filter(|name| only.is_empty() || only.contains(name))
        .collect();
    names.sort();
    if let Some(missing) = only.iter().find(|n| !names.contains(n)) {
        return Err(format!("no case {missing:?} in {}", cases.display()));
    }
    for name in &names {
        let path = cases.join(format!("{name}.toml"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let case: enth_golden::Case =
            toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let rendered = case
            .source
            .render(case.sample_rate, case.frames())
            .map_err(|e| format!("{name}: {e}"))?;
        let bytes: Vec<u8> = rendered
            .samples
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        let out = dir.join(format!("{name}.f32"));
        std::fs::write(&out, bytes).map_err(|e| format!("{}: {e}", out.display()))?;
        println!(
            "{name}: {} frames, {} channels",
            rendered.frames(),
            rendered.channels
        );
    }
    Ok(())
}
