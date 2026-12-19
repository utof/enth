# Audio assets in a patch (lane TEX)

- **Status (2026-12-15):** built by lane TEX in four parts: the asset model and `enth asset` (part 1), imported
  cycles as parameters (part 2), the hidden `attack` (part 3) and the hidden `grain` (part 4), with the comparison
  kit [`content/tex/`](../content/tex/README.md). The decision is [ADR-0008](adr/0008-patch-assets.md). **Nobody has
  listened to anything an asset plays.**
- **What for.** The wishlist's "evolving textures" ([recreation-wishlist.md](recreation-wishlist.md)): a short
  attack layered over a synthesised sustain, imported cycles, a short grain source with deterministic position and
  pitch. Single cycles need no asset at all: their harmonics are parameters (`enth spectrum --cycle`, below).

## The file

```json
{
  "schema": 1,
  "generators": [
    { "id": "osc1", "kind": "osc", "params": { "wave": "saw" } },
    { "id": "attack1", "kind": "attack", "asset": "3f0c…64 hex…", "params": { "level": 80.0 } }
  ],
  "…": "…",
  "assets": [
    { "id": "3f0c…", "rate": 48000, "frames": 4800, "name": "click", "source": "synthesised: noise burst and click, enth content/tex",
      "licence": "CC0-1.0", "pcm16": "AAAB…" }
  ]
}
```

- **`assets`** is the last field of the file, written only when the patch has an entry, entries sorted by id. An
  entry: `id` (64 lower-case hex), `rate` (Hz, 8,000–192,000), `frames` (1–131,072), optional `name` (≤ 64 bytes),
  `source` and `licence` (≤ 256 bytes each), and `pcm16`, the samples: RFC 4648 base64 with padding of the
  little-endian `i16` samples. Reading skips ASCII whitespace inside `pcm16` (a hand-wrapped string); writing never
  emits any. An entry without `pcm16` is a **reference**: the asset is missing.
- **`asset`** on a module names the entry it plays, written only on a module that has one. Only the asset kinds take
  one (`ModuleKind::takes_asset`).
- **The id** is SHA-256 of the bytes `enth-asset-a1`, `rate` and `frames` as `u32` little-endian, then the samples as
  `i16` little-endian. It is the canonical PCM's hash, not the source file's: the same sound read from a WAV or a FLAC
  has one id, and so does a sound that went out through `enth asset extract` and came back.
- **Caps** (`enth_patch::asset`): 8 entries, 131,072 frames per entry and **131,072 embedded frames per patch**
  (256 KiB of PCM; 341 KiB of base64), so the plugin's `patch` field stays far below the session's 1 MiB limit with the
  rest of a patch beside it. References do not count.

## Missing and damaged assets

- An entry whose `pcm16` is absent, or whose data does not decode to `frames` samples that hash to `id`, loads as a
  **reference** (the second case is *damaged*; the bad data is dropped). The patch is valid: it loads, renders,
  saves and hashes. A module whose asset is a reference plays **silence** and costs nothing.
- Every CLI command that reads a patch adds a note per missing asset: its id, which modules play it, and the recovery
  command. `enth asset verify` lists them and exits 1 (a failed check) when one is missing or damaged.
- **Recovery** is by content: `enth asset add PATCH SOUND` decodes the sound, makes its canonical PCM, and if a reference
  in the patch has that id, fills it in. Any other sound is a new entry (bind it with `--to MODULE`).

## In memory, ops and hashes

- `Patch::assets` is an [`Assets`](../crates/enth-patch/src/asset.rs): `entries` (id → `Arc<Asset>`) and `uses`
  (module id → asset id). An `Asset` keeps its id, rate and frames private (made only from PCM, which computes the
  id, or as a reference) and its provenance public. A patch clone, an undo entry and an op share the samples.
- **Ops** (appended to `Op`): `SetAsset { id, asset: Option<Arc<Asset>> }` puts, replaces or removes an entry
  (removing one a module uses is `asset_in_use`; an asset whose id is not `id` is `bad_asset`; the caps are
  `too_many`); `UseAsset { module, asset: Option<AssetId> }` binds or unbinds (`unknown_asset`, `no_asset_input` for a
  kind without one). `RemoveModule` drops the module's binding; its inverse ends with a `UseAsset`. The wire verbs
  are `{"asset": "<id>", "to": {entry} | null}` and `{"use_asset": "attack1", "to": "<id>" | null}`; ids in input
  may be a unique prefix of 8 or more hex digits.
- **Effects:** `UseAsset`, and a `SetAsset` on an entry a module uses, recompile the plan; a `SetAsset` on an unused
  entry changes nothing audible.
