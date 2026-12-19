//! enth-session (L6, see docs/architecture.md and docs/session.md): the one single-threaded [`Session`] that owns the
//! `Patch`, its `History`, the engine `Link` and the `PlanMap`. The editor and the plugin shell change a patch only
//! through it; each patch mutation is an `enth_patch::Op`, and the session decides whether an op becomes a value
//! event, a depth event, a macro event or a recompile and plan swap.
//!
//! Like the core crates it does no I/O, spawns no threads, reads no clocks and takes no locks (the root `clippy.toml`
//! bans apply): the plugin wraps it in a `Mutex` shared by the host main thread and the GUI thread, and **the audio
//! thread never touches it**. The threading contract is in [`model`] and, in full, in `docs/session.md`.
//!
//! | Module | Holds | Lane |
//! | --- | --- | --- |
//! | [`model`] | [`Session`], the editor's read model ([`SessionView`]) and edit trait ([`SessionEdit`]), the shell's request outbox ([`ShellRequest`]), status and errors | S1s |
//! | [`apply`] | ops to deliveries ([`apply::route`], [`apply::delivery`]); gestures; edit, undo and redo | S1s types; S2s undo, redo and the shared delivery; SK `edit` |
//! | [`bridge`] | the 72 host parameters ([`HostParam`]), the patch-wins fold against the plan's value ([`bridge::fold_value`], [`bridge::fold_against`], [`Session::fold_host`]), host writes, names and when the host must rescan | S1s; S2s |
//! | [`state`] | the saved state v1: the `patch` field and the `enth` field ([`InstanceState`], `enth.plugin-state/1`), fixtures, migrations, the host-load history policy ([`state::HistoryFate`]) | S1s; S2s |
//! | [`link`] | activation, the pump, epochs, bounded queues, audition notes, who drains the return ring | S1s contract; SK bodies |
//! | [`telemetry`] | the tap's reader side ([`TelemetrySource`], [`TelemetryReader`], [`TelemetryMap`]) | S1s; ED2 |
//! | [`game`] | the pure Recreate round: states, stash, submit, reveal, jobs for the shell; [`GameState`] in the saved state | SG (R1/S1; pre-declared by S0r) |
//! | [`presets`] | preset format, index, tags, search, the undoable editor load; [`PresetState`] in the saved state | PBC (R1/S1; pre-declared by S0r) |
//! | [`learn`] | the pure Learn API: stash, step loads, locks in the edit path, jobs, the read model ([`LearnEdit`], [`LearnView`]); [`LearnState`] in the saved state | SL (R2; pre-declared by S0l) |
//! | [`review`] | the review source: a Review item's sibling round (origin `review`), no hint on its first try, and every played round's first-submit rings out to the shell for the progress file's boxes | REV (R2) |
//! | [`create`] | the pure create state: jobs out to the shell and results back, the K candidates' read model, "Use this" as one undo step with no host writes; **no saved state** (a create job is not saved). Empty until F2s | SK3 (R3; pre-declared by S0s) |
//! | [`ear`] | the pure ear state: questions out as jobs, answers and taps back with the shell's times, the read model the Ear view draws; **no saved state** (an ear session is not saved), and never any contact with the engine | SE (R4; pre-declared by S0e) |
//! | [`frozen`] | the frozen modes' guard: no patch holding a hidden module kind is seated, and none is added, while a Recreate round or a lesson is live, whatever the path (review 2, F8) | FXC |
//! | [`duel`] | the pure duel state: the result of the round's first passing submit (or its best, "not passed") with its patch, a friend's scorecard and answer as data, the answer sealed until you have played, the Verify job, their patch as one undo step; **no saved state**, no networking | SE (R5; pre-declared by S0e) |
//!
//! P1b stubs (lane S1s): [`Session::activate`], [`Session::pump`]'s active case, [`Session::edit`] and the audition
//! calls return [`SessionError::Unsupported`] (or `Inactive`) until lane SK fills them in. Everything else is
//! implemented and tested: the bridge rules (folded against the plan's value), the state blob and its versions, the
//! delivery classification and delivery, gestures, undo and redo, the host-load history policy, the read model and
//! the telemetry reader. `tests/engine.rs` holds the public-API tests that need SK's bodies (ignored until then).

pub mod apply;
pub mod bridge;
pub mod create;
pub mod duel;
pub mod ear;
pub mod frozen;
pub mod game;
pub mod learn;
pub mod link;
pub mod model;
pub mod presets;
pub mod review;
pub mod state;
pub mod telemetry;

#[cfg(test)]
mod tests;

pub use apply::{Delivery, Routing};
pub use bridge::{
    EmptySlots, FoldReport, GestureStep, HostParam, HostValues, HostWrite, SlotTarget,
};
pub use enth_patch::history::GestureId;
pub use game::GameState;
pub use learn::{LearnEdit, LearnState, LearnView};
pub use link::PumpReport;
pub use model::{
    AUDITION_PORT, Activation, Applied, HistoryView, RENDER_SEED, Session, SessionConfig,
    SessionEdit, SessionError, SessionStatus, SessionView, ShellRequest,
};
pub use presets::{
    Favorites, Library, MemStore, PresetEntry, PresetError, PresetKey, PresetLoad, PresetState,
    PresetStore, Query, RawPreset, SaveRequest, Source,
};
pub use state::{
    DEFAULT_BEND_RANGE, InstanceState, LoadReport, MAX_BEND_RANGE, MidiState, MonitorState,
    MpeZones, PatchUnloaded, STATE_SCHEMA, SavedState, StateError, UiState,
};
pub use telemetry::{TelemetryFrame, TelemetryMap, TelemetryReader, TelemetrySource};
