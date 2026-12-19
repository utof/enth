# ADR-0009: A second source scales a route (`via`), a patch proposes its bend range, eight global effects

- Status: **Proposed** (lane VIA, 2026-12-15, Stage 0) — built as recorded under "As built"; accept when a listener
  has heard the starters that use it
- Date: 2026-12-15

## Context

Lane PST's seven starting patches (`content/starters/`) hit three limits of the patch model (its report, "Findings"):

1. **No source can scale how much another does.** A route's depth is a constant and `lfo` has no amount
   parameter, so the oldest performance gesture in synthesis (the mod wheel brings in vibrato, pressure deepens it, a
   macro sets how much an LFO or envelope does) cannot be patched. The sung lead fakes its Vibrato macro with
   `glottis.flutter` over a fixed ±7-cent LFO.
2. **The pitch-bend range is an instance setting** (`enth.plugin-state/1`'s `midi.bend_range`, lane PB), so a bass made
   for octave scoops cannot say so.
3. **`MAX_FX = 4`**, and the standard ending (`width`, `reverb_send`, `delay_send`, `safety`) uses all four.

The rule every lane followed holds here: the patch text, its canonical form and its hashes are pinned, so **every
existing patch must write, hash, fingerprint and render exactly as before**, and no existing kind gains a parameter.
ADR-0008 (lane TEX) is the model: an optional field, absent when unused, appended to the hash encodings only when
present. What the code pins (read for this ADR):

- `Route { src, dst, depth }` is built as a struct literal at **199 places in 114 files** (8 crates, xtask, tests);
  `RouteFile` at one (`file/convert.rs`). `Patch` literals: 3 (`Patch::init`, `canon::build`, `enth-learn`'s
  `check.rs`). `PatchMeta` literals: 16 without `..Default`.
- The file: `RouteFile` and `PatchFile` are `deny_unknown_fields`; an older build refuses an unknown field, as it
  refuses `assets` and an unknown kind.
- `exact_hash` / `canonical_hash` (`canon.rs`): length-prefixed parts, routes last, then TEX's `assets` suffix only
  when a patch has assets. The `fp2:` fingerprint is FNV-1a of `Patch::to_json`'s text.
- The engine (`enth-engine/src/modulation.rs`): per 32-frame segment, each routed destination takes
  `n = clamp(smoothed_norm + Σ depth · src, 0, 1)` in patch route order; macros and the mod wheel arrive smoothed
  (10 ms), pressure and timbre ramp over at most 10 ms, envelopes and LFOs step per segment.
- `MAX_FX` is read by: `Section::max_len` (validate, ops, `Position` parsing, the diff, the editor's Add menu), the
  answer code's compile-time width asserts (`enth-challenge/src/answer.rs`: a place is 4 bits, so a section may hold
  16; a target is `2 + the module's ordinal in the patch`, never a cap-based offset), the catalogue snapshot's
  `limits`, one parser test (`fx[4]` is `bad_index`) and one guard test in `enth-learn` (the 7 listed global-effect
  kinds outgrow one patch). The engine keeps the chain in a `Vec`; no bank, layout, mask, template or generator
  reads it (`random`'s generators and `mask_v1.rs` iterate the section; layouts 1 and 2 and the S2a bank are per
  template slot).

## Decision

### A. `via`: a route's depth scaled by a second source

1. **Patch text.** A route may carry `"via": "<source>"`, any text a route's `src` takes: a modulator id, `velocity`,
   `key`, `modwheel`, `macro1`…`macro8`, `pressure`, `timbre`. **Absent when unused** (`skip_serializing_if`), so a
   patch without one writes the same bytes and has the same `fp2:`. Schema stays 1.
   `{"src": "lfo1", "dst": "glottis1.fine", "depth": 12, "via": "macro4"}`.
2. **Meaning.** The route adds `(depth / 100) · src · via` to the destination's normalised position (in place of
   `(depth / 100) · src`), computed as `(depth · src) · via` in `f32`. Each source runs over its own span, as today
   (polarity belongs to the source): a unipolar via (a macro, the mod wheel, pressure, velocity, an envelope, a
   unipolar LFO or MSEG) sets how much of the depth applies, 0 to 100 %; a bipolar one (a bipolar LFO or MSEG,
   timbre, key) can also flip it. No curve and no offset (a later optional key; an MSEG is the curve).