- **`exact_hash` / `canonical_hash`:** the encoding is unchanged for a patch without assets. With assets, after the
  routes: `assets`, the entry count, each entry's 32 id bytes and a present flag; the binding count and each binding
  (module id, asset id). `canonicalise` drops unused entries and the bindings of disabled modules, relabels bindings
  with the module ids, and folds a module's asset id into its colour. Provenance only enters `identical`.

## Playing an asset (enth-dsp `sample`; as built in part 3)

- **At plan compile, never on the audio thread:** the samples (`i16 / 32768`, exact) get a 1 ms raised-cosine fade to
  0 at their end, are upsampled 2× with a linear-phase half-band Kaiser FIR (pass to 0.45 of the asset's rate, 90 dB
  designed, −88 dB measured from 0.55), then each **mip level** is the previous one low-passed at half its band and
  decimated by 2, so level `k` holds the content below `0.45·rate/2^k` at `2·rate/2^k` samples per second: every
  level is 2× oversampled; every filter's tails are kept. Each level then gets a 65-tap **pre-emphasis** FIR, the
  inverse of the read polynomial's droop (−5.8 dB at the top of the band without it; flat within 0.05 dB with it).
  `f64` and the pinned `libm`, a fixed order, rounded to `f32` once: the same bits on every target. Cached per thread
  by the asset id and shared by every module, plan and engine snapshot that plays it (behind an `Arc`), like `pad`'s
  tables: 8 times the PCM16 data in memory (2.1 MB at the cap) and about 50 ms per second of sound to build.
- **The read:** a 32.32 fixed-point position in the asset's own frames and a step per output sample of
  `ratio · asset_rate / sample_rate`, computed once per 32-sample segment from the segment's mean pitch; the level is
  the finest whose step is at most 2 of its frames (a coarser level at once, back only a semitone below: no flicker),
  and a level change cross-fades the two levels' reads over the segment; Niemitalo's 6-point 5th-order "optimal 2×"
  polynomial (2001; THIRD_PARTY_NOTICES.md), about 50 operations per sample, the same whatever the pitch. A band-limited
  saw transposed from two octaves down to three up measures no aliasing above PCM16's own floor (−88 dB):
  [dsp/attack.md](dsp/attack.md).

## The `attack` kind (part 3)

