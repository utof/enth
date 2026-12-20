//! `enth-import` (L6, lane UIC): sound files into patches, one implementation for the CLI and the plugin's editor.
//!
//! The CLI's `enth asset add` and `enth spectrum` (lanes TEX and SNP) decoded a file, took the part they needed and
//! turned it into an asset or a list of levels in their own files; the editor needs exactly the same when a file is
//! dropped on a card. So that code lives here and both call it:
//!
//! - [`decode`]: the decoders (WAV, AIFF, FLAC, Ogg Vorbis, MP3), moved from the plugin (`enth create` shared it by
//!   path).
//! - [`asset`]: a file as an asset (`enth asset add`): the mono 16-bit samples, the id, the provenance, the ops.
//! - [`window`], [`harmonics`], [`bank`]: a window of a file measured as a `spectrum` profile's list or a `partials`
//!   bank (`enth spectrum --into`, `--partials`); the measurement itself is `enth_analysis::snapshot`.
//! - [`job`]: the editor's three jobs with the CLI's defaults, which a shell runs on its own thread.
//! - [`ImportError`]: the CLI's error (code, message, hint, file) without its exit code.
//!
//! **Where and why here.** Reading files is I/O, so this cannot be a core crate (L0–L5 do none, and must build for
//! wasm32; `lewton` also uses `std`'s transcendentals). `enth-session` (L6) is pure on purpose (no I/O, so a wasm
//! shell can reuse it). The editor (`enth-ui`, L7) names the job and result types, so the crate sits below it, at L6;
//! `enth-ui` never calls the reading functions itself (its clippy.toml bans file I/O and threads: the shell runs the
//! jobs). Nothing here runs on the audio thread.

#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the decoder opens and reads the sound files: the one place in the crate that does I/O"
)]
pub mod decode;

pub mod asset;
pub mod bank;
pub mod error;
pub mod harmonics;
pub mod job;
mod vorbis_headers;
pub mod window;

pub use error::{ImportError, Kind};
pub use job::{DROP_MAX_BYTES, Job, Moment, Read, run, run_capped};