3. **Sampled per segment**, like every source. A via never moves faster than its source already moves a route:
   macros and the wheel are smoothed, pressure and timbre ramped, so a jumping macro does not click through a via
   (measured below). A route without a via computes exactly the expression it computed before.
4. **Scopes.** A route's rate is the faster of its source's and its via's: a per-voice via (velocity, key, pressure,
   timbre, a voice envelope or LFO) may only scale a route into a per-voice destination (`route_rate_mismatch`, at
   `routes[i].via`); a global via (a macro, the wheel, a global LFO) scales any route. CLAP's per-voice macro offsets
   apply to a macro via as to a macro source.
5. **A route touches its via module.** A disabled via module silences the route (it contributes nothing, as with a
   disabled source); `RemoveModule` removes the routes it is the via of, and its inverse puts them back with their
   vias; `canonicalise` drops them. An LFO's `scope` change is checked against the routes it is the via of.
6. **Limits.** One via per route; the route count stays `MAX_ROUTES` = 64. A via on an audio route (a generator into
   `pm`/`am`) is refused (`via_on_audio_route`): its depth is a share of an audio signal, not a modulation.
   A generator or an effect is not a via (`not_a_source`).
7. **In memory: a side table, not a field.** `Patch::vias: BTreeMap<RouteAddr, ModSource>` (a route is unique by
   `(src, dst)`), as TEX kept asset bindings beside the modules: a field on `Route` would break 199 literals in every
   lane's code. Every entry names an existing route (`validate`: `no_such_route` at `vias`); ops keep that true.
