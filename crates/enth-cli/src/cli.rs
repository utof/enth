//! The command line, as clap derive types.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::perf::PerfArgs;
use crate::wav::Bits;

/// Output format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// One JSON object (the default when stdout is not a terminal).
    Json,
    /// Tables for people (the default on a terminal).
    Table,
}

#[derive(Debug, Parser)]
#[command(
    name = "enth",
    version,
    about = "enth: build, render and measure synth patches from the command line. Start with `enth guide`.",
    long_about = "enth: build, render and measure synth patches from the command line.\n\nOutput is one JSON object when stdout is not a terminal, a table when it is. Values take real units (800Hz, 40ms, -6dB). Start with `enth guide`.",
    color = clap::ColorChoice::Never,
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Output format (default: json when stdout is not a terminal, table when it is).
    #[arg(long, global = true, value_enum)]
    pub format: Option<Format>,
    #[command(subcommand)]
    pub cmd: Cmd,
}

/// Edits for `apply` and `step`.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::Args)]
pub struct Edits {
    /// Ops JSON: an array of ops or one op, inline, `@file.json`, or `-` for stdin (`enth guide --topic ops`).
    #[arg(long, value_name = "JSON")]
    pub ops: Option<String>,
    /// address=value pairs, comma-separated (`filter1.cutoff=1.2kHz,env1.attack=40ms`); may be repeated.
    #[arg(long = "set", value_name = "K=V[,K=V]")]
    pub set: Vec<String>,
}

/// Fix options for `check` and `step`.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct FixArgs {
    /// Do not search for a fix (faster; for scripts).
    #[arg(long)]
    pub no_fix: bool,
    /// The most renders the fix search may use.
    #[arg(long, value_name = "N", default_value_t = crate::fix::DEFAULT_BUDGET)]
    pub fix_budget: u32,
}

