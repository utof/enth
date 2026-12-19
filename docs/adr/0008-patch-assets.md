# ADR-0008: Audio assets travel inside the patch, content-addressed, optional and capped

- Status: **Proposed**, built (lane TEX, 2026-12-15: the model and `enth asset`, imported cycles, the hidden `attack`
  and `grain`) — accept when a listener has heard the attack and grain layers ([content/tex/](../../content/tex/README.md))
- Date: 2026-12-15

## Context

- The last bullet of [the recreation wishlist](../recreation-wishlist.md) ("Evolving textures") asks for a small portable attack
  layer, imported cycles and a short grain source, "with missing assets recoverable" and "samples optional so a
  synthesized patch still travels on its own".
- Until now a patch held no audio. That is why it travels as one JSON text, hashes exactly ([ADR-0005](0005-patch-format.md),
  `enth-patch/src/canon.rs`) and renders bit-identically on x86_64, AArch64 and wasm32 (design.md §5). The persisted
  contracts that must not move: the file text that `Patch::to_json` writes (fixtures `enth-patch/tests/fixtures/patch/expected/`,
  the S2a bank's header, which pins SHA-256 of template 1's `to_json`, `enth-solver/src/nearest/v2.rs:250`), the
  byte encodings behind `exact_hash` and `canonical_hash` (render caches, goldens, `expected/*.hashes.txt`), the
  `fp2:` patch fingerprint (FNV-1a 64 of the patch text, `enth-cli/src/rpp.rs`), the kind discriminants and the
  frozen layouts (layout 1 and 2, `mask_v1.rs`, the answer code's rows).
- The plugin saves the patch text as its `patch` field, and the session refuses a field over `MAX_FIELD_BYTES`
  = 1 MiB (`enth-session/src/state.rs:59`). CLAP's state stream and VST3's `IBStream` have no size limit of their own.
- Core crates (L0–L5) do no I/O and take no new dependency without need; the CLI already decodes WAV, FLAC, Ogg and
  MP3 (`hound`, `claxon`, `lewton`, `nanomp3`, L8 only). The audio thread never allocates or decodes; large tables are
  built when a plan compiles, cached and shared (`docs/dsp/pad.md`, `docs/dsp/glottis.md`).
- The December 14 research (`_local/research/2026-12-14-18-samples-grains-and-resonators.md` §5, §8; not published) surveyed Vital
  (always embeds, base64 in JSON), Serum 2 (embeds on request, never factory content), Ableton (references, a relink
  search that does not verify), and recommended a patch-level asset list keyed by SHA-256.

## Decision

1. **Where an asset lives: inside the patch.** A new optional top-level `assets` array holds content-addressed entries,
   and a module of an asset-taking kind names its entry with an optional `"asset": "<id>"`. Both are **absent, not
   empty**, when unused, so a patch without assets writes, hashes and fingerprints exactly as before. The schema stays
   1: the change is additive, as new kinds and appended parameters were; an older build refuses such a file
   (`unknown field assets`), as it refuses an unknown kind.
2. **What an asset is.** Mono, signed 16-bit PCM at a whole-number rate from 8 to 192 kHz, 1 to 131,072 frames.
   Its id is SHA-256 of `"enth-asset-a1"`, the rate and the frame count (`u32` little-endian) and the samples (`i16`
   little-endian): the canonical PCM, not the file it came from, so the same sound imported from a WAV or a FLAC
   has one id. Stored as `pcm16`: RFC 4648 base64 of the little-endian samples. Provenance travels per entry
   (`name`, `source`, `licence`, short texts); the CLI warns when `source` or `licence` is missing.
3. **Caps.** At most 8 entries per patch and **131,072 embedded frames in total (256 KiB of PCM, 341 KiB of base64)**,
   so the patch field stays well under the session's 1 MiB: 2.7 s at 48 kHz. Larger material is out of scope.
4. **Missing assets are recoverable.** An entry may be a reference only (id, rate, frames, provenance, no `pcm16`),
   and an entry whose data does not hash to its id loads as such a reference. A module whose asset has no data plays
   **silence**; the patch still loads, validates, renders and saves (the reference is kept, never dropped). The CLI
   names each missing id and the modules that use it, and `enth asset add PATCH SOUND` puts the data back when the
   sound's canonical PCM has that id (`list`, `extract`, `verify`, `strip` complete the set).
5. **Hashes.** `exact_hash` and `canonical_hash` append an asset section after the routes **only when the patch has
   assets**: each entry's id and whether its data is present, then each module's binding. Provenance is left out (it
   never changes the sound) and goes into `identical`'s full comparison. `canonical_hash` drops unused entries and
   the bindings of disabled modules and folds a module's asset id into its colour, so two asset modules that differ
   only in their sample are never twins. The PCM itself is pinned by the id.
6. **Ops.** Two new `Op`s, appended: `SetAsset { id, asset }` (put, replace or remove an entry; removing one in use
   is `asset_in_use`) and `UseAsset { module, asset }` (bind or unbind; `unknown_asset`, `no_asset_input`).
   `RemoveModule` drops its binding and its inverse restores it. Ops and undo entries hold `Arc<Asset>`, so a
   history step or a patch clone shares the samples instead of copying them. `ops_between` and the wire form
   (`asset`, `use_asset`) cover both.
7. **Real time and determinism.** The base64 is decoded and hashed when the patch loads (host main thread in the
   plugin), the playable buffers (a 2× upsampled level and octave-down mip levels, linear-phase Kaiser FIRs, and a
   pre-emphasis for the read polynomial's droop, all in `f64` with the pinned `libm`) are built when the plan
   compiles, cached by id and shared; the audio thread reads them with a fixed-cost polynomial (Niemitalo's 6-point
   5th-order "optimal 2×", 2001). Grain scheduling draws from a counter-based generator keyed by the module's own
   `seed` parameter in place of the render seed (as the `seeded` phase mode does), its id, the note index and the
   grain's serial number, never from a sound-shaping parameter; its whole state is module state, so a resumed render
   continues the same grains.
8. **No bundled third-party audio.** Test and example audio is synthesised by enth's own code (ADR-0004).

## Consequences

- A patch with an attack or a grain layer is still one file and one state; a patch without one is byte-identical to
  today's. The asset kinds are new hidden kinds, so no layout, bank, answer code or generator sees them.
- A patch with assets is up to about 350 KB of text. Agents that read patches should use `enth asset list` rather than
  the raw file; `enth get`/`describe` print ids, not data.
- REAPER stores the state in its project and undo history; a 350 KB state per instance per undo point is REAPER's to
  compress. Not measured in REAPER (below).
- Engines at other sample rates resample at plan compile, deterministically; a render at 44.1 kHz and one at 48 kHz
  differ, as they do for every module.

## Alternatives considered

- **Reference by path or a sidecar folder** (SFZ, Decent Sampler, Ableton): the patch would no longer travel alone, and
  core crates do no I/O. Kept possible later as an entry without `pcm16` plus a CLI relink.
- **The binding as a parameter** (an `f32` slot index into an asset table): every existing mechanism would carry it,
  but an index names a position, not content: it cannot say which hash is missing, and it shifts when the table
  changes.
- **The binding as a field of `ModuleInstance`**: 39 struct literals across eight crates, and every other lane's new
  test literals, would stop compiling. The binding is a patch-level map instead; the file still writes it on the module.
- **A schema bump to 2**: the schema number is hashed, so every patch's hashes and every file's first line would move.
- **FLAC (or another compressed codec) inside the JSON**: enth has no FLAC encoder, `claxon` decodes only and lives in
  L8; a codec of our own would be a second format to pin. Base64 PCM16 is exact, trivial on every target, and the cap
  bounds its size. A compact codec can be added later as another field without changing any id.
- **Float or 24-bit PCM, stereo**: twice or more the size under the 1 MiB field cap for a sketch layer; mono 16-bit
  (96 dB) is enough for attacks and grain sources. Imports are downmixed and quantised deterministically.
- **A synthesised stand-in for a missing asset**: a surprise sound is worse than an explicit silence plus a report.
- **`rubato` or a runtime windowed-sinc read**: `rubato` picks SIMD kernels at run time (not bit-exact across
  machines); a sinc read costs more the higher a note is pitched. The scalar FIR at compile plus a fixed-cost read
  has neither problem.

## How we'd know we're wrong

- Owners or agents keep hitting the 131,072-frame cap for material that belongs in a patch.
- REAPER (or another host) slows down or bloats with a 350 KB state per instance.
- A listener hears the 16-bit mono limit or the read's aliasing in a real patch.