8. **Ops.** One new op, appended: `SetVia { route, via: Option<ModSource> }`, inverse `SetVia` with the old one;
   effect `Structural` (a recompile: a via changes the matrix's shape, and it is a menu choice, not a drag).
   `RemoveRoute`'s inverse is `InsertRoute` then `SetVia`. Wire: `{"route": "lfo1 -> glottis1.fine", "depth": 12,
   "via": "macro4"}` (the route, then its via; `"via": null` takes it off) and the verb `{"via": "lfo1 ->
   glottis1.fine", "to": "macro4" | null}`, which is also the resolved form. `ops_between` sets each route's via after
   placing it.
9. **Hashes.** After the routes and TEX's asset part, **only when a patch has a via**: `vias`, the count, then per
   route with a via (in route order) its index and its source, encoded as a route source is. The canonical form keeps
   the vias of kept routes under the new ids; a via is part of its route's identity in colour refinement (its label)
   and in the twin test, so two patches that differ only in a via never canonicalise together.
10. **Engine.** The compiler resolves a via as it resolves a source; the matrix keeps vias in an array beside its
    terms and a flag per destination, so a destination with no via term runs the loop it ran before.
11. **Who sees it.** `enth get … routes` and op `means` print the via and the product's swing; `modulation_range`
    (the editor's depth arcs, `describe`) takes the product's span; the judge's pitch movers name the via and its
    setting. The solver, the S2a bank, the model layouts and the challenge generators never make a via and need not
    see one (nothing they produce or decode has one; a patch a solver refines keeps its routes' vias, because it
    edits values, never the route table). The answer code (duels) refuses `SetVia` as unencodable, as it refuses
    `SetAsset`: layout 1 is frozen.
12. **The editor.** The modulation overview's cell of a route with a via shows it (a mark and the via's name on
    hover); the cell's right-click menu sets or clears it (`Intent::SetVia`, one undo step).
13. **Summing several controls** (the sung lead's Vibrato macro, the wheel and pressure together) is one via that is
    itself a sum: an envelope whose `sustain` the controls drive (attack and decay at 0, so its output is the sum,
    clamped to 0..1, from the first milliseconds of a note; its release fades the vibrato after the note). No new
    kind.

### B. A bend range the patch proposes

1. **Patch text.** An optional top-level `"bend_range": 12` (whole semitones 0 to 96, as the instance's), absent when
   unused. In memory `Patch::bend_range: Option<u8>` (3 literals; `PatchMeta` would break 16).
2. **It changes no render** of an engine performance (the engine takes bends in semitones), so **no hash covers it**
   (like `meta`; `identical` does). `enth render` keeps its rule: the performance's `bend_range`, else 2. It never
   reads the patch's, so a capture rendered offline plays as the instance did, and no golden, render cache or
   `cli-equal` case can move.
3. **The proposal is adopted only by a deliberate load:** the editor's preset load (`Session::load_preset`) and
   `enth rpp apply` set the instance's `midi.bend_range` to it. A host state load (a project opening, the host's
   undo) never does: the instance's saved range is what the user had last. RPN 0 and MPE still win at play time, as
   now. Undoing the preset load does not undo the range (an instance setting is never an undo step; documented).
4. **Ops.** `SetBendRange { semitones: Option<u8> }`, appended; `NoAudio`. Wire `{"bend_range": 12}` / `null`.
5. **The CLI** prints it (`enth get`, `explain`), warns when a render's performance plays at another range, and
   `enth perf` keeps writing the range a performance was captured at.
6. **REAPER shows** no parameter for it (the range was never a host parameter); after a preset load or `rpp apply`
   the instance's saved state and the editor's MIDI menu show it.

### C. Eight global effects

`MAX_FX` goes from 4 to 8. It changes no existing hash, layout or golden: no persisted encoding is cap-based (the
answer code's target is a module's ordinal; its 4-bit place holds 16; a new code with a fifth effect is what its
docs already call "from a build with longer sections": `answer_too_new` on an older build), no generator, mask,
template, bank or layout reads the cap, and the engine's chain is a `Vec`. What moves is what states the cap: the
catalogue snapshot's `limits.fx`, the parser test for `fx[4]`, the `enth-learn` guard (rewritten on the voice
effects, whose 5 listed kinds still outgrow 4), the docs that say "4 effects", and the editor's Add menu, which offers
a fifth. `MAX_VOICE_FX` stays 4 (per-voice cost; not asked).

## Consequences

- A vibrato on the mod wheel, pressure or a macro is one route; several controls on one amount are an envelope in
  between. A patch with a via is refused by older builds (`unknown field via`); one without is byte-identical.
- The per-segment cost of a via is one source read and one multiply per voice; a patch without vias pays one flag
  test per routed destination per segment.
- Duels cannot carry a via; an answer code drops a proposed bend range as it drops `meta` (lane SFU, 2026-12-20: no
  render reads it). R3's models never propose either.
- A starter can carry an octave-scoop range, and one can add a chorus or an EQ after the standard ending's sends.

## Alternatives considered

- **A field `via` on `Route`**: 199 struct literals across 8 crates and every other lane's tests break; no gain over the
  side table, which the file writes on the route anyway.
- **A hidden "scale" (VCA) modulator kind** that multiplies two inputs and is itself a source: no format change to
  routes, but per use a modulator slot (8 in all; the sung lead uses 4), three routes instead of one, a bipolar input
  that must be routed at depth 50 to stay unclamped, a one-segment delay when it sits before its input in
  `modulators`, and nothing that tells a reader (or the judge, or the editor's depth arc) that the vibrato is on the
  wheel. Its one advantage, summing several controls, the envelope-as-amount recipe (A13) gives without a new kind.
- **Several routes per (src, dst), told apart by their via**: the route's identity is `(src, dst)` in every op, the
  editor, the engine's depth map, the canonical sort and the answer code.
- **A route as the destination of another route** (Vital-style modulation of a modulation amount): the most general,
  but a new address grammar, recursion, and every consumer of `ParamAddr` would need to learn it.
- **A list of vias summed** (`"via": ["macro4", "modwheel"]`): a string-or-array in the file for one recipe A13 covers.
- **B as a hashed field that `enth render` reads**: renders would depend on a value the plugin may not use (a state
  load keeps the instance's range), so `cli-equal` and captures would diverge; a hint that a deliberate load adopts is
  enough. **B in `PatchMeta`**: 16 literals. **B only as a printed note**: the plugin would still play bent-bass's scoops
  at ±2 after a preset load.
- **C at 6**: two free slots after the standard ending; 8 costs nothing more and leaves room for a chorus, an EQ, a
  compressor and a delay.

## How we'd know we're wrong

- Musicians reach for "base amount plus wheel" often enough that the envelope recipe feels like a workaround (then: an
  optional via offset).
- A host or a user is surprised that a preset load changed the bend range, or that a project reload did not.
- The editor's effect column with eight cards is unusable at the default size.

## As built

### A. `via` (lane VIA, 2026-12-15)

Built as decided above; what the code does, where:

- **Patch** (`enth-patch`): `Patch::vias` and `Patch::via` / `via_of`; the file's `RouteFile::via`; `validate::check_via`
  (codes at `routes[i].via`: `unknown_module`, `bad_index`, `not_a_source`, `via_on_audio_route` (new code),
  `route_rate_mismatch`; an orphan entry is `no_such_route` at `vias`); `Op::SetVia` and its wire forms; the
  `RemoveModule`, `RemoveRoute` and `scope` paths of A5; `ops_between`; the `vias` hash part and the canonical form's
  edge labels (`canon.rs`); `modulation_range` over the product's corners.
- **Engine** (`plan.rs`, `modulation.rs`): `Matrix::vias` beside the terms, `Dest::via` per destination; the old loop
  for every destination without a via. `tests/via.rs` (engine) checks, under `assert_no_alloc`, that a macro via at
  1 renders the plain route's bits and at 0 the bits of a route whose source is 0, a wheel and a pressure via, a
  disabled via, a global via on a reverb send, and repeatability.
- **Goldens:** four new cases, nothing else moved (`enth-golden` reports the 231 earlier cases `ok`, and `--update`
  wrote only the new files): `via-modwheel-vibrato` (an LFO on pitch through the wheel, the wheel moving),
  `via-envelope-sum` (A13: two macros and the wheel into an envelope's sustain, the envelope the via),
  `via-pressure` (MPE: one note's pressure scales its own vibrato, the other note's stays still),
  `via-global` (a chorus's mix through a macro and its rate through the wheel). The render-resume test covers them.
- **CLI:** `RouteOut::via` and the product's swing (`get … routes`, `apply`'s `ranges`, `combined`), the `via`
  change's `means`, `explain`'s via paragraph, the judge's pitch movers; schema ids kept (new optional fields).
- **Editor:** the grid cell of a route with a via draws `×` in its corner and says "Scaled by …" on hover; the route
  list writes `LFO 1 ×Wheel`; both right-click menus have "Scale by" (the sources the route can take: a global row
  offers only global ones) and "Not scaled"; one undo step (`tests/modulation.rs`).
- **Cost** (callgrind, `enth render`, 16 voices held 2 s, 8 routes into per-voice parameters): 370,638,530
  instructions without vias, 375,819,138 with a via on all 8 routes, +1.4 %: about 13 instructions per route with a via
  per voice per 32-frame segment. A patch without vias computes what it computed before (its goldens are
  bit-identical) and pays the flag test: `cargo xtask cost` on this branch against main 18b337a1, same machine,
  every case at 16 voices: the kinds' cases and `base_16v` / `init_16v` -120 instructions (-0.0003 %), `g1_16v`
  +0.20 %, `heavy_16v` +0.08 %, `heavy_safety_16v` +0.03 % (their routed destinations), `pad` +0.10 % (no routes; code
  layout). Every case stays far inside its hard limit (measured + 10 %).
- **Clicks:** a macro and a mod-wheel jump 0 → 1 → 0 through a via (a held envelope at 1 as the source, the control
  as the via) render the same samples, bit for bit, as the same jump on a direct route from the control: the largest
  sample step after either jump equals the steady sine's (0.0102 at 220 Hz, -6 dB); the controls' own smoothing
  carries over.
- **Not built:** CLAP's per-voice macro offsets reach a macro via exactly as they reach a macro source (the same
  `Src::Macro` read); no test plays one through the plugin.

### B. A bend range the patch proposes (lane BND, 2026-12-19)

Built as decided above; what the code does, where:

- **Patch** (`enth-patch`): `Patch::bend_range: Option<u8>` and the spec `catalogue::BEND_RANGE` (whole semitones 0
  to 96, default 2). The file's `PatchFile::bend_range` is read as a value against that spec, so its errors are the
  usual typed ones at `bend_range` (`out_of_range` for 97, `not_integral` for 12.5, `wrong_unit` for "12Hz",
  `bad_value` for `true`; `"12st"` and `"1oct"` read as 12; `null` as none), and written as a whole number after
  `slots`, absent when `None`: every fixture under `tests/fixtures/patch/v1` writes the same bytes (tested).
  `validate` checks the range. `Op::SetBendRange { semitones }` is appended (`NoAudio`; its inverse holds the old
  value), the wire verb `bend_range` is appended to `VERBS` (`{"bend_range": 12}`, `null`, any other key `bad_op`),
  and `ops_between` emits it last. **Hashes:** neither `exact_hash` nor `canonical_hash` reads it (tested: a patch
  with 12 hashes as the one without), `identical` (the full encoding) does, `canonicalise` clears it. The schema
  version stays 1 (an optional field; an older build refuses a patch that carries it, `unknown field bend_range`, as
  it does a `via`). The proptest generator emits the op (19 applies in the census).
- **Adopted** (`enth-session` `presets.rs`): `Session::load_preset` calls `adopt_bend_range` after the load: with a
  proposal it sets the instance's range (`set_bend_range`: `ShellRequest::BendRange`) and pushes `InstanceEdited` when
  the range changed; with none it does nothing; the MPE layout is never touched. It adopts also when the patch is
  already the preset (the load is deliberate; the user may have moved the range since). `load_patch` (every host
  state load) and an edit that sets the field never adopt it (tested, with the requests counted). **Undo:** the load's
  undo restores the patch (proposal included) and leaves the instance's range, as documented in
  [session.md](../session.md#the-bend-range-a-preset-proposes-lane-bnd) and [editor.md](../editor.md#the-midi-menu-lane-plg).
  Through the plugin (`tests_host.rs`
  `a_preset_load_adopts_the_patchs_bend_range_and_a_state_load_does_not`): a host state load of a proposing patch
  plays a full MIDI bend at ±2 (no `midi` object) or at the saved ±5, bit for bit as `enth render` at that range; the
  editor's preset load plays it at ±12 and saves `"midi":{"bend_range":12}`; after its undo the patch is the old one
  and bends still play at ±12.
- **`enth rpp apply`** (the one place it touches lane FXE's rpp code): `rpp.rs` `write_patch_with_range` and
  `with_bend_range`, which read the instance's MIDI settings with FXE's `Midi::of_state` and write `midi` as the
  plugin saves it (`Midi::state_json`: left out at 2 and MPE off, the MPE zones kept), and `cmd/rpp.rs` `apply`,
  whose verification expects the new range and whose note says what changed or why it could not (no `enth` field, or
  an `enth` field of another schema). `write_patch` is that with no range (`rpp audition` used it until lane SFU;
  see the follow-up below). The fingerprint covers the patch only, so it does not move. Tested in `tests/rpp.rs` on
  the CLAP and VST3 fixtures.
- **The CLI:** `get` lists `bend_range` with no address and prints it on request; `explain voice --patch` (and a
  `voice.*` parameter) says it in words and as `bend_range`; the change row of the verb says nothing audible changes;
  `render` adds `warnings` (and a stderr note) when a performance with a `bend` curve plays at another range than the
  patch proposes; `perf from-reaper` keeps the instance's range (what REAPER played) and notes a different proposal.
  New optional output fields only, bounded at 96 in the schemas, so every schema id stays. `tests/bend_range.rs`.
- **No render moved:** the same performance renders the same WAV bytes with a patch that proposes a range and with
  one that does not (`tests/bend_range.rs`, and the starter below: `make_checks.py` rewrote all seven expected hashes
  unchanged). No golden, render cache or `cli-equal` file changed; the gate's `enth-golden` and `cargo xtask
  host-render` (the engine's and the starters' `cli-equal` cases through the plugin) pass on them unchanged.
- **The starter:** `bent-bass` proposes 12 (`make_starters.py`), the one patch made for bends; the other six propose
  none, their bends being vibrato and small scoops. Its check case carries `bend_range = 12` in the inline patch and
  keeps its hash (the check plays the case as a host load, so at ±2, and its performance reads bends at 2). Its demo
  now reads its bends at 12, so the README's `enth render` gives no warning: the -200 cent scoops land at -199.95
  cents on the ±12 grid, a residual 86 dB under the signal (the largest half second, 68 dB under).
- **Not built:** a REAPER-hosted check that a preset loaded in a real editor window shows the range in the MIDI menu
  (the session and the plugin tests cover the path; the menu reads the instance).
- **Follow-up (lane SFU, 2026-12-20):** `enth rpp audition` now writes a candidate's copies with
  `write_patch_with_range`, as `apply` writes the project, so a candidate that proposes a range is heard at it (the
  baseline's copies keep the instance's; a note names the range, or why the instance's state could not take it).
  Tested in `tests/rpp_audition.rs` (`a_candidate_is_heard_at_the_bend_range_it_proposes`).

### C. Eight global effects (lane VIA, 2026-12-15)

`MAX_FX` is 8. What moved is what states the cap, nothing persisted: the catalogue snapshot's `limits.fx`, the
position parser's test (`fx[7]` parses, `fx[8]` is `bad_index`), `enth-learn`'s guard (now on the five listed voice
effects against `MAX_VOICE_FX` 4), the CLI guide's `fx (at most 8)`, `docs/dsp/catalogue.md`, `docs/editor.md` and
`docs/s2a-owner.md` (the phase and template records keep what was true then). The answer code's guards hold
(module cap 24, targets 26 of 64, places 8 of 16) and its tests and fixtures pass unchanged: they are written against
`Section::Fx.max_len()`. The editor tests' maximum patch now holds eight effects (comp and reverb 1 to 4, P1 kinds, so
it stays in layout 1): its effects lane scrolls by 1362 px at 1200 x 800 (440 with four), its snapshot is unchanged
(the lane's first cards are the same), and a new test adds effects from the header until there are eight and finds the
ninth disabled (`tests/add_module.rs`).

The starter that uses the fifth slot is `morph-lead`: a chorus before the standard ending on a new Chorus macro (mix 0
to 50 %; side against mid -12.8 to -9.2 dB, correlation 0.92 to 0.80, level -2.2 LU, `content/starters/README.md`).
The choir pad was tried first (an ensemble chorus on its Ensemble macro): on its PADsynth voices the chorus moved no
measure beyond what the pad's own spread does (side against mid, correlation and spectral movement within 0.1 of
main's), so it was left as it was.