Kind 29, a hidden generator: its asset played once per note from `start`, at its own speed on every key or (with
`track`) at the note's pitch from `root`, following bends, to its end or to `length` and a `fade`; `velocity` sets how
much the note's velocity scales it. A note started inside the sound fades in over 1 ms and a mono retrigger fades the
old read out over 2.5 ms, so neither clicks. Without its asset, or with a missing one, it is silent and the patch still
plays. Its page is [dsp/attack.md](dsp/attack.md); its CLI is `enth asset add PATCH SOUND --to attack1` and the
`use_asset` op ([agent-cli.md](agent-cli.md#audio-assets-in-a-patch-enth-asset)).

## The `grain` kind (part 4)

Kind 30, a hidden stereo generator: its asset read as a cloud of short grains per voice, `density` a second of
`length` each, at regular onsets from the note-on, each from `position` plus a seeded scatter of `position_spread`,
at the voice's pitch (`track`, `root`, `semi`, `fine`, bends followed by every sounding grain) plus a seeded offset
of up to `pitch_spread`, under a raised-cosine window (`shape`) of at least 1 ms an edge, panned by a seeded
constant-power draw within `stereo_spread`. At most 8 grains sound at once per voice (the rest are skipped), so a
voice's work is bounded; the sum is scaled by $1/\sqrt{\text{overlap}}$. Every draw comes from the module's `seed`, its
id and the note's index, never the render seed, and the whole scheduler (its count, next onset and every sounding
grain's read and window) is in the module's state: an engine snapshot resumes the same grains. A grain that reaches
the sound's end fades out over 1 ms there. Its page is [dsp/grain.md](dsp/grain.md).

## In the editor (lane UIC)

A sound file dragged onto an `attack`'s or a `grain`'s card in the plugin's editor is stored exactly as `enth asset add
PATCH FILE --to <id>` stores it (the same decoder, mono mix, 16-bit quantisation, id and ops, from the shared
`enth-import` crate; enth-cli's `tests/asset.rs` compares the patch bytes), in one undo step, with the file's name as
the entry's `name` and no `source` or `licence` (the CLI's warning applies: set them with the CLI before sharing the
patch). A second drop replaces the module's sound and takes the old entry out of the patch when no other module plays
it (`asset add --to` keeps it until `enth asset strip`/`rm`: the editor does not leave entries behind a human cannot
see); the card menu's **Remove sound** unbinds it the same way. The card draws the sound as its waveform, with the
parameters that pick what plays as markers on it; a reference whose data is missing says "Sound data missing"
([editor.md](editor.md#the-waveform-attack-grain-lane-uic)). The file is read on the editor's `enth-sounds` thread,
never on the audio thread; the state the host saves carries the entry like any other.

## Imported cycles (part 2): no asset

A single-cycle wave is one period, so everything it is fits in 24 harmonic levels as long as it is band-limited and
its shape does not depend on its phases. `enth spectrum FILE --cycle` (or `--frame-length N --frame K|last` for one
frame of a wavetable file, which `--frame-length` must name: a file of more than 4096 samples is refused without it)
reads the period by an exact DFT and prints the list a `spectrum` or `pad` profile takes
(`--into spectrum1.a`, `pad1.b`), or with `--partials` the first 16 as a `partials` or `modal` bank, with the op that
sets it ([agent-cli.md](agent-cli.md#a-spectrum-from-a-sound-enth-spectrum)). The patch then holds parameters only:
nothing to embed, nothing to go missing.

**Where a true sampled cycle is needed instead** (the command names each case with its measurement, `needs_sampled_cycle`):

- **Power above harmonic 24** (1 % or more): a stepped (naive) saw keeps 2.5 % of its power there and a naive square
  1.7 %; a list plays them band-limited at 24 harmonics, which at low notes is audibly duller than the drawn wave.
- **The shape is in the phases** (the crest factor of the wave's own 24 harmonics 3 dB or more from the same
  magnitudes in sine phase): the list keeps magnitudes and `spectrum` plays them in sine or soft phases, so a wave
  that is peaky because its harmonics line up (the saw's magnitudes in cosine phase are about 6 dB peakier) sounds
  the same dry but drives a `dist`, `ott` or a filter's drive differently.
- **A scan through more than two frames**: `spectrum` and `pad` morph between two (A and B).

Such a wave would need a wavetable oscillator that plays imported frames as drawn: `wt` with a user table. That is
not built: `wt`'s tables are built in, and a user table would be an asset (one or more frames of 2048 samples, under
the caps above) that a new `wt` source reads at compile time into its mip-mapped frames, through the same model.

## Stage 0: does the design hold? (evidence from the code)

1. **Where an asset lives.** In the patch (above). The plugin's state is the patch text (`enth-plugin/src/state.rs`,
   docs/plugin.md "State"), so a state carries its assets with no plugin change. Sizes: the session refuses a
   `patch` field over 1 MiB (`enth-session/src/state.rs:59`, `MAX_FIELD_BYTES`); the cap of 131,072 frames gives at
   most 341 KiB of base64. CLAP saves through `clap_ostream` and VST3 through `IBStream`, neither with a limit; nice-plug
   wraps the field as raw JSON (no second escape).
2. **Nothing existing moves.** `PatchFile::assets` and `ModuleFile::asset` are `skip_serializing_if` empty / `None`, so
   `to_json` of a patch without assets is the same bytes; `fp2:` is FNV-1a of that text, so it does not move; the hash
   encodings append only when the patch has assets (the existing parts are length-prefixed, so a suffix cannot make two
   encodings collide); no kind gains a parameter and the two new kinds are appended and hidden, so layout 1 and 2, the
   S2a bank (template 1's JSON hash), the answer code's rows and `mask_v1.rs` do not change. The proof is the existing
   pinned tests passing unchanged: `enth-patch`'s `migrate` (fixture texts and `expected/*.hashes.txt`), `pre_f1m`,
   `canon`, the template and bank tests in `enth-solver`, every golden (`cargo xtask golden`, x86_64 and wasm32) and
   `cli-equal`; `tests/assets.rs` adds that a patch without assets writes no `asset` text and loads back to the same
   patch and hashes. As built: `enth-golden --update` reported every existing case `ok` after parts 3 and 4 and
   created only the five new `attack-*` and `grain-*` cases.
3. **The plugin.** Decoding happens in `enth_patch::file::load` (the host's main thread on a state load,
   docs/plugin.md); buffers are built in `enth_engine::plan::compile`, which already allocates and runs off the audio
   thread; retired plans go back on the return ring and are dropped off it. Undo holds ops with `Arc<Asset>`, and
   `History::begin_gesture` / `apply_all` clone patches whose entries are `Arc`s: no edit copies samples.
4. **Determinism.** Integer decoding; `f64` filter design and filtering with the pinned `libm` and a fixed loop
   order; `f32` reads with `+ − ×` only (no FMA: Rust never contracts); a fixed-point position; grain draws from
   `derive(voice seed, grain serial)`. All of it builds for wasm32 (`cargo xtask wasm-check`) and is pinned by goldens.
5. **Licence and provenance.** Each entry carries `source` and `licence`; `enth asset add` takes `--source`,
   `--licence`, and warns (`provenance_missing`) without them; `enth asset list` shows them. No bundled third-party
   samples: every asset in the repo is synthesised by enth's own code, its recipe in its `source`.

None of 1 to 4 needs an existing hash or a frozen layout to move, so the lane builds.