#[derive(Debug, Subcommand)]
pub enum Cmd {
    /// Print the agent workflow guide (markdown, about 6 KB).
    Guide {
        /// A topic page: main, expect, ops, descriptors or duel.
        #[arg(long, value_name = "TOPIC")]
        topic: Option<String>,
    },
    /// List the JSON Schemas, or print one (draft 2020-12).
    Schema {
        /// A schema name (patch, ops, perf, check, ...) or id (enth.check/2).
        name: Option<String>,
    },
    /// List the module kinds.
    Modules,
    /// The parameters of a module kind (or voice, master, or a module id like filter1): units, ranges, defaults.
    Params {
        /// A kind (svf), a built-in (voice, master), or a module id (filter1; with --patch, looked up in it).
        kind: String,
        /// A patch to look the module id up in.
        #[arg(long, value_name = "PATCH")]
        patch: Option<PathBuf>,
    },
    /// Write a new patch from a template.
    New {
        /// The template (`init`, `pluck_1osc`, `pad_2osc`, `bass_sub`).
        #[arg(long, value_name = "NAME")]
        template: Option<String>,
        /// Where to write the patch.
        #[arg(long, value_name = "PATCH")]
        out: Option<PathBuf>,
        /// List the templates instead.
        #[arg(long)]
        list: bool,
    },
    /// Apply ops to a patch (in place unless --out).
    Apply {
        /// The patch file.
        patch: PathBuf,
        #[command(flatten)]
        edits: Edits,
        /// Write the result here instead of over the input.
        #[arg(long, value_name = "PATCH")]
        out: Option<PathBuf>,
        /// Show what would change; write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Read values from a patch.
    Get {
        /// The patch file.
        patch: PathBuf,
        /// Addresses (filter1.cutoff), module ids (filter1), voice, master, routes, modules, meta, `bend_range`. None:
        /// a summary.
        addrs: Vec<String>,
        /// Plain numbers instead of unit strings.
        #[arg(long)]
        plain: bool,
    },
    /// Compare two patches.
    Diff {
        /// The first patch.
        a: PathBuf,
        /// The second patch.
        b: PathBuf,
        /// Also render both and compare their descriptors.
        #[arg(long)]
        describe: bool,
        #[command(flatten)]
        perf: PerfArgs,
    },
    /// Render a patch to a WAV (32-bit float with the performance in an `enth` chunk).
    Render {
        /// The patch file.
        patch: PathBuf,
        #[command(flatten)]
        perf: PerfArgs,
        /// The WAV to write (default: the patch path with .wav).
        #[arg(long, value_name = "WAV")]
        out: Option<PathBuf>,
        /// Sample format: f32 (default), 16 or 24.
        #[arg(long, value_enum, default_value = "f32")]
        bits: Bits,
        /// The render seed (default: the performance's `seed`, else the fixed default seed).
        #[arg(long, value_name = "SEED")]
        seed: Option<u64>,
        /// The tempo in beats per minute, 20 to 999: what a tempo-synced module (an lfo, mseg, chorus, phaser or
        /// delay with sync on) follows; a beat is a quarter note. Default: the performance's `bpm`, else 140. A patch
        /// with no synced module renders the same at every tempo.
        #[arg(long, value_name = "BPM")]
        bpm: Option<String>,
    },
    /// Perceptual descriptors of a patch (rendered first) or a WAV.
    Describe {
        /// A patch file or a WAV.
        input: PathBuf,
        #[command(flatten)]
        perf: PerfArgs,
        /// The render seed, for a patch (default: the performance's `seed`, else the fixed default seed).
        #[arg(long, value_name = "SEED")]
        seed: Option<u64>,
        /// The tempo in beats per minute, 20 to 999: what a tempo-synced module (an lfo, mseg, chorus, phaser or
        /// delay with sync on) follows when the patch is rendered; a beat is a quarter note. Default: the
        /// performance's `bpm`, else 140. A WAV ignores it.
        #[arg(long, value_name = "BPM")]
        bpm: Option<String>,
    },
    /// Judge a patch or WAV against expectations: pass/fail, margin, noise. Exit 1 if any item fails.
    Check {
        /// A patch file or a WAV.
        input: PathBuf,
        /// The expectation list (`enth guide --topic expect`).
        #[arg(long, value_name = "LIST")]
        expect: String,
        #[command(flatten)]
        perf: PerfArgs,
        #[command(flatten)]
        fix: FixArgs,
        /// The judged render seed, for a patch (default: the performance's `seed`, else the fixed default seed).
        #[arg(long, value_name = "SEED")]
        seed: Option<u64>,
        /// The tempo in beats per minute, 20 to 999: what a tempo-synced module (an lfo, mseg, chorus, phaser or
        /// delay with sync on) follows when the patch is rendered; a beat is a quarter note. Default: the
        /// performance's `bpm`, else 140. A WAV ignores it.
        #[arg(long, value_name = "BPM")]
        bpm: Option<String>,
    },
    /// Apply, render, describe and check in one call.
    Step {
        /// The patch file.
        patch: PathBuf,
        #[command(flatten)]
        edits: Edits,
        /// The expectation list.
        #[arg(long, value_name = "LIST")]
        expect: Option<String>,
        #[command(flatten)]
        perf: PerfArgs,
        /// Write the edited patch here instead of over the input.
        #[arg(long, value_name = "PATCH")]
        out: Option<PathBuf>,
        /// The WAV to write (default: the output patch path with .wav).
        #[arg(long, value_name = "WAV")]
        wav: Option<PathBuf>,
        /// Write no WAV: save the patch and report the same readings, without the listening render.
        #[arg(long)]
        no_wav: bool,
        /// Echo every descriptor, not only the headline and the expected ones.
        #[arg(long)]
        full: bool,
        #[command(flatten)]
        fix: FixArgs,
        /// The judged render seed (default: the performance's `seed`, else the fixed default seed).
        #[arg(long, value_name = "SEED")]
        seed: Option<u64>,
        /// The tempo in beats per minute, 20 to 999: what a tempo-synced module (an lfo, mseg, chorus, phaser or
        /// delay with sync on) follows in the render and the judged reading; a beat is a quarter note. Default: the
        /// performance's `bpm`, else 140.
        #[arg(long, value_name = "BPM")]
        bpm: Option<String>,
    },
    /// Engine speed (wall-clock, information only).
    Bench {
        /// The patch to render (default: the `pad_2osc` template).
        #[arg(long, value_name = "PATCH")]
        patch: Option<PathBuf>,
        /// Voices held at once (1-16).
        #[arg(long, value_name = "N", default_value_t = 8)]
        voices: u32,
        /// Seconds of audio to render.
        #[arg(long, value_name = "SECONDS", default_value_t = 10.0)]
        seconds: f64,
    },
    // The R1 game commands (lanes SKR and CL), each in its own file under `cmd/`, which also holds its arguments.
    /// Score a patch against a challenge's target (lanes SKR, then CL).
    Compare(crate::cmd::compare::Args),
    /// A graded hint towards a challenge's target (level 1 to 4).
    Suggest(crate::cmd::suggest::Args),
    /// Fit a patch to a sound, a patch or a challenge's target.
    Match(crate::cmd::matching::Args),
    /// Turn a few moments of a target sound into editable automation: fit the controls at each, simplify the
    /// curves to a few points, offer performance moves or an MSEG.
    Gesture(crate::cmd::gesture::Args),
    /// What a parameter, module or module kind does.
    Explain(crate::cmd::explain::Args),
    /// Challenges and their codes: `new`, `show` (lanes SKR, then CL).
    Challenge(crate::cmd::challenge::Args),
    // R2 command, pre-declared by lane S0l; lane SKL built `show` and `check` (F2l) in its own file under `cmd/`.
    /// Lessons from a pack: list, show, start, check, hint, closest (lanes SKL, then EV3).
    Lesson(crate::cmd::lesson::Args),
    // R3 command, pre-declared by lane S0s; lane SK3 built it (F2s) in its own file under `cmd/`, then lane CLC.
    /// Create patches from a sound file: the intake, a start portfolio and K searched candidates (lanes SK3, then CLC).
    Create(crate::cmd::create::Args),
    // R4 and R5 commands, pre-declared by lane S0e (lane SKE built `ear` at F2e, lane SKD `duel` at F2d; then EV4).
    /// Ear-training games: `list` the games, `start` a set's questions (and its clips as WAVs), `check` your answers,
    /// `find` a burst on one skill, `drill` a game on a staircase.
    Ear(crate::cmd::ear::Args),
    /// Duels: `start` gives a round's start patch, `result` makes a played patch's scorecard and answer code, `verify`
    /// checks a friend's on this computer, `open` scores a friend's answer beside yours.
    Duel(crate::cmd::duel::Args),
    // Lane AUD (2026-12-14), in its own file under `cmd/`; the clips come from `listen/`.
    /// Listening clips for an audio-capable model or a person: patches and sound files as labelled, level-matched
    /// mono 16-bit WAVs of one length (`--out DIR`, `--embed`).
    Audition(crate::cmd::audition::Args),
    // Lane PRF (2026-12-14), in its own file under `cmd/`.
    /// Performances from a DAW: `from-midi` reads a MIDI file's notes, bends, mod wheel and tempo into `enth.perf/1`;
    /// `from-reaper` reads what an enth instance played over a REAPER time selection (the capture the "enth: export
    /// patch" action writes).
    Perf(crate::cmd::perf::Args),
    /// Patches in a REAPER project: `list` its enth instances, `export` one's patch with a fingerprint, `apply` a
    /// patch to it in a copy of the project (a stale fingerprint is refused), `audition` a passage REAPER renders
    /// from copies with the patch and candidates, as synth, track or mix clips.
    Rpp(crate::cmd::rpp::Args),
    // Lane SNP (2026-12-14), in its own file under `cmd/`; the measurement is `enth_analysis::snapshot`.
    /// A harmonic snapshot of a sound: harmonics 1 to 24 of its pitch in a short window (`FILE@START`), whether each
    /// tracks the pitch, the noise beside them, and the list and op that set them into a `spectrum` module's A or B.
    Spectrum(crate::cmd::spectrum::Args),
    // Lane JRN (2026-12-15), in its own file under `cmd/`.
    /// An optional local record of listening decisions (JSON Lines): `add` the preferred take, the rejected ones and
    /// the reason (from an audition manifest or by hand), `list` and `find` them later, `show` one, `forget` one.
    Journal(crate::cmd::journal::Args),
    // Lane PHR (2026-12-15), in its own file under `cmd/`; the judge is `judge/`.
    /// A patch judged over windows of a played phrase against a target that may be a full mix, listening only where
    /// the instrument lives: `judge` one patch, `rank` several, `refine` one with the judge as the objective.
    Phrase(crate::cmd::phrase::Args),
    // Lane TEX (2026-12-15), in its own file under `cmd/`; the model is `enth_patch::asset`.
    /// Audio assets a patch carries (an attack layer's or a grain source's sound): `add` a sound file (or put a
    /// missing one's data back), `list`, `verify`, `extract` one as a WAV, `strip` the data to share a patch without it.
    Asset(crate::cmd::asset::Args),
}
