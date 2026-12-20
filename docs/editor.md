# The editor (`enth-ui::editor`, L7)

**The editor is one value, [`Editor`], that draws a layout's regions from the session every frame and turns what the controls ask for into session calls at the end of the frame.** It lives in `crates/enth-ui/src/editor/`, depends on the session only through `SessionView` and `SessionEdit` ([session.md](session.md)), and runs unchanged in the plugin window, in the dev window and in kittest. Lane ED1 built it (P1b, [phase-1b.md](phase-1b.md)) on UI-C's cards and widgets; ED2 added drag-to-modulate, depth arcs and handles, the route list, telemetry (knob rings, tile levels, the scope, spectrum and meters) and repaint gating; LV adds layout variants. Visual rules: [design-system.md](design-system.md). Decisions: [ADR-0002](adr/0002-ui-toolkit.md) and its 2026-10-19 note (layout as data, stable ids, keyboard focus).

## Files

| File | Holds |
| --- | --- |
| `editor/frame.rs` | `Editor`: the frame (regions → read models → components), `apply` (intents → session calls), the editor's view state, `FrameReport` |
| `editor/layout.rs`, `editor/layout/<name>.json` | `LayoutSpec`, `Layout`, `Region`, `Part`, `Size`, `Density`; the built-in layouts (`BUILTIN`; layout 1 is `lanes.json`; `dense.json` is lane EDS's, for S2a patches; `beside.json` and `learn_beside.json` are lane UIL's, drawn while a column is open at the window's right edge) |
| `editor/regions/` | the region components: `Header`, `Macros`, `CardRegion`, `Overview` (tiles beside the matrix), `SourceTiles`, `Matrix`, `RouteList` (ED2: the overview when the grid does not fit), `Output` (ED2: scope or spectrum, and meters), `Status` |
| `editor/modulate.rs` | drag-to-modulate (ED2): the `SourceDrag` payload, the drop check, drop targets, the depth handle |
| `editor/live.rs` | live feedback (ED2): the telemetry reader per open, the frame's fingerprint of visible live values, repaint gating |
| `meter.rs` | display maths for the output region (ED2): dB, the spectrum's FFT |
| `editor/cards/` | UI-C's catalogue cards; ED1 added `menu.rs` (right-click menu, "Type value…"), the shared `control` (also used by the header) and the overlay fields on `ParamView` |
| `editor/overlay.rs` | the no-op `Overlay` (emphasis normal, dimmed, hidden or highlighted; scores; a lesson's locks, `Layered`) |
| `editor/describe.rs` | undo steps in the editor's words, for the Undo and Redo tooltips |
| `editor/reserved.rs` | the lesson, challenge-bar and results regions behind the `learn` and `recreate` features |
| `editor/add_module.rs` | (lane AM) adding and removing modules: the card's "…" menu, the region menu, the dashed "+ Add" slot, the header's Add hook, the "Rename…" field, the status line's notes ([below](#adding-and-removing-modules-lane-am)) |
| `theme/sizes/editor.rs`, `modulation.rs`, `output.rs`, `add_module.rs` | the editor's size tokens (below; the middle two are ED2's, the last AM's) |
| `theme/sizes/dense.rs` | (lane EDS) `size.dense.*` and `Theme::dense()`: the sizes a dense layout draws its cards with ([below](#the-dense-layout-lane-eds-s2a-wave-5)) |
| `examples/dev_window.rs` | the dev window (feature `dev-window`) |
| `examples/frame_bench.rs` | instructions per editor frame, headless (ED2 added the live cases) |
| `crates/enth-plugin/src/editor.rs` | the plugin window: `EditorApp` and `Glue`, the plugin's handle on `Editor` |
| `editor/recreate/` | the Recreate UI (lane RUI): the challenge bar in the header row (`bar.rs`), the results drawer in the overview slot (`results.rs`), the randomizer settings page (`settings.rs`), the score overlay (`overlay.rs`), the editor's Recreate state and round intents (`state.rs`); tokens in `theme/sizes/recreate.rs` ([below](#the-recreate-ui-lane-rui)) |
| `editor/browser.rs`, `editor/browser/` | the preset browser (lane PBU): `Presets` (the editor's preset state), the header's Presets hook (`header.rs`), the browse panel (`panel.rs`), the Save dialog (`save.rs`), the crash notice and report (`crash.rs`); tokens in `theme/sizes/browser.rs` ([below](#the-preset-browser-lane-pbu)) |
| `editor/learn/`, `editor/layout/learn.json` | the Learn view (lane LUI, feature `learn`): the header's entry (`header.rs`), the editor's Learn state, intents and the lesson overlay (`state.rs`), the lesson pane (`pane.rs`), the lesson browser (`browser.rs`), the built-in layout `learn`; tokens in `theme/sizes/learn.rs` ([below](#the-learn-view-lane-lui)) |
| `editor/create/` | the Create view (lane PUI, feature `create`): the header's entry (`header.rs`), the editor's Create state, intents and the browser's seam (`state.rs`), the panel's column (`panel.rs`), the drop zone and the intake's findings (`drop_zone.rs`), the folder browser (`browser.rs`), the progress and Cancel (`progress.rs`), the K tiles (`tiles.rs`), the compare area with the A/B against the upload (`audition.rs`); tokens in `theme/sizes/create.rs` ([below](#the-create-view-lane-pui)) |
| `editor/duel/` | the duel card (lanes SKD, then DUI; feature `duel`): its entry points and rows (`card.rs`), the editor's duel state, intents and the seam to the shell (`state.rs`), the share line and the copy buttons (`share.rs`), the paste box, **Paste** and Read (`paste.rs`), verification and the two results side by side (`verify.rs`), the sealed answer's buttons (`answer.rs`), the history list (`history.rs`); tokens in `theme/sizes/duel.rs` ([below](#the-duel-card-lane-dui)) |
| `editor/ear/` | the Ear view (lane EUI, after lane SKE's skeleton; feature `ear`): the header's entry (`header.rs`), the editor's Ear state, intents, records and the drill player's loop (`state.rs`), the column (`panel.rs`), the round types (`rounds.rs`), the replay with the answer (`replay.rs`), thresholds and the practised-days calendar (`progress.rs`); [below](#the-ear-view-lane-eui) |
| `editor/cards/bodies.rs`, `editor/cards/bodies/` | (lane UIB) the card-body registry and the purpose-made bodies: the harmonic bars of `spectrum` and `pad` (`harmonics.rs`), the partial table of `partials` and `modal` (`table.rs`); their pictures are in `cards/shapes.rs`, their tokens in `theme/sizes/bodies.rs` ([below](#card-bodies-lane-uib)) |
| `editor/midi.rs` | (lane PLG) the header's MIDI menu: the instance's pitch-bend range and MPE mode, `MidiView`, `Intent::BendRange` and `Intent::Mpe` ([below](#the-midi-menu-lane-plg)) |
| `editor/experimental.rs`, `editor/browser/starters.rs` | (lane UIA) the hidden module kinds behind the "Experimental modules" switch and their plain lines; the starting patches' lines in the browser, from their README ([below](#starters-and-experimental-modules-lane-uia)) |

## The frame

The shell owns the protocol; the editor is the middle of it ([plugin.md](plugin.md#the-editor), [session.md](session.md#who-calls-what-on-which-thread)):

1. read the host's values (plugin only);
2. lock the session: `pump`, `fold_host`;
3. **`Editor::frame`**: read the telemetry tap (`Live::refresh`, never waiting for the audio thread), cut the window into the layout's regions, build each region's read model from `SessionView::patch` and the telemetry (nothing is cached across frames), draw the components, ask egui for the next frame only if visible live data changes (`Live::schedule`), then apply the frame's intents through `SessionEdit` (`Editor::apply`);
4. `drain_requests` into a local buffer; **unlock**;
5. forward `ShellRequest::Host` writes to nice-plug's `ParamSetter` (begin, set, end).

`Editor::frame` never pumps, folds or drains. The shell calls `Editor::open(session, theme)` at every `build()` (live feedback starts: a telemetry reader over the session's tap, enabled) and `Editor::close()` when the window closes (the tap stops publishing). The plugin draws it on egui's root `Ui` (the whole window; the editor paints its own background). An editor preset load is `Session::load_patch` under the lock, never `GuiContext::set_state` (`enth-plugin/clippy.toml` bans it); the dev window's `--patch` takes that path. (Planned, 2026-10-20: the preset browser's load becomes `Session::load_preset`, one undo step delivered like a load, with no host writes; [below](#planned-for-r1-and-s1-2026-10-20).)

### Intents

Components never touch the session. They push `Intent`s; `apply` runs them in order:

| Intent | Session call |
| --- | --- |
| `Begin(grip)` … `Set`/`SetMacro`/`SetDepth` … `End(grip)` | `begin_gesture`, edits inside the gesture (one undo step, one host gesture per slotted parameter or macro), `end_gesture` |
| `Set` outside a gesture (double-click reset, a typed value, "Reset to default") | one `edit`, one undo step |
| `Select`, `Toggle`, `Enable`, `Unroute`, `Route`, `Automate`, `StopAutomating` | one `edit` each, no gesture |
| `Undo`, `Redo` | `undo`, `redo` (each ends an open gesture first) |
| `ShowMore` | editor view state only |
| (lane AM) `AddModule`, `RemoveModule`, `MoveModule`, `Duplicate`, `Rename`, `MakeAmpEnv` | one `edit` each, no gesture: one op (`AddModule`, `RemoveModule`, `Move`, `AddModule` of a copy, `SetLabel`, `SetAmpEnv`) and one undo step, through the session's structural path (a recompiled plan) |

`SetDepth` comes from a matrix cell, a route-list cell or a knob's depth handle, always inside `Begin(Grip::Route)` … `End` (one undo step; the session sends depth events, so a depth drag never recompiles unless the depth goes to or from 0). `Route` is a source dropped on a control: one `InsertRoute` at `DEFAULT_ROUTE_DEPTH` (25 %). `Unroute` comes from a matrix cell's double-click, a route-list cell's double-click or menu, and every control's "Remove … modulation" item. A gesture still open when no pointer button is held is closed (the control that opened it vanished); every `build()` and `editor_closed` close it too. An edit the session refuses changes nothing; its hint shows at the right end of the status line.

### A patch replaced under the editor (lane FXC)

Review 2's F9: a `pad` stroke's held edits, taken on one patch, were written into the patch a host state load brought in the middle of the stroke, and a knob, a table cell or a marker dragged across a load went on writing into the new patch. **What the editor holds for a patch now belongs to that patch's generation** (`SessionView::patch_generation`, [session.md](session.md#host-state-loads-and-the-history)), and is dropped when the whole patch is replaced, never written into the new one:

| Held for the patch | When the patch is replaced |
| --- | --- |
| A drag (a knob, a table cell, a marker, a depth handle, a macro) and its held `pad` edits | its gesture is closed with nothing written in it, the held edits are dropped, and the values its control sends until the pointer's release are dropped too |
| "Type value…" or "Rename…" being typed | the field closes; Enter afterwards does nothing |
| A source's ⊕ being dragged onto a control | the drag ends: its drop makes no route |
| A sound file being read | its result is ignored when it comes, and the status line says "The patch changed while a dropped file was read: drop it again" |

The editor checks the generation at the top of every frame (a host state load comes between two frames) and before each intent. **An editor preset load ends an open drag first**: a ◀ ▶ step, a click or ▶ held while a drag is open hands the session the drag's held edits in the patch they were made on, as their own undo step, before the load's. Tests: `tests/guards.rs` (`f9_*`, one per row, the review's `pad` case and the preset load).

### What the controls do

- **Every parameter control** (knob, stepped knob, segmented control, switch; the header's inline knobs too) has the same right-click menu:
  - **Type value…** floats a text field over the control, filled with the value as shown and selected. Enter parses units in either form ("1.2kHz", "1.20 kHz", "A4", "−12 st" with the U+2212 minus the editor displays) and makes one edit. A value that doesn't parse keeps the field open with the parser's hint under it ("✗ write a number in hz, e.g. …"). Escape, or a click elsewhere, cancels. The field is named "<Parameter> value" for accessibility; one is open at a time, in egui memory under `ids::entry()`.
  - **Reset to default (value)**.
  - **Automate** exposes the parameter as the lowest free host slot (`bridge::free_slot`; a slot that already drives it is reused, F1b decision 4). Then the menu reads "Automated by slot N" and offers **Stop automating**. Structural parameters (they recompile the plan) are not automatable, and the disabled item says why.
- **Remove … modulation**: one item per route into the parameter ("Remove Env 2 modulation (+40 %)"), each one undo step (ED2).
- **The status line** reads the hovered or dragged control: "Filter 1 › Cutoff 1.50 kHz Env 2 +40 %, Vel +10 %", plus "automation slot N" when a slot drives it. Its whole text is its accessible name ("Status: …").
- **Header**: wordmark, patch name, Undo and Redo with the step's name in the tooltip ("Undo Filter 1 › Cutoff"), and the built-ins a layout places there as inline knobs (layout 1: master level). Keyboard undo waits for a captured-shortcut fork patch (ADR-0002), so the buttons are the way to undo on Linux.
- **Envelope sculpting** (UI-C): the attack peak, the decay and sustain corner (one gesture over two addresses) and the release end are handles on the knobs' own power scales, so curve and knobs stay in sync both ways.
- **Drag-to-modulate** (ED2, `editor/modulate.rs`; the layout handoff's §4). Drag a source tile's ⊕ onto a control: an orange wire follows the pointer; every parameter control checks itself against the dragged source once per frame (`modulate::check`, the patch's own route rules) and shows it: a **target** is outlined in orange (filled while the pointer is over it, and the status line says "Drop to modulate it from Env 2 by +25 %"); a parameter the source already drives is outlined faintly ("Env 2 already modulates it (+40 %)"); anything else is **refused, visibly**: drawn dimmed, and hovering it names the reason with a not-allowed cursor. A per-voice source (envelope, voice LFO, velocity, key) on a global destination (an effect, a global LFO, the master) says "LFO 1 runs per voice and Reverb 1 is global: only a global LFO, a macro or the mod wheel can modulate it"; a parameter that is not modulatable says so; the 64-route limit says so. A drop makes the route at 25 % (`enth_patch::modulation::DEFAULT_ROUTE_DEPTH`), one undo step. Escape cancels a drag (egui).
- **Depth arcs and the depth handle** (ED2). A routed knob shows a thin orange arc on its modulation ring, the span its routes can reach (`enth_patch::modulation_range`: base plus each route's depth over its source's polarity span, clamped), and, while the engine runs, the thick live arc from the value to the modulated value now (telemetry, the display voice's). The orange dot on the ring is the **depth handle** of the knob's newest route (at value + depth): drag it up or down (Shift for fine) to set that route's depth; the other routes are edited in the overview. Its accessible name is "<label> depth from <source>" ("Cutoff depth from Vel").
- **A disabled module dims as a whole** (UI-C, owner requirement): stripe, title, display, knobs and values at `state.disabled_opacity`; the controls stay editable.

## The layout seam

**A layout is a value, not code.** A `LayoutSpec` is JSON (`"schema": "enth.layout/1"`): a tree of rows and columns whose leaves are regions, sized by theme tokens or shares, plus a placement table that says which part of the patch fills which region. The built-in layouts are files under `src/editor/layout/`, embedded with `include_str!` and listed in `layout::BUILTIN`; a file named by `ENTH_LAYOUT` has the same form, so layouts switch without a rebuild.

```json
{
  "schema": "enth.layout/1",
  "name": "lanes",
  "margin": {"token": "space.gap"},
  "gap": {"token": "space.gap"},
  "root": {"rows": [
    {"size": {"token": "size.bar.header"}, "cols": [
      {"size": {"share": 1}, "region": "header"},
      {"size": {"token": "size.output.width"}, "region": "output"}
    ]},
    {"size": {"token": "size.bar.macros"}, "region": "macros"},
    {"size": {"share": 1}, "cols": [
      {"size": {"share": 1}, "rows": [
        {"size": {"token": "size.card.generator_height", "count": 3}, "cols": [
          {"size": {"share": 1}, "region": "sources", "arrange": "strips"},
          {"size": {"token": "size.card.lane_width"}, "region": "voice_fx", "arrange": "lane"}
        ]},
        {"size": {"token": "size.editor.band_height"}, "region": "modulators", "arrange": "band"},
        {"size": {"share": 1}, "region": "overview"}
      ]},
      {"size": {"token": "size.card.lane_width"}, "region": "effects", "arrange": "lane"}
    ]},
    {"size": {"token": "size.bar.status"}, "region": "status"}
  ]},
  "place": [
    {"part": "generators", "region": "sources"},
    {"part": "voice_fx", "region": "voice_fx"},
    {"part": "voice", "region": "effects"},
    {"part": "fx", "region": "effects"},
    {"part": "modulators", "region": "modulators"},
    {"part": "master", "region": "header"}
  ]
}
```

| Piece | Values |
| --- | --- |
| Regions | `header`, `macros`, `sources`, `voice_fx`, `modulators`, `effects` (the four card regions), `overview` (source tiles beside the matrix or the route list), `output` (ED2, optional: scope or spectrum, and the stereo meter), `status`; reserved: `lesson` (feature `learn`), `challenge_bar` and `results` (feature `recreate`), which draw an empty panel in P1b |
| Parts | `generators`, `voice_fx`, `voice`, `modulators`, `fx`, `master` |
| `arrange` (card regions) | `strips` (full-width strips, top to bottom), `lane` (lane cards top to bottom), `band` (lane cards left to right); default per region |
| Sizes | `{"token": "<path>"}` with an optional `"count"` (count copies with the layout's gap between them: three generator strips are 3 × 96 + 2 × 8 = 304 px), or `{"share": n}`. A token path is any number in the theme's serde form (`size.*`, `space.*`) |

**No pixels in a layout.** Region sizes are tokens or shares, as everywhere in the editor ([design-system.md](design-system.md)). A variant that needs a region size of its own adds a token to `theme/sizes/editor.rs` (with a serde default).

**The rules** (`Layout::new`, each refusal names where): the schema matches; every child of a row or column has a size; a gap is a token; a region appears at most once; `header`, `macros` and `status` are there (Undo and Redo live in the header, the macros are host parameters, the status line is the help); every part is placed exactly once, in a card region of the tree (`voice` and `master` may also go in the header, as inline knobs); `arrange` only on card regions; every token resolves to a number.

**Geometry** (`Layout::regions`, every frame): token sizes first, each clamped to what is left (a small window cuts the last fixed children first), then shares split the rest in whole pixels. A card region scrolls on its own when its cards don't fit, so a layout needs no minimum sizes; `FrameReport::overflow` says by how much. **No card is cut sideways** (lane UIL, [below](#beside-a-column-no-card-is-cut-sideways-lane-uil)): a strip wraps its knob cells by its width, a band wraps its cards into rows, a lane's cards are the lane's width, so what does not fit scrolls down.

**Stable ids.** Every control interacts under an id made from what it controls (`cards::ids`: a module id and a parameter address, a macro index, a source), never from where it is, so a re-layout keeps drags, hovers, the "Type value…" field and egui's memory. Tested: 59 of 59 controls of the P1 default keep their ids (and their AccessKit node ids) across two layouts, most of them in another place, and a knob drag continues through a layout switch in the middle of it, as one undo step.

**Choosing a layout.** The plugin, at every open of the window: `ENTH_LAYOUT` (a built-in's name or a file) if set and valid, else the built-in named in the `enth` field (`ui.layout`, `"lanes"` by default), else layout 1. A refused file is named on the status line. **Layout 1 gives way to `dense` for a patch of S2a kinds** (lane EDS; [below](#the-dense-layout-lane-eds-s2a-wave-5)): only while the editor's own layout is layout 1, `ENTH_LAYOUT` is not set and the shell turned `Editor::set_auto_dense` on (the plugin does at every open; `Editor::new` leaves it off, so a test or a layout file draws exactly the layout it is given). The dev window: `--layout NAME|FILE` or `ENTH_LAYOUT`, F2 for the next built-in (`dense` is one), F5 to reload the file; it does not switch by itself.

### Layout 1, "lanes"

The owner liked the visual design but not the placement and information architecture (layout handoff §3). Layout 1 keeps every component and tries the handoff's cheap fixes:

| Handoff §3 hypothesis | Layout 1 |
| --- | --- |
| 1. The signal flow doesn't read (a filter between oscillators, an envelope among the sources) | Signal order along the top of the body: sources (strips) → the filter lane → voice settings and effects (lane), master level at the header's right end. No filter or envelope among the sources |
| 2. Modulators are split | Envelopes and LFOs together in one band under the signal path; the source tiles (with velocity, key, the mod wheel) right under them |
| 3. The lesson pane and the matrix take prime space | No lesson pane in Play (a Learn layout places the reserved `lesson` region); the matrix sits in the overview, bottom left |
| 6. The scope and spectrum compete with the source tiles | (ED2) The scope or spectrum and the meter sit in their own `output` region right of the header, next to the master level; the tiles keep the bottom row |
| 7. The generator column scrolls | Three generator strips fit; no module region scrolls at the P1 default |

Hypotheses 4 (focal point), 5 (the effects lane) and 8 (the macro bar's weight) are left to the Claude Design variants (lane LV).

**Measured at 1200 × 800, the P1 default patch** (two oscillators, noise, a filter, two envelopes, two LFOs, a compressor and a reverb: the G1 reference patch), `tests/editor.rs::nothing_scrolls_at_1200_by_800_for_the_p1_default`:

- No module region overflows: sources 304 px for three 96 px strips, the filter lane 304 px for a 251 px card, the effects lane 642 px for voice (159), compressor (223) and reverb (223), the modulator band 224 px for envelope cards of 223 and LFO cards of 207.
- The overview gets 956 × 98 px: the header, macro bar and status bands (40 + 56 + 22 px and their gaps) plus the signal row (304) and the modulator band (224) leave 98 px of the 800. The source tiles fit in one row (544 × 85 px).
- **Nothing scrolls, the overview included** (ED2; `tests/modulation.rs::the_overview_fits_the_p1_default_at_1200_by_800_as_a_route_list`). The sources × targets grid would need 320 × 161 px for the patch's 7 routed targets and 6 sources (ED1 measured it scrolling by 63 px), so the overview shows the same routes as a **compact route list** in the 404 × 98 px panel: two columns of at least `size.modulation.route_min_width` (176) px, four rows of 16 px, 97.3 px with the caption. Eight routes fit; a ninth scrolls the list by one row. The grid comes back wherever it fits (a 1200 × 1000 window, `the_maximum_patch_shows_the_grid_where_it_fits`). Moving the macro bar into the header row (48 px) was not needed.
- At the maximum patch (4 generators, 4 voice effects, 8 effects, 8 modulators) every card region scrolls on its own (sources by 104 px, the filter lane by 723, the effects lane by 1362 (440 with the 4 effects allowed before lane VIA), the band down past its first row of four cards: lane UIL made a band wrap, where it ran 860 px past its right edge), and so does the overview (the tiles by 51 px, eleven of them in two rows; the routes by 63 px).
- The output region takes `size.output.width` (208) px of the header row, so the header's master knob sits 216 px further left than in ED1's layout 1; osc 1's Level knob (REAPER's `dirty-flag` scenario point, 366, 178) does not move.

Snapshots: `crates/enth-ui/tests/snapshots/editor_lanes_p1.png` and `editor_lanes_max.png` (`tests/editor_snapshots.rs`, lavapipe, kittest's default threshold).

### The dense layout (lane EDS, S2a wave 5)

**Layout 1 does not fit an S2a patch, so S2a patches get a second layout, `dense`, through this seam.** Measured at 1200 × 800 with "More" closed (`Editor::report().overflow`, px a region scrolls by; layout 1 as it is after this lane dropped the empty 40 px display slot of the kinds that draw no picture, which saved 144 px in the growl reference's voice lane):

| Patch (file) | modules | Layout 1 overflow | `dense` overflow |
| --- | --- | --- | --- |
| G2 growl reference (`tools/test-host/golden/enth-plugin.g2.patch.json`) | 11 | voice_fx +335.9, modulators +34.7, effects +380.3 | **none** |
| report 04 s03 reese (`content/templates/s2a/sketches/`) | 8 | voice_fx +201.2 | **none** |
| s02 wobble, eighth notes | 8 | voice_fx +201.2 | **none** |
| s04 FM growl | 10 | voice_fx +638.4, modulators +34.7, effects +241.4 | voice_fx +122.0 |
| s05 riddim | 11 | voice_fx +383.9 | modulators: the fifth card wraps to a second row and the band scrolls down (lane UIL; EDS measured 176 px sideways), overview.tiles +3.3 |
| s08 neuro | 12 | voice_fx +459.9, effects +197.6 | sources +125.2, modulators as s05's, overview.tiles +3.3 |
| s09 foghorn | 12 | voice_fx +459.9, modulators +34.7, effects +376.4 | sources +62.6, effects +16.0 |

The brief asked for the growl reference, a reese and a wobble: all three fit and nothing scrolls. The other four sketches do not (twelve modules, a second wavetable strip, a third lane of effects); they are reported, not hidden. A *focus region* (one card enlarged, the rest as headers) would take them; see "For the next lanes".

**Why a second layout and not a focus region.** The growl reference overflows layout 1 in three regions, each by more than its own height, so it needs smaller cards everywhere, not a bigger place for one. A focus region would also add a `Region` variant, a second way to show a card and a click before a control can be moved; a dense layout draws the *same* cards, widgets and ids with smaller tokens, so drag-to-modulate, depth handles and rings, the right-click menu, "Type value…", overlays and every test by label work in it as they do in layout 1. The cost is that a dense card has nothing left over for pictures (the strips' displays shrink, the envelope's picture is the same editable widget at 28 px).

**What `dense` is** (`layout/dense.json`, `theme/sizes/dense.rs`):

- `LayoutSpec.density` (`"dense"`, written to a file only when dense; a file without it reads as normal). `Editor::frame` hands a dense layout's card regions and macro bar `Theme::dense()`: the same theme with `size.knob.diameter` 28 (layout 1: 36), `size.knob.cell_width` 48 (56), the title row 20 (24), generator strips 84 (96) with 96 × 28 displays (128 × 40), the macro bar 44 (56), `size.control_height` 20 (24), and `text.value` one step smaller so a value fits the cell. All of it is `size.dense.*` tokens (the table below); nothing in a layout file is a pixel.
- The body is three columns: the left share holds the generator strips (`size.dense.strip_height` × 3), the modulator band (`size.dense.band_height`, 224: unchanged, the tallest modulator at dense sizes is the MSEG with its points) and the overview; then two lanes, `voice_fx` (the voice filters and the voice card) and `effects`, each `size.card.lane_width` (220) wide and the whole body tall. Layout 1's one lane of filters next to the strips cannot take a distortion, a ladder, a formant and the voice card.
- A dense card shows **every basic and intermediate control** and the PM and AM inputs, with no click (`CardView.visible` is at least `VISIBLE_TIER`, `audio_shown`): a `wt` that layout 1 folds behind "More" (18 parameters, 5 basic) shows 13 here, in two rows of strip cells (`Card::fit_rows`: a dense strip wraps its cells by the width it is given, layout 1 by the constant `STRIP_ROW_CELLS`). "More" still opens the advanced rest (the MSEG's 51 point parameters), and a region then scrolls by itself as in layout 1.
- **Short labels** for the 48 px cells: `present::DENSE_LABELS` and `DENSE_ITEMS` (`Feedbk`, `Key trk`, `Semi`, `Reso`, `Hi gain`, `Asym`, `Decim`, …), used only when a card is dense so layout 1's snapshots keep their text; the segmented rows of `ladder`, `chorus` and `mseg` use shorter items in both layouts (`LP 24`, `Ens`, `Once`, `Sustain`), because their rows were cut at 220 px in layout 1 as well. `tests/s2a_density.rs` measures every label, every enum item and the default, minimum and maximum value of every parameter of every card kind against the cell, and every segmented row of the growl reference against its card.
- **Known limits.** A float in a log range with three significant digits at its low end ("0.108 Hz", "0.143 ms" on a chorus or phaser) is up to 8 px wider than the cell and ends in an ellipsis; the status line reads it in full. With "More" open a region scrolls. The growl reference has about 8 px of vertical slack in the voice lane at 800 px (nothing scrolls down to 790; at 780 the voice lane scrolls by 8.4 and the overview's grid by 3.3), so the minimum window stays 1200 × 800.
- **Selection.** `Editor::set_auto_dense(true)` draws `dense` in layout 1's place while the patch holds a module of one of `holds_s2a`'s eleven kinds (`dist`, `wt`, `ott`, `comb`, `formant`, `mseg`, `chorus`, `phaser`, `eq`, `delay`, `ladder`: a list, not `ModuleSpec::hidden`, which INT-S2a clears per kind). A P1 patch is drawn by layout 1 whatever the policy: same regions to the pixel, no idle frame more, every existing snapshot unchanged (two changed for the ⊕ handle below). `FrameReport::density` says which was drawn.

Snapshots: `editor_dense_g2.png` (the growl reference at 1200 × 800 in `dense`; `tests/s2a_density.rs`).

### Beside a column: no card is cut sideways (lane UIL)

**The rule: a module card is never cut at its side and never squeezed. Beside a column the cards go compact and stack in lanes; what the height cannot hold scrolls down its own region.** The live check of 2026-12-05 opened the Create panel over a full patch at 1200 × 800 and saw layout 1's cards cut: the strips, squeezed to 408 px, lost their fifth cell (a stray "5" was all that showed of Osc 2's width), and the modulator band showed half of its third card ("Mo", "Uni", "G") and none of its fourth. The same was true beside the duel card, the Ear panel and the lesson pane (where an oscillator showed four of its eight controls). A column takes 320 or 340 px, and layout 1 needs all of 1200 px ([the minimum window](#the-minimum-window)).

Two things keep the rule:

1. **Reflow, in every layout** (`regions/cards.rs`, `cards/card.rs`). A **strip** never puts more knob cells in a row than its width holds: narrower than its row of `STRIP_ROW_CELLS`, it wraps them (a dense strip always did, `fit_rows`). A **band** narrower than its cards wraps them into rows of what fits (whole `size.card.lane_width` cards with the gap) and scrolls down; its "+ Add" slot follows the last row, as tall as that row. A lane's cards are the lane's width. So a card region's overflow is on the y axis only; the x axis reports the one case left, a region narrower than one card (a lane under `size.card.lane_width`, a strip under its display and one cell: `cards::strip_min_width`, which the report did not list before). At 1200 × 800 and wider, layout 1 and `dense` draw as they did for every patch whose band fits.
2. **A layout for the narrower body** (`Editor::frame`). While the Create panel, the duel card or the Ear panel is open, layout 1 (and `dense` in its place for an S2a patch) gives way to the built-in layout **`beside`** (`layout/beside.json`, density `dense`): the generators as strips over the overview, then two lanes the body's height, `effects` (the filters, the voice settings, the effects) and `modulators`. A layout of the shell's own (`ENTH_LAYOUT`, any name but `lanes`) is kept and reflows. Beside the **lesson pane** alone the layout `learn` keeps its full-size cards (a lesson names its controls in full, and its steps hide what they do not use) and reflows; with the lesson pane **and** a column, **`learn_beside`** (`layout/learn_beside.json`, dense) stacks the strips, the filter and effects lanes side by side and the band in the 528 px the two leave, where `learn` gave the strips 72 px.

**Why this and not the others.** *The column over the layout* hides the effects lane and cuts the filter lane in half, so their controls cannot be used while the column is open. *One sideways scroll of the body* (or of the band, as it was) is what the check reported: cards cut at the viewport's edge, with a floating bar nobody sees. *Compact cards alone* (`dense` as it is) leave the band 388 px for four 220 px cards. Compact cards in lanes keep every control whole and in reach with the wheel, and the dense cards are the same widgets and ids (drag-to-modulate, menus, "Type value…", tests by label).

**It cannot all fit at 1200 × 800, and the report says by how much.** Beside a column the body is 844 or 864 px by 654; the P1 default's dense cards need two lanes of 688 and 748 px beside 393 px of strips, and no arrangement of whole cards closes that (three lanes with the generators as lane cards need 904 px of width; the macro bar in the strips' column still leaves the modulators 42 px over). Measured with `Editor::report()` (`tests/columns.rs`):

| At 1200 × 800, the P1 default | What scrolls (down only) |
| --- | --- |
| Beside Create, the duel card or the Ear panel (`beside`) | the effects lane by 34 px, the modulators lane by 94 px; the strips fit; the overview shows every source tile over the route list, which scrolls by 3 px |
| Beside the lesson pane (`learn`) | the strips by 144 px (their cells wrap to two rows), the band by 214 px (its cards wrap to two rows), the effects lane by 84 px |
| Beside the lesson pane and Create (`learn_beside`) | the strips by 217 px, the effects lane by 369 px, the band by 175 px; the overview row by 51 px (tiles) and 63 px (routes), as before |
| Init, beside any of them | nothing |
| From 1200 × 900, beside Create, the duel card or the Ear panel | nothing; at 1920 × 1080 nothing beside the lesson pane either |
| The maximum patch, beside any of them, at 1200 × 800 and 1920 × 1080 | every region scrolls down; nothing sideways |

**The overview beside a column** (`regions/overview.rs`). A wide overview puts the source tiles beside the routes; in the 388 to 408 px by 251 px that `beside` gives it, the tiles' half held two to a row and the last tile scrolled out of sight. A wide region now stacks the tiles over the routes when the tiles do not fit beside them, or would leave the routes less than one column of the list (`size.modulation.route_min_width`), and the tiles are whole that way: the tiles are the drag sources, so they come first, and the route list keeps its caption and two rows at least. Regions as short as layout 1's (98 px) cannot stack and draw as before.

**Tests.** `tests/columns.rs` (features `create,learn,ear,duel`; the lane gate builds without `ear`, so run it with the four): each column opened by label over a real `Session`, over the P1 default and the maximum patch, at 1200 × 800 and 1920 × 1080: the overflow report has nothing on the x axis of a card region, **every named control that shows in a card region lies inside the region's width** (the check that finds a cut control: it passes for layout 1 without a column too), the y figures above are pinned, a layout of the shell's own is kept. Snapshots: `editor_beside_create_p1.png`, `editor_beside_duel_p1.png`, `editor_learn_p1.png`.

### Audio-route drag (lane EDS)

**A generator's output is dragged onto `wt`'s PM or AM input to make an audio route.** A generator card (an oscillator or a `wt`) holds a **⊕ handle** left of its "More" button, only while another generator in the patch has an audio input (so a P1 patch's cards are what they were; `CardView.audio_source`). It is the same `SourceDrag` payload as a modulator tile's handle, so every control checks itself against it with `modulate::check`:

| Drop | Result |
| --- | --- |
| a generator on `wt`'s `pm` or `am` | one `InsertRoute` at **100 %** (`modulate::AUDIO_ROUTE_DEPTH`: every S2a template routes its audio at 100 %; `pm_index` and `am` set how much is heard), one undo step, no gesture; the status line reads "Drop to feed it the audio of Osc 1 at +100 %" |
| the same pair again | "Osc 1 already feeds it (+100 %)": nothing changes |
| a modulator on `pm` or `am` | refused, with SKS's reason: "… takes the audio of a generator, not a modulation source" |
| a generator on any other parameter | refused: "Osc 1 is a generator: its audio can drive only an audio input (a wavetable's PM or AM), not …" |
| a generator on itself or on its own driver | refused: "… cannot drive itself: a loop inside … is its Feedback control" and "… already drives …: audio flows one way, never in a loop" |
| a generator that runs after a hard-sync master, on the master's audio input | refused: "… comes after the hard-sync master, which has to run first: it cannot feed it" |
| past `MAX_ROUTES` | refused: "A patch holds at most … routes; remove one first" |

**Visible drop-target feedback** is ED2's, unchanged: while a handle is dragged the inputs that take it carry a thin outline in the modulation colour, the one under the pointer a thick outline and a wash, a refused control is dimmed with the not-allowed cursor, and a wire follows the pointer from the handle (`editor_audio_drag.png`). An audio input still has no depth handle on its ring (SKS: a share of the output has no place on the knob); the route's depth is edited in the overview. The handle's accessible name is "Osc 1 audio"; hovering it says "drag ⊕ onto a PM or AM input to modulate it with this audio".

Tests: `tests/s2a_density.rs` (a real `Session`, by label): the drop makes one route at 100 %, one insert and one undo step, undo and redo, the repeat drop changes nothing; the AM input too; a modulator and a non-audio target are refused with their reasons and nothing is routed; the drop check against the patch's rules including a self-drive and a loop; a P1 patch has no handle. Snapshot: `editor_audio_drag.png` (a handle dragged over a `wt`'s PM input).

## Live feedback and repaint gating (lane ED2)

**Telemetry.** `Editor::open` (the shell's `build()`, every time) makes one `TelemetryReader` over the session's tap and enables it; while the session is detached the reader is made when the session first has a source, and after a re-activation it follows the new tap (session.md). `Editor::close` disables it. Every frame `Live::refresh` copies the tap's latest values (a seqlock with a bounded retry: it never waits for the audio thread), and `Editor::cards` and `Editor::sources` put them into the read models:

| Read model | From the tap | Drawn as |
| --- | --- | --- |
| `ParamView::live` (routed parameters) | the modulated value now, the display voice's (newest held voice), normalised | the knob's thick live arc from the value |
| `ParamView::range` (routed parameters) | (static) `enth_patch::modulation_range` | the knob's thin orange range arc |
| `SourceView::level` (envelopes, LFOs, the mod wheel) | the modulator's output, mapped by its polarity span to the tile graph's 0..1 | a level line and a dot at the graph's right end |
| the output region | the scope ring's newest 1,024 samples of `(L + R) / 2`; each channel's block peak | a scope, or (click) a Hann-windowed FFT spectrum on a log axis; two meters in dB from −60, falling 24 dB/s |

The tap publishes outputs, not phases, so `SourceView::phase` stays `None` (reserved). Velocity and key are per note and not in the tap: their tiles show no level. Nothing published yet (generation 0) reads as no value, never as zeros.

**The quiet rule** (engine, fixed by ED2; [dsp/engine.md](dsp/engine.md#telemetry-tap-p1b-lane-e)): in silence after a full silent scope ring, the tap publishes only when a value it shows changed (a new plan's epoch, a global modulator still running, a macro or a parameter moved in silence, a value that changed while the editor was closed). So an editor opened in silence sees the current plan at once, and silence with nothing moving costs the audio thread one comparison pass (+235 instructions per 64-frame block) and the editor nothing.

**Repaint gating** (`Live::schedule`, at the end of every frame; `FrameReport::repaint` says what it asked for):

- the frame hashes every live value it drew **where it can be seen** into a fingerprint, quantised to 1/512 of a range (a tenth of a pixel on a knob's ring): rings and tile levels count only if their widget's clipped rectangle is not empty (`live::is_visible`: scrolled out of its region does not count), the output region always (scope sample count, meter levels);
- the fingerprint changed, or the tap published since the last frame: `ctx.request_repaint_after(motion.scope_interval())`, 1/60 s, never sooner (`repaint.scope_hz`; lane AM, R1/S1: it was `motion.animated_interval()`, 1/30 s). baseview 0.4.1 paces redraws at the X Present `msc + 2`, every other vblank, so a 1/30 s request drew about 20 frames a second in Phase 0 and a 1/60 s request about 30, the design system's 30 Hz. The plugin's `editor-counts` feature counts the frames the window really gets ([plugin.md](plugin.md#leak-gates)); under Xvfb, in `leak-test`'s 200 editor cycles, the live frame rate was 26.0 and 27.8 fps with the 1/60 s request against 23.0 and 23.8 with 1/30 s (two runs each); owner check 1.3 reads it on the real display;
- otherwise the editor sleeps on the tap (`TelemetryReader::sleep`) and asks for nothing: **0 frames**. The next publish with new data sets the tap's wake flag; the plugin's `process()` (and the dev window's engine thread) turns it into a repaint. Input wakes it as always.

"Visible" means open (between `open` and `close`), shown and scrolled into view. baseview 0.4.1 reports no hidden or minimised window, so "shown" is "open" in the plugin. A value that changes while scrolled out of view still wakes the editor, through the tap, at up to 60 requests a second (the engine does not know what is visible); in layout 1 the tiles and the output region are always in view, so this does not arise at the P1 default.

Measured (`tests/repaint.rs`, exact delays from egui's output, no clock): an idle editor reports `Duration::MAX` frame after frame and an audition note's first block sets the wake flag; the P1 default's global LFO 2 keeps the reverb's Wet ring and its tile moving, and every frame asks for exactly 16.67 ms (33.33 ms before lane AM); a closed editor asks for nothing and its reopening picks the engine up again; a stalled engine (no block rendered at all) still gets 200 frames of knob dragging, the edits land in the patch (one undo step), six structural edits leave two plans in flight and one compile pending without blocking, and everything is delivered when the audio thread resumes.

**Zipper noise of a depth drag** (phase-1b.md open check): a depth event ramps over 10 ms in the engine (one step per 32-frame segment), exactly like the parameter smoothing a knob drag gets. Measured with a sine whose level an envelope route modulates, the depth swept 1 → 60 % in 1 s: at 30 events a second (an editor drag) the output differs from 750 events a second by −36.8 dB re the signal, and the same sweep as a knob drag (`SetParam`) by −37.0 dB. A depth drag is as smooth as a knob drag; no extra smoothing is needed.

## Room for Recreate and Learn

- **`Overlay`** (`editor/overlay.rs`): per parameter an emphasis (normal, dimmed, hidden) and a score; per module an emphasis. The editor applies it to the read model before drawing (`overlay::apply`): a hidden parameter is not drawn, a hidden module's card is dropped, a dimmed one draws in the dimmed ink and stays editable, a score draws as the knob's ring with its glyph. P1b ships `NoOverlay` (`Editor::set_overlay` takes another). Recreate dims and scores; only a lesson hides.
- **Reserved regions** behind the `learn` and `recreate` features of `enth-ui`: `lesson`, `challenge_bar`, `results`. A mode is a layout that places them; P1b draws an empty panel with the region's name.
- **Where they go** (2026-10-20, R1 research, measured at 1200 × 800 with the G1 patch): a mode is a layout file plus an overlay. Recreate's challenge bar shares the header row, and the results drawer takes the overview slot after Submit; a Learn pane of 320 px fits only when the lesson hides the modules it doesn't use. Details under [Planned for R1 and S1](#planned-for-r1-and-s1-2026-10-20).

## Planned for R1 and S1 (2026-10-20)

Decided by the R1 + S1 research (`_local/sessions/2026-10-20-r1-s1-recreate-and-instrument/`, report 03 and the summary); built by the lanes named in [phase-2.md](phase-2.md). Lane S0r declares three no-op hooks in the header (Recreate, Presets, Add), so AM, PBU and RUI each fill their own. Each lane adds its own section here when it lands.

**Adding and removing modules (lane AM).** Built: see [Adding and removing modules](#adding-and-removing-modules-lane-am) below.

**The preset header and browse panel (lanes PBC and PBU).** The header's patch name becomes **◀ Name ▶ Browse Save**. The browse panel is editor view state drawn over the body, not a layout region, so it works in every layout, and while it is open it replaces the cards (the frame gets cheaper). Report 03's design: Factory, User and Favorites; a word search over name, description, author and tags; click loads, double-click loads and closes, Escape closes; ◀ ▶ step through the current list (they come first because arrow keys may reach the host); Save never offers a read-only folder. A load is `Session::load_preset`: one undo step from `ops_between(current, preset)`, delivered like a load (no per-slot or per-macro host writes, the nih-plug #92 crash class), and it marks the project dirty. A preset file is exactly `Patch::to_json()`; user presets live in `Documents/enth/Presets` (`ENTH_PRESETS_DIR` overrides it). The search field relies on the keyboard-focus fork patch inside REAPER (owner check 1.5). Landed: [The preset browser](#the-preset-browser-lane-pbu).

**Recreate and Learn in the layout (lanes RUI and LV).** Measured overflow with the G1 patch (report 03's scratch harness, `Editor::report()` at each size):

| Candidate | 1200 × 800 | 1000 × 680 |
| --- | --- | --- |
| Lanes (Play) | none | band 148 × 21 px, effects 98 px, no overview |
| Challenge bar as its own 40 px row under the header | tiles 39, routes 47, effects 26 | band 148 × 69, effects 146 |
| **Challenge bar sharing the header row** (480 / 480) | **none** | as lanes |
| **The same, with the results in the overview slot** | **none** | as lanes |
| Lesson pane (320) in the effects column, or as a left column | the band (732 or 276 px), tiles and routes | the band (932 or 476 px); effects 98 in the left-column one |
| Both lesson layouts with a small patch (`init` or `pluck_1osc`, standing in for a lesson that hides unused modules) | none (`pad_2osc`: the band by 48 px in one of them) | not run |

So Recreate's bar shares the header row (the patch name hides; the target is unknown anyway), and after Submit the results drawer (scores, time, Retry, New, Show target) replaces the overview, while the per-control rings draw on the knobs through `Overlay`. A Learn step names its layout and its overlay, and hides what it doesn't use. Lane SKR's skeleton bar (F2r) played the first rounds ([The Recreate hook](#the-recreate-hook-lane-skr)); lane RUI's UI replaced it: [The Recreate UI](#the-recreate-ui-lane-rui).

**The minimum window.** Decided by lane AM: `size.window.min` rose to 1200 × 800 ([below](#the-minimum-window)). Every layout variant still gets its snapshots and an overflow report, at 1200 × 800 and at whatever smaller size it promises to handle; Claude Design gets the `enth.layout/1` vocabulary (regions, parts, `arrange` values, token names with their values).

## Adding and removing modules (lane AM)

**Every structural edit is one intent, one op and one undo step**, through one `session.edit` (the session's structural path: a recompiled plan, swapped with state carry, crossfaded when modules come or go; the swap block is reported, not gated, [benchmarks.md](benchmarks.md#lane-rt-the-plugin-measured-2026-10-20)). `editor/add_module.rs` holds the entry points; the intents are in `cards/intent.rs`:

| Intent | Op | From |
| --- | --- | --- |
| `AddModule { kind, index }` | `AddModule` of a module at its defaults, id `Patch::free_id(kind)` | the header's Add menu, a region's right-click menu and its "+ Add" slot (appended), a card's Add after ▸ (right after the card) |
| `RemoveModule(id)` | `RemoveModule`: its routes and slot assignments go with it, and undo puts them back at their places | a card's Remove |
| `MoveModule { id, index }` | `Move` within the section | a card's Move up / Move down (Move left / Move right in a band) |
| `Duplicate(id)` | `AddModule` of a copy right after it: kind, values and switch; a new id, no label, no routes | a card's Duplicate |
| `Rename { id, label }` | `SetLabel` (an empty name clears the label: the card shows its kind and number again) | a card's Rename…, a field over the title row; Enter commits, Escape or a click elsewhere cancels; named "<title> name" for accessibility |
| `MakeAmpEnv(id)` | `SetAmpEnv` | an envelope card that is not the amp envelope, while it is switched on |

The entry points:

- **The card's "…" menu.** Every module card ends its title row with a "…" button (`glyph::MENU`, U+2026: Inter has no U+22EF), named "<title> menu"; a right-click on the title row opens the same menu. Built-in cards (voice, master) have none.
- **A right-click on empty region space** opens the Add menu of the sections the layout places in that region (the region registers a click area under its cards, so cards and controls keep their own clicks; a right-click on a card's body is not empty space).
- **The dashed "+ Add" slot** follows a region's cards when the region has room for it and one of its sections is under its limit, and never makes the region scroll: `size.add_module.slot_height` (32) tall in a strip or lane region, `slot_width` (40) wide and the band's height in a band. A click opens the region's Add menu. Its accessible name says what it adds ("Add voice effect", "Add modulator"). At 1200 × 800 with the P1 default the filter lane and the modulator band have room; the three strips and the effects lane do not, and nothing scrolls (tested).
- **The header's "+ Add" menu**, the Add hook (feature `add-module`, a default feature of `enth-ui`; without it only this button goes): every section, so any kind can be added however full the regions are drawn.

An Add menu lists each section's kinds by their catalogue names (Oscillator, Noise; Filter; Reverb, Compressor; Envelope, LFO), under a heading per section when it shows several. A full section's items (4 generators, 4 voice effects, 8 effects, 8 modulators) and its cards' Add after and Duplicate are disabled and say why and what to do ("A patch holds at most 4 sources: remove one to add another source"; lane UIA added the second half, the number is `Section::max_len`); the amp envelope's Remove is disabled ("make another envelope the amp envelope first"). Anything the session still refuses (`too_many`, `in_use_as_amp_env`) shows as the status line's hint. The status line's right end names what an add or a removal did until the next edit: "Added Osc 3", "Added Filter 2, a copy of Filter 1", "Removed Filter 1, 2 routes and automation slot 3".

Closed menus are not built (`Popup::is_id_open` first), and the slot's dashes are one mesh: `Shape::dashed_line` makes a shape per dash and cost the P1 default's two slots about 0.28 M instructions a frame ([Frame cost](#frame-cost)).

### The minimum window

**`size.window.min` is 1200 × 800, the default** (it was about 1000 × 680). Measured with the P1 default and layout 1 (kittest, `Editor::report()`):

| Window | What does not fit |
| --- | --- |
| 1200 × 800 | nothing |
| 1200 × 790 | the tiles by 1 px, the route list by 9 |
| 1200 × 760 | the tiles by 31 px, the route list by 39, the effects lane by 18 |
| 1150 × 800 | the route list by 63 px (two route columns need the overview 956 px wide) |
| 1100 × 800 | the band by 48 px sideways, the tiles by 51, the route list by 63 |
| 1000 × 800 | the band by 148 px sideways, the tiles by 51, the route list by 63 |
| 1000 × 680 | **no overview at all**: the source tiles and their ⊕ handles, the only drag sources, are gone; the band by 148 × 21 px, the effects lane by 98 |

(Lane UIL: a band narrower than its cards now wraps them and scrolls down, so the "sideways" figures above read as a second row of cards under the band's edge; the widths at which it happens are the same.)

So layout 1 needs all of 1200 × 800: the band of lane cards needs 1,148 px of width, two route-list columns need 1,200, and the column of signal row (304), band (224) and one row of tiles (85) with the three bars needs about 790 px of height whatever the arrangement. Two options were open: raise the minimum, or make layout 1 keep the sources at 1000 × 680 (a fixed overview row with the band as the share). The second keeps the tiles but leaves the band about 104 px tall, so every modulator card scrolls to its knobs; it also stops the overview growing in taller windows (the route grid comes back only there). **Raised**, because:

- the plugin window is already fixed at `size.window.default` (`EguiEditorState::from_size`; hosts cannot shrink it), so the minimum binds only the dev window and a future UI-scale menu;
- a small screen is the UI scale's job, not a smaller logical layout: at 75 % (`scale_percent` in `enth.plugin-state/1`) 1200 × 800 draws in 900 × 600 pixels with layout 1 intact; a scale over 100 % grows the window (default × scale), never the reverse;
- a compact layout is a variant's (lane LV), with its own overflow report.

`tests/add_module.rs::the_minimum_window_keeps_every_region_of_layout_1` checks that the minimum equals the default and that every region, the overview and every tile's handle are there at it, so `editor_lanes_p1.png` (1200 × 800) is also the snapshot at the minimum.

## The wt card and audio routes (lane SKS, F2m)

A loaded patch with a `wt` and an audio route draws, edits and saves like any other. `wt` was hidden from the Add menu (`ModuleSpec::hidden`) until lane INT-S2a listed the S2a kinds (2026-11-29): the Add menus now offer all eleven, and a loaded patch, an undo or a preset puts one in the editor as before. The catalogue drove almost all of it; the exceptions are the ones below.

- **The card.** `wt` has 18 parameters, 5 of them basic (table, position, semi, fine, level). `present::visible_tier(kind)` shows the basic ones for `wt` and keeps the other 13 behind "More" (the other kinds keep `VISIBLE_TIER`, basic and intermediate: `wt`'s intermediate set alone would not fit a strip). A card's controls are laid in rows of at most `STRIP_ROW_CELLS` (8) cells (`card::strip_rows`), so "More" opens two short rows instead of one wide one. The number is a constant on purpose: a first version wrapped by the available width and moved the Create panel's cards, so every existing snapshot stayed bit-identical only with the constant. Lane EDS's dense layout wraps by width instead (`Card::fit_rows`) and shows every intermediate control and the audio inputs. The display above the controls is `shapes::wt`: one cycle of the table's frame at the current position, read through the warp (a picture from the table recipes in docs/dsp/wt.md with 24 harmonics; phase modulation and feedback are not in it). The catalogue's names are used except where a cell is too short (`present::LABELS`, `ITEMS`: `Amount` for the warp amount, `Start` and `Phase` as for `osc`, `FM oct`, `Asym`).
- **An audio route is a route whose target is an `audio` parameter** (`wt.pm`, `wt.am`; `ParamFlags::audio`) **from a generator.** Its depth is a share of the source's output, not of the target's range (docs/dsp/engine.md), so the editor does not treat it as modulation: the knob has **no depth handle** (it would sit at a meaningless place on the ring), a modulation source dropped on `pm` or `am` is refused with the reason on the status line (`modulate.rs`), the hover text and the right-click menu say "osc1 audio +60 %" and "Remove osc1 audio route (+60 %)", and the route list's row reads "Audio route" with its depth. The overview's grid puts generators first as the audio sources, a generator makes no source tile, and a depth set in the overview or the list is a depth value event (the engine ramps it over 10 ms), never a plan swap; removing the route is one structural op and one undo step.
- **The grid has no hover and no menu** (as for modulation, before this lane): a cell takes a click or a double-click (remove), the route list (which takes the grid's place when the grid does not fit) takes the hover and the menu.
- **Creating a route by drag is lane EDS's** ([above](#audio-route-drag-lane-eds)): SKS edits loaded routes only.

Tests: `tests/wt.rs` (11 tests, a real `Session`, by label): the basic controls and "More" with the other 13, the minimum window's overflow report, `wt` absent from the Add menu, one undo step and one value event per parameter edit, the audio route in the overview and its texts, the missing depth handle and the refused drop, the depth set as depth events, removal by double-click and by menu with undo, the route list's hover and menu on the P1 default with a `wt`, and four new snapshots: `card_wt.png`, `card_wt_more.png`, `editor_wt_fm.png` (an operator into a `wt`) and `editor_wt_p1.png` (the P1 default with a `wt`). No existing snapshot changed. (Lane EDS then added the ⊕ handle to the oscillator cards of a patch with a `wt`: 26 and 52 pixels changed in `editor_wt_fm.png` and `editor_wt_p1.png`, the handles and nothing else; every other snapshot is unchanged.)

## Card bodies (lane UIB)

A card is the generic one (display, then a knob cell per parameter) unless its kind is in the **body registry**, `editor/cards/bodies.rs`: a kind there draws a purpose-made body in place of the display and the knob cells, and keeps everything else a card has (title row, enable switch, "More"/"Less", the "…" menu, the ⊕ source handle, and the card-wide overlays). Layouts are untouched: a body is drawn wherever the layout puts its card, as a strip (`size.card.collapsed_height` + the body's own height) or a lane card (as tall as the body), in layout 1, the dense layout and `beside` alike.

| Kinds | Body | Module |
| --- | --- | --- |
| `spectrum`, `pad` | harmonic bars | `bodies/harmonics.rs` |
| `partials`, `modal` | partial table | `bodies/table.rs` |
| `attack`, `grain` | waveform (lane UIC) | `bodies/waveform.rs` |

All six kinds are hidden (`ModuleSpec::hidden`): no Recreate round, lesson or generated patch holds one, and the Add menus offer one only in their "Experimental" section while the instance's "Experimental modules" switch is on, never in Recreate mode or a lesson ([lane UIA](#starters-and-experimental-modules-lane-uia); `tests/bodies.rs` checks the generators, the lessons, and the Add menu with the switch off and on); a loaded starter or preset draws them.

**What every body keeps.** Each value it draws is its parameter's own control under `ids::param` (a bar, a table cell, a knob), so the reach test, the status line, hover and egui's per-widget memory find it and its id survives a re-layout. Every edit is an `Intent` the editor sends through the session: a drag or a paint stroke is one gesture (one undo step; one host gesture per automated address in it), a typed value or a reset one edit. The overlay applies to each control: hidden is not drawn, dimmed is drawn in the dimmed ink and stays editable, locked carries the lock glyph and takes no edit (the session would refuse it), and highlights, hints and Recreate scores outline it. A refused drop target (a ⊕ dragged over a control that cannot be modulated) is drawn dimmed. Values are written with `format::value_text`, and with the list syntax's two words: a level at −60 dB is "off", a `partials` decay at 60 s "hold". Knobs are the generic card's own `control` (rings, depth handles, menus, drop targets).

### The harmonic bars (`spectrum`, `pad`)

1. **Three graphs** side by side (stacked in a lane card, or two and one when a strip is narrower than three `size.bodies.bars_min_width`): **A**, **B** and **Result at <morph>**. A bar per harmonic, 1 to 24; its height is the level over its range, off (−60 dB) at the bottom and 0 dB at the top. The other profile's level is a thin tick across each bar, so A and B read against each other.
2. **Paint.** A press on a bar sets it to the pointer's height; a drag paints across bars, and every bar the pointer crossed since the last frame gets the line between the two points, so a fast stroke leaves no gaps. Levels land on a tenth of a dB; the bottom `size.bodies.off_band` points mean off. A stroke stays on the profile it started on, skips locked and hidden bars, and is one gesture (`Grip::Body(module)`): one undo step however many bars it painted. The caption reads the bar under the pointer ("3: −12 dB"), and so does the status line.
3. **Right-click** a bar for the control menu ("Type value…" with units, "Reset to default"; "Automate" is disabled: the levels are structural).
4. **Result** is the morphed result at the morph's set value: each profile after the macros (tilt, odd/even, formant, formant gain) and scaled to equal power, then the equal-power mix per harmonic, in dB below the loudest harmonic (`shapes::morph_result`, after docs/dsp/spectrum.md). A picture from the parameters, not a measurement; hover reads a harmonic on the status line.
5. **Knobs**: morph, then for `pad` width, width scale and spread, then tilt, odd/even, formant, formant gain, semitones, fine and level. "More" shows the phase settings and the seed (`spectrum`: phases, phase mode, start phase, seed; `pad`: start mode, start, seed).

**Painting and the plan.** The levels and the macros are structural: an edit rebuilds the module's tables, on the editor's thread, inside `Session::edit`. A `spectrum` rebuilds in a few ms, so its stroke reaches the session frame by frame. A `pad` rebuilds a PADsynth table, 30 to 90 ms (lane PAD), so a stroke sent frame by frame took 78 ms a frame (13 frames a second; table below). The editor now **holds** a drag's structural edits of a kind in `bodies::HELD` (`pad`): it shows them on the controls at once and hands the session all of them at the drag's release (or its `End`, an Undo, an editor preset load, the window closing), in the drag's gesture: one plan, one undo step. A host state load in the middle of the stroke drops them ([above](#a-patch-replaced-under-the-editor-lane-fxc)). That holds a `pad` knob's drag (width, tilt, formant…) too. Nothing about the levels is automatable, so no host automation is written while painting, held or not.

| Painting the 24 bars of A, one bar a frame, with a block of audio between frames (debug build; the engine and the DSP are optimised in every profile) | Idle frame | Stroke frames, median / max | Plans sent |
| --- | --- | --- | --- |
| `pad` (choir-pad), every edit sent as it is made | 11.7 ms | 78.0 / 106.5 ms | 23 |
| `pad`, held until the release | 11.7 ms | 14.2 / 130.5 ms (the release frame builds the one table) | 1 |
| `spectrum` (morph-lead), live | 11.7 ms | 22.3 / 25.6 ms | 24 |

The same test a run later, with other builds on the machine: `pad` held 13.8 ms idle, 16.9 / 139.8 ms painting, 1 plan; `spectrum` 16.2 ms idle, 27.4 / 41.2 ms, 24 plans. The times are wall-clock on one laptop and vary with its load; the plans and the undo step are what the test asserts.

### The partial table (`partials`, `modal`)

1. **Rows**: a row per partial (or mode) with its **Ratio**, **Level** and **Decay**. Before "More" the table shows the rows that sound (up to the last one whose level is not off) and one more to start the next; "More" shows all 16. A strip puts the rows in as many blocks of columns as fit beside the plot; a lane card puts them under it.
2. **Edit a cell**: drag it up or down as a knob (the same travel, `size.knob.drag_travel` for the whole range; Shift for fine), one gesture and one undo step; **double-click** it (or right-click, "Type value…") to type a value with its unit ("1.5 s", "−9", "800 ms"). A locked cell takes neither.
3. **The plot**: a line per sounding row at its ratio, on a log axis from 0.25 to 32 with the octaves as grid lines, as tall as its level. For `partials` the ratios are moved by `stretch` (`r · 2^(stretch · log2 r / 1200)`); for `modal` by Rings' stretch for `structure`, and the heights include the strike weights for `position` (`shapes::partial_lines`, `shapes::modal_lines`, after docs/dsp/partials.md and modal.md). A line beyond 32× is past the plot's edge and not drawn. The row under the pointer is drawn brighter.
4. **Knobs**: `partials`: stretch, decay tilt, detune, semitones, fine, level ("More": the phase settings and the seed). `modal`: structure, brightness, damping, position, semitones, key tracking, strike, mix, gain ("More" adds the rest of the rows).

The rows are plain parameters (value events, no plan), automatable: a cell's drag on an automated address is a host gesture, as a knob's.

### The waveform (`attack`, `grain`; lane UIC)

1. **The line** above the sound: on the left the sound's name (the file it came from), or **Reading piano.wav…** while a dropped file is read, or the last error in the error colour (the CLI's message; its hint on the status line; a click clears it); on the right its length and rate ("1.20 s, 44100 Hz"), or the marker under the pointer ("Start: 60 ms").
2. **The sound** (`size.bodies.wave_height`, `dense_wave_height`): a column per pixel from the lowest to the highest sample of its stretch of the sound (`shapes::peaks`). The peaks are computed once per sound and width and kept in egui's temporary memory under the asset's id, not each frame (`bodies::peaks_computed` counts them; `tests/waveform.rs` checks frames after the first compute none). The part a note plays is drawn in the value ink, an `attack`'s fade-out lighter, the rest dimmed.
3. **Markers**, each its parameter's own control (status line, right-click "Type value…", double-click to type, a ⊕ dropped on it routes to it, the overlays), each in a lane of its own (a third of the sound's height: a flag on its line), so two markers at one place stay apart. A drag moves a marker along the sound with the grabbed point under the pointer; it is one gesture (one undo step; a host gesture, as every marker's parameter is automatable). Markers stand where the set values put them at the root key, or on every key with track off, where a heard millisecond covers $\rho = 2^{(\text{semi} + \text{fine}/100)/12}$ ms of the sound (`shapes::SoundMarks`, after docs/dsp/attack.md and grain.md):
   - `attack`: **start** (top lane), the end of **length** (middle; `start + length·ρ`, and dragged to the sound's end it becomes the whole sound, the range's top), the end of **fade** (bottom; `fade·ρ` after the length).
   - `grain`: **spread** (top: the band grains start in, from position − spread to position + spread, washed; the edge on the side with more room is dragged, the other drawn), **position** (middle), and **size**, the `length` (bottom: the end of a grain that starts at the position, outlined; a longer grain also starts earlier, as the position is a share of the sound less a grain, so the drag solves for the length that puts the end under the pointer; at position 100 % every grain ends at the sound's end and the marker is the grain's start).
   A marker whose value reaches past the sound's end sits at the end and stays there while dragged at the end.
4. **Knobs**: `attack`: track, semitones, fine, velocity, level ("More": root). `grain`: density, shape, pitch spread, stereo spread, track, semitones, fine, level ("More": root, seed).
5. **No sound** (none stored, or a stored reference whose data is not in the patch): the card's note where the sound would be, **No sound stored** or **Sound data missing** (`CardView::note`, `view::Note`), the status line over it names the two ways to store one (drop a sound file there, or `enth asset add PATCH SOUND --to <id>`), and the marker parameters are knobs before the others.

### Sound files (lane UIC)

**A sound file dragged from the desktop onto a card is read by the CLI's own code** (`enth-import`, [architecture.md](architecture.md)) and lands as one undo step:

| Dropped on | Does what | As the CLI |
| --- | --- | --- |
| an `attack`'s or `grain`'s sound | stores the file as the module's sound; a second drop replaces it (the old entry leaves the patch when no other module plays it); the card menu's **Remove sound** takes it away, and its **Remove** takes a sound no other module plays out with the card, in the same undo step ("Removed Attack 1 and its sound"; review 6, lane FXD: the entry used to stay, unplayed and counted against the patch's cap, with no way to remove it in the editor) | `enth asset add PATCH FILE --to <id>` (the same patch bytes: enth-cli `tests/asset.rs`) |
| profile **A**'s or **B**'s bars of a `spectrum` or `pad` | sets the profile's 24 levels | `enth spectrum FILE --into <id>.a` (or `.b`) |
| the table of a `partials` or `modal` | sets the ratios, levels and decays | `enth spectrum FILE --partials <id>` |

What a human does: drag a WAV, AIFF, FLAC, Ogg Vorbis or MP3 file over the plugin's window. Every card area that takes a file gets a thin outline; the one under the pointer is washed and the status line says what a drop there does ("Drop to store this sound", "Drop to measure profile A from this sound"). Drop it: the card says **Reading tone.wav…**, then the sound or the values are there, and for a measurement the status line names the file, the moment and the fundamental ("Measured tone.wav at 0.00 s (250 ms): 220.0 Hz, A3"). The measurement uses the CLI's defaults: the window at the file's start (250 ms), the pitch detected, the decays from a second window 0.5 s later. Undo takes the whole drop back. A second drop on the same area while the first file is read replaces it (its result is ignored); files dropped on a card's two profiles are read side by side, each with its line over its own bars (review 6, F4, lane FXD: the second used to discard the first with no word). A drop anywhere else does nothing (where the Create view is open it takes the file, as before).

- **Errors** are the CLI's lines (`unknown_format`, `bad_file`, `asset_too_long`, `silent_window`, `no_pitch`…, the same message), one line on the card the drop was aimed at, the hint on the status line; a click clears it, the next drop replaces it. Nothing in the patch changes.
- **A drop's read holds at most 64 MiB of samples** (`enth_import::DROP_MAX_BYTES`, lane IMP, FXD's open items; the CLI's commands hold 512 MiB, [plugin.md](plugin.md#decoders)). A drop on an `attack` or a `grain` reads up to 16.4 s of the file at any rate (an asset's 131,072 frames at 8 kHz, and one more): for 8 channels at 384 kHz that was 201 MB of samples, which a FLAC of 53 KB holds, and a WAV of 65,535 channels was bounded only by its size. 64 MiB holds every sound that fits an asset with up to 8 channels at any rate (33.6 MB at most), the profile and table drops' windows at 0 and 0.5 s (18.4 MB at most), and a too-long file's 16.4 s for up to 1.02 M samples a second (stereo to 512 kHz), which still reads "too long"; a wider or faster file is refused for its size (`bad_file`: "the file decodes to more than 64 MiB, the most this read holds: 65535 channels at 48000 Hz fill that in 0.005 s"). `enth_import::run` applies it; `run_capped` takes another cap, and `asset::read_capped`, `window::read_capped` and `bank::second_capped` beside the CLI's `read`, `read` and `second`.
- **Refused drops**, with a line on the card and nothing read: wherever the editor is restricted (Recreate mode, a round, a duel, a live lesson: the flag [lane UIA](#starters-and-experimental-modules-lane-uia)'s menus use; `tests/sounds.rs` drops a file in Recreate mode), and on a module or a list the overlay locks or hides.
- **Threads.** `enth-ui` reads no file and starts no thread (its clippy configuration bans both): a drop starts a job on the shell's `SoundReader` (`editor::sounds`), and the editor applies the result at the top of a later frame (held while a drag's gesture is open; ignored when the patch was replaced since the drop, [above](#a-patch-replaced-under-the-editor-lane-fxc), or when the card was removed meanwhile: a card added later takes the lowest free id of its kind, which may be the removed card's; review 6, F1, lane FXD). The plugin's reader is `SoundWorker` (`enth-plugin/src/sounds.rs`): one `enth-sounds` thread, started at the first drop and stopped when the plugin unloads (the editor app drops), which runs each job under `catch_unwind` and asks the window for a repaint per result. A job sees the stop at its next read of the file or the decoder's next chunk; the unload, on the host's thread, waits at most `JOIN_WAIT` (0.5 s) for the thread, and one still running then (waiting in the file system: a stalled network mount, a pipe nobody writes) is left to end by itself rather than block the host (review 6, F2, lane FXD). Such a thread holds its own reference to the plugin's library, so a host that unloads the plugin meanwhile does not crash when the read returns ([plugin.md](plugin.md#the-library-pin-lane-pin), lane PIN). The audio thread never sees a file: a stored sound reaches it as any patch edit does. The editor asks for a repaint every `motion.sound_poll_hz` (4 Hz) while a job runs, and none after.
- **Frame times** while a file is read: the plugin's editor (`Glue::frame` and the tessellation, headless, the whole editor at 1200 × 800 with an `attack`, a `spectrum` and a `partials`), frames run back to back while the `enth-sounds` thread reads; release build, one laptop (i7-9750H), `cargo test --release -p enth-plugin --lib sounds::tests::frame_times -- --ignored --nocapture`:

  | The file, dropped as | Read in | Frames meanwhile: median / p95 / max | The frame that applies it |
  | --- | --- | --- | --- |
  | (idle, no file) | | 1.07 / 1.25 / 1.37 ms | |
  | 10 s, 24-bit stereo, 48 kHz, as a sound (decoded whole, then refused: `asset_too_long`) | 20 ms | 1.06 / 1.43 / 1.43 ms (19) | 1.98 ms (the error line) |
  | the same, as profile A | 153 ms | 1.01 / 1.13 / 1.35 ms (149) | 1.53 ms |
  | the same, as a partial bank (two windows) | 182 ms | 1.03 / 1.15 / 1.42 ms (173) | 1.51 ms |
  | 2.5 s, as a sound (stored) | 7 ms | 1.16 / 1.45 / 1.45 ms (6) | 1.79 ms (the store and the waveform's peaks) |

  The UI thread never waits for a read; wall-clock times on one machine, they vary with its load.
- **Where the drop lands.** During an OS drag the plugin's window gets no pointer moves (on X11 the drag's source holds the pointer; on Windows the OLE loop holds the capture; on macOS baseview's view reports moves only while the host's window is the key window, which it is not while a file comes from the Finder), so the editor knows where a file is only from the drag's own events. egui-baseview's fork patch 14 (lane DND, [vendor/README.md](../vendor/README.md)) makes the drag's position egui's pointer, with the window's scale factor applied as for any pointer move, and patch 15 (lane MAC) converts the macOS drag point into baseview's view as a cursor's point is converted (baseview 0.4.1 reported it in the window's coordinates, from the bottom left, so patch 14 had left macOS out). So on X11, Windows and macOS: while a file hovers, the area under it is washed and the status line says what a drop there does, both following the drag from card to card; the drop lands on the card under the pointer; a drag that leaves the window or is cancelled leaves nothing lit and drops nothing. `tests/sounds.rs` replays these frames through the real editor (`a_hovering_file_lights_the_area_under_it_and_lands_where_it_is_released`), `vendor/tests/drop-probe` shows under Xvfb that an XDND drag puts egui's pointer at the drag's point (at scale 1 and 2), and the macOS conversion is unit-tested on Linux against a model of AppKit's (`vendor/baseview/src/platform/view_position.rs`); **nobody has run it on a Mac** (the check is the next bullet). A drop that still comes with no position (the dev window: eframe's egui-winit forwards none) waits up to `sounds::WAIT_S` (0.5 s) for the pointer's next move over the window and lands where it is; with none, the status line says "The host did not say where the file was dropped: drop it again on a card". On X11 a source that drops before it ever says where the file is (which the XDND protocol does not allow) is reported at the window's top-left corner, which is no card's drop area. **Windows at a display scale above 100 %:** in some hosts OLE's drag point is not in the space baseview's `ScreenToClient` works in (upstream found Bitwig, which runs plugins in processes of their own; in REAPER the plain call was right), so the wash could sit off the pointer. baseview's fork patch 16 (lane WDP) ports upstream's fix (PR #368, after 0.4.2): in a DPI-aware window the point goes through logical coordinates around `ScreenToClient`, and where a conversion is refused (Wine refuses both for the null window upstream passes) the plain call decides, as before. The order of its steps is unit-tested on Linux against a model of Windows's coordinate spaces (`vendor/baseview/src/platform/drag_point.rs`); **nobody has run it on Windows** (the check is two bullets down).
- **Checking it on a Mac** (by hand; nobody has). Install a build of the branch: a friend build (`release.yml` by hand with `-f macos=true`, then [friends-install.md](friends-install.md)'s Mac steps), or on the Mac `ENTH_CLAP_DIR=~/Library/Audio/Plug-Ins/CLAP ENTH_VST3_DIR=~/Library/Audio/Plug-Ins/VST3 cargo xtask install --package enth-plugin --release` (`install` now copies to those two folders by itself on macOS; the variables stay as overrides). In REAPER (CLAP, then VST3), open enth's window, turn on **+ Add → Experimental modules** and add an **attack** and a **spectrum**. Drag a WAV file from the Finder over the window without releasing: every area that takes a file is outlined, the one under the pointer is washed and the status line says "Drop to store this sound" (the attack's sound) or "Drop to measure profile …" (the spectrum's bars). Move slowly from the attack's sound to the spectrum's bars and over the header: the wash follows the pointer with no offset; a wash that moves the opposite way vertically, or sits a fixed distance away (about the height of REAPER's own controls above the plugin), is the conversion going wrong. Release over the attack's sound: "Reading <name>.wav…", then the waveform, and one undo takes it back; "The host did not say where the file was dropped" means no position arrived. Drag again and leave the window, or press Esc: the outlines go and nothing changes. Repeat with the FX window docked and floating, and on a non-Retina display if there is one (a Mac's own screen is scale 2).
- **Checking it on Windows at 150 %** (by hand; nobody has). In Windows' Settings → System → Display, set Scale to 150 % (sign out and in if Windows asks). Install a build of the branch: a friend build (`release.yml` by hand with `-f windows=true`, then [friends-install.md](friends-install.md)'s Windows steps), or on the PC `cargo xtask install --package enth-plugin --release` with `ENTH_CLAP_DIR` and `ENTH_VST3_DIR` set to the two folders the sheet names (without them it copies to `~/.clap` and `~/.vst3`, where Windows hosts do not look). In REAPER (CLAP, then VST3), open enth's window, turn on **+ Add → Experimental modules** and add an **attack** and a **spectrum**. Drag a WAV file from Explorer over the window without releasing: every area that takes a file is outlined, the one under the pointer is washed and the status line says "Drop to store this sound" (the attack's sound) or "Drop to measure profile …" (the spectrum's bars). Move slowly from the attack's sound to the spectrum's bars and over the header: the wash follows the pointer with no offset. A wash that sits a fixed distance from the pointer, or one that drifts further from it as the pointer crosses the window, is a point in the wrong space. Release over the attack's sound: "Reading <name>.wav…", then the waveform, and one undo takes it back. Drag again and leave the window, or press Esc: the outlines go and nothing changes. Repeat with the FX window floating and docked and with the window moved, then in Bitwig (CLAP) if it is installed: Bitwig is the host where upstream saw the drag land off the pointer. At 100 % nothing should change from before, and a second monitor at another scale, if there is one, is worth one drag. Under Wine (a Windows REAPER in Bottles, say), the drag should behave exactly as it did before patch 16: the fork falls back to the plain call there; a wash stuck at the window's top left would mean the fallback did not happen.
- **Not here.** No "Load sound…" item: a file chooser needs a native dialog (`rfd` opens a GTK or portal window on Linux: a new window and a new system dependency), and the Create view's folder browser is that feature's own. No start strip for a measurement: the drop measures at the file's start, as the CLI does without `FILE@START`; `Sounds::start` passes the start to the job, so a strip is one control away. Nobody has used these by hand yet; every check is a headless test with simulated drops and synthesised sounds (the drag's position under Xvfb with a simulated XDND source, not in a host; macOS's only as arithmetic against a model of AppKit, and Windows's on a scaled display only as the order of three calls against a model of Windows's coordinate spaces).

### Adding a body

### Adding a body

1. Write `editor/cards/bodies/<name>.rs` with a `pub(super) const BODY: Body` of four functions: `shown` (which parameters show before "More": `CardView::shown` asks it), `height` (the body's height in a strip of a given width, a pure function of the theme and the view), `show` (draw into the `Ui` and push intents), and the `kinds` it serves.
2. Add `BODY` to `BODIES` and `mod <name>;` in `bodies.rs`. A kind appears in one body at most (a unit test checks it).
3. Draw each parameter as its own control under `ids::param(addr)` with `ui.interact`, give it `WidgetInfo` (label = the spec's name, value = the text shown), and keep the overlays as above (`bodies::controls` lays out knob cells with the generic `control`). Pictures are pure functions in `shapes.rs`; sizes are tokens in `theme/sizes/bodies.rs` (a dense card reads the `dense_*` ones; `CardView::dense`).
4. If an edit of the kind's structural parameters rebuilds something slower than a frame, add the kind to `bodies::HELD`.
5. Snapshots of the body on a patch the test builds (`fixture` in `tests/bodies.rs`: a starter is another lane's to change, so it never pins a picture), in layout 1's theme and the dense one, and its edits through the editor. The starters, read from disk, only check that the body draws every parameter and that their values fit.

## The preset browser (lane PBU)

**The header's patch name is "◀ Name ▶ Browse Save", and the browser's three sheets (the browse panel, the Save dialog, a crash report) are drawn over the body in any layout.** The behaviour, the stores and the crash offer are described in [presets.md](presets.md#the-browser-lane-pbu); this section is the editor's side.

- **Where it hooks in.** `Editor` owns a `Presets` (`Editor::presets`, `presets_mut`): the store (a boxed `PresetStore`; `MemStore` unless the shell hands another, which the plugin does with `FsStore::from_env()`), the last scan, the open sheet and its view state, the held audition note and the crash offer. The header's Presets hook (feature `presets`, a default feature since PBU) draws the group right after the wordmark from `HeaderView::presets` (`HeaderPresets`: the name, from a preset, edited, browsing, saving), so it never meets the right-hand controls (Add, Undo, Redo, the master knob), down to the minimum window. The name paints only through the hook while the feature is on.
- **Intents.** Every browser control pushes `Intent::Preset(PresetIntent)`, applied in order with the frame's other intents (`Presets::apply`): `Step(±1)`, `Browse(bool)`, `OpenSave`, `Close`, `Load { key, close }`, `Audition(key)`, `Favorite { key, on }`, `Save { overwrite }`, `ShowCrash`, `DismissCrash`. A load is `SessionEdit::load_preset` through `presets::load_from` (one undo step, no host writes, `PatchEdited`); a save is `SessionEdit::save_preset`. The tab, the search text and the dialog's fields are view state edited in place while drawing. `describe::entry` names a load step "Load <name>", so Undo's tooltip reads "Undo Load Glass Pad".
- **Over the body.** While a sheet is open, `Editor::frame` computes the body (the bounding box of every region but the header, the output, the status line and the challenge bar) and skips every region that overlaps it: no card is built or drawn, so the frame gets cheaper, and the live rings under the sheet stop asking for frames. The header row and the status line stay. A sheet that opens or closes at a frame's end asks egui for one more pass.
- **Audition.** ▶ held on a row: load it unless it is loaded, then `SessionEdit::audition_on(60, 100/127)`; the note is released at the first frame with no pointer button down (like a drag's gesture) and when the window closes. The note's key stays inside a boxed release closure, so the UI crate needs no engine types.
- **The crash notice** is a foreground `Area` in the body's lower right corner; it is not modal and the editor keeps working beside and under it. The shell hands the reports in at every open as a `CrashReports` (the UI crate does no I/O).
- **Accessibility labels** (kittest finds the controls by them): "Previous preset", "Next preset", "Preset <name>" (and "Preset <name> (edited)"), "Browse", "Save"; the tabs by name; "Search presets"; a row by the preset's title, its "Favorite <title>" and "Audition <title>"; "Close browser"; "Preset name", "Preset folder", the tag chips by tag, "Save preset", "Replace", "Cancel"; "Show report", "Dismiss", "Copy report", "Close report".

| Token (`theme/sizes/browser.rs`) | Value | For |
| --- | --- | --- |
| `size.browser.header_name` | 180 | the name between ◀ and ▶ ("…" past it) |
| `size.browser.search_width` | 280 | the panel's search field |
| `size.browser.name_column` | 240 | a row's name column |
| `size.browser.folder_column` | 140 | where it lives ("Factory › bass") |
| `size.browser.author_column` | 140 | the author, at the right end; the tags take the rest |
| `size.browser.macros_column` | 300 | (lane UIA) the Starters tab's macro names, where the other tabs show the folder; the README's line takes the rest |
| `size.browser.dialog_width` | 480 | the Save dialog's card |
| `size.browser.notice_width` | 380 | the crash notice |

Rows, buttons and fields are `size.control_height` high. Glyphs (`theme/glyph.rs`): `PREVIOUS` ◀, `NEXT` ▶, `FAVORITE` ★, `NOT_FAVORITE` ☆, `CLOSE` ×, all in Inter.

## Starters and experimental modules (lane UIA)

**The starting patches are a tab of the preset browser, and the hidden module kinds are in the Add menus behind a switch that is off by default.** Both are for the Synth editor only: Recreate mode and lessons never show or load either.

What a human does, in the plugin's window (REAPER or any host):

1. **A starter.** **Browse** → **Starters** (the tab after User, so the tabs before it keep their places). Each row shows the patch's name, its macros' names and the line the starters' own README gives it in its "For" column ("A sung line: glottis into a vocal formant filter"; `editor/browser/starters.rs` reads the README's table when the crate is built, so a change there shows here, and a starter missing from the table shows the patch's own description; a test checks every starter on disk has a row). A click loads it, a double-click loads it and closes the browser; it is one undo step, with no host parameter writes (the host is shown the patch's values, lane PLG's `ShowPatch`), exactly like a factory preset. The search finds a starter by its name and by a macro's name ("vowel", "edge"). In the All and Favorites tabs a starter's row says "Starters" where it lives and lists its macros where tags go; that line is every row's tooltip. ◀ ▶ step through them like any preset.
2. **The macro bar** then names the starter's macros and follows their values (checked by `tests/starters.rs`, which drags each one); the unnamed ones keep "Macro 5"…"Macro 8".
3. **Experimental modules.** **+ Add** → **Experimental modules** (a checkbox at the bottom of the header's Add menu) turns the switch on for this instance. The header's menu, a region's right-click menu and the "+ Add" slot's menu then end with **Experimental ▸**, a submenu of the hidden kinds of their sections, each under its section's heading and each with a one-line tooltip saying what it does (never how it sounds). A kind keeps its role: `glottis`, `spectrum`, `partials`, `pad`, `attack`, `grain` and `harmonics` are sources; `vocal`, `modal`, `string` and `tract` (lane V3F) voice effects; `width`, `reverb_send`, `delay_send` and `safety` effects; `lag` a modulator. A card's **Add after ▸** lists the regular kinds only.
4. **A full section** disables its items, experimental ones included, with "A patch holds at most 8 effects: remove one to add another effect" (the number is `Section::max_len`, here `MAX_FX`). The starters use four or five of the eight effect slots (width, both sends, safety; `morph-lead` a chorus too), so effects can be added to them.
5. **An `attack` or `grain` added from the menu has no sound** and plays silence. Its menu item's tooltip says so before it is added and names the two ways to store one; its card ([above](#the-waveform-attack-grain-lane-uic)) says **No sound stored** where the sound would be. First way: drop a sound file on it ([lane UIC](#sound-files-lane-uic)). Second: the command on the status line over it (`enth asset add PATCH SOUND --to attack1`, [assets.md](assets.md)): save the patch as a preset, run it on the preset file, then load the preset again.
6. Adding, removing, moving, duplicating, undoing and redoing a hidden kind work as for the listed kinds (one op, one undo step). **A loaded patch with hidden kinds shows every module whatever the switch says**: the switch only decides what the menus offer.

**Where the switch lives, and why.** In the instance's editor preferences, `UiState::experimental` in `enth.plugin-state/1`'s `ui` object, beside `layout`, `scale_percent` and `advanced` ([session.md](session.md)): that is where editor preferences live today, and the MIDI menu (lane PLG) set the precedent of an instance setting changed from the header. So it is saved with the host project, per instance; a new instance starts with it off. It is omitted from the saved state while off, so every state that never turned it on keeps its bytes (the v1 fixtures are unchanged), and an older build ignores it. Toggling it is `Intent::Experimental(bool)` → `SessionEdit::set_ui`, which pushes `ShellRequest::InstanceEdited` when the preferences changed (the shell marks the project dirty); it is not an undo step. `Room::experimental` carries it to the menus: `None` where it does not apply.

**Where the starters live, and why.** `content/starters/*.patch.json` (lane PST), embedded by `enth-session`'s `build.rs` as `STARTER_FILES` beside, never inside, `FACTORY_FILES`: a preset source of their own, `Source::Starter` (key text `starter:<file name>`, read-only, between Factory and User in browsing order), served by `MemStore` (by default) and the plugin's `FsStore`. They are not factory presets because the factory list (`content/presets`, today only Init) is read by the Init patch, the lessons' studies, the tools and the benches, and most of the starters' kinds are hidden ([presets.md](presets.md#files-and-folders)).

**Never in Recreate, lessons or anything generated.** `Editor::frame` computes "restricted" each frame: Recreate mode (entered, a round, a duel round) or a live lesson, from the editor's Recreate and Learn state and from the instance's saved round and lesson. Restricted, the menus get `Room::experimental = None` (exactly the regular menus, no switch) and `Presets::set_restricted(true)` keeps starters out of every list, hides the Starters tab and refuses to load one ("Starters are not loaded during a Recreate round or a lesson"), and refuses any other preset that holds a hidden kind (a user preset saved from a starter; lane FXC) with the session's message, "experimental modules (pad) stay out of Recreate rounds, duels and lessons: end the round or the lesson first". Nothing below `enth-ui` reads the switch: it is one field of `UiState`, read once in `frame.rs`, and the layering (`xtask/layers.toml`) keeps every crate that generates or scores (`enth-challenge`, `enth-solver`, `enth-learn`, the bank, the answer codes) below `enth-session`'s editor state, on `ModuleKind::listed()`, which is unchanged. Tests: `tests/recreate.rs::the_experimental_switch_changes_nothing_in_recreate` (with the switch on and off: Recreate mode's and a round's Add menus are the same accessibility tree node for node, and the dealt start patch, the round view with its code and score, and the round log with its result code are the same bytes), `tests/learn_panel.rs::a_lesson_ignores_the_experimental_switch`, and `enth-session`'s `the_starters_are_embedded_as_their_own_source_and_never_as_factory_presets` (no starter and no hidden kind among the factory presets).

**The session refuses them too** (lane FXC, review 2 F8; [session.md](session.md#hidden-module-kinds-stay-out-of-rounds-and-lessons-lane-fxc)): while a round or a lesson is live it seats no patch that holds a hidden kind, from a preset load, a host state load (the round's patch plays on and is what the next save writes, the flag naming the refused text: review 8, F1) or an edit that adds one, so a path the editor does not guard cannot bring one in. The editor's restriction adds Recreate mode before a round, which the session does not know of. Tests: `tests/guards.rs` (`f8_*`), and the session's `tests/game.rs` and `tests/learn.rs`.

## The Recreate hook (lane SKR)

**Lane SKR's skeleton plays a round through the header's Recreate hook; lane RUI replaces the bar with the real challenge bar, results drawer and settings (wave 4).** The `recreate` feature is on by default in `enth-ui` and `enth-plugin` since SKR; the hook draws nothing until a shell hands the editor a round view, so kittest, the dev window and every snapshot that never does are unchanged.

- **The seam** (what a shell does each frame, and what RUI builds on): `Editor::set_round(GameEdit::round())` before the frame; the bar pushes `Intent::Game(GameIntent)`, which the editor queues (`Recreate::push`) instead of applying, since it holds only a `SessionEdit`; `Editor::apply_game(&mut dyn GameEdit, seed)` after the frame applies them (`recreate::bar::apply_game`; the shell supplies a 40-bit seed for a round from settings); `Editor::hold_scores(results)` before the shell hands worker results to `Session::game_job_done`. The plugin's glue is `Glue::round_frame` ([plugin.md](plugin.md#the-recreate-round-lane-skr)).
- **The skeleton bar** (replaced by lane RUI's challenge bar and results drawer, [below](#the-recreate-ui-lane-rui)): **Start** (level 1), then **Target ▶**, **Mine ▶** and a **Round** menu (Submit, Hint, Reveal, End), which became **Rate yours** while the blind rating was asked, and a one-line readout on the status line (`Recreate::readout`, kept by RUI). `hold_scores` keeps the `Scored` result back until the player answers, so the session records the rating before the score (it refuses a rating after the first score is recorded); RUI kept that too.
- **Tests**: `tests/recreate.rs` drives Start → Target ▶ → Mine ▶ → Submit → the rating (the score held back) → Hint → Reveal → End over a real `Session`, the worker's jobs run between frames with the same `enth-challenge` functions; `recreate_round_live.png` shows the bar beside the Presets group and the readout on the status line at 1200 × 800; `bar.rs` unit tests cover the view, the rating hold and the readout.
- **For RUI**: the bar uses no size token of its own (default buttons and menus in `text.body`), so `theme/sizes/recreate.rs` is still empty; the reserved `challenge_bar` and `results` regions are untouched; the no-peek check (no label or tooltip shows a target value) is RUI's. `RoundView::params` (the randomized addresses) and `knobs` (the rings) are not drawn yet.

## The Recreate UI (lane RUI)

**A round is played in the header row and the overview slot; the cards stay where they are.** Lane RUI replaced SKR's skeleton bar with the challenge bar, the results drawer, the randomizer settings page and the score overlay (`editor/recreate/`, feature `recreate`). Everything draws through SKR's seam and nothing at all until a shell hands the editor a round view, so every snapshot of a shell that never does is unchanged.

**The header row.** In Recreate mode the challenge bar takes the Presets group's place, from the wordmark to the right-hand row's leftmost control ("+ Add"); Add, Undo, Redo and the master knob stay.

| When | The header row shows |
| --- | --- |
| Play | **Recreate** in the right-hand row, left of "+ Add": enters Recreate mode |
| Recreate mode, no round | **Level** and five dots (a click picks level 1–5: code v1's presets; "custom" after the settings page changed them), a code field ("Paste a code"; Enter or **Start** decodes it, and a code that does not decode says why on the status line), **Start**, **Settings…**, and × at the right end (back to Play, the Presets group returns) |
| A round | the level's dots, **Target ▶** / **Mine ▶** (a second click turns the side off) / **A/B** (flips at the same position), the timer (active time, "Preparing…" while the target is prepared), **Submit**, **Hint** with the levels used ("1/4"), **Reveal**, and **End** (a menu: **End and restore my patch**, **End and keep this patch**) |

Measured at 1200 × 800 (layout 1): every control of both rows sits inside the header and left of "+ Add" (the round's row ends at 573 px of 660), and the frame reports no overflow, the drawer included (`tests/recreate.rs::nothing_scrolls_at_1200_by_800_in_recreate`).

**The results drawer** takes the overview slot (956 × 98 px at 1200 × 800) once the round has something to show: a submit (from the rating on), a hint or a reveal. **Modulation** (named "Show modulation") gives the slot back to the source tiles and routes, and **Results** ("Show results", over the overview's top right corner) brings the drawer back; a new submit or hint brings it back too.

1. **Submit asks first.** "How close is yours to the target?" with **1**…**5** ("Rate 1"…"Rate 5"; "Nothing like it" to "I can't tell them apart") and **Skip**. `hold_scores` keeps the score back until the answer, so the rating is blind (`game_rate`).
2. **Then the score**, in three columns: **sound %** against the pass mark ("✗ Not yet • pass mark 90 %" or "✓ Passed …", the glyph and the words in the score ink, never colour alone), structure % and combined %, the time (or "Passed at m:ss"), the submits and "assisted"; the **components** in lane SS's order, a badge each (✓ close, ~ a bit off, ✗ far off) and `component_text`'s words (a line cut short shows the whole text as its tooltip); then the latest **hint** ("Hint 2/4: …", two lines), the **vote** beside "Score felt" (**Too low**, **About right**, **Too high**: `game_vote`, the chosen one stays selected), **Disagree…** (a note card over the editor: "What did the score get wrong? (optional)", **Send** logs it at once with `game_dispute`, **Cancel** or Escape closes it), and the next actions: **Try again** (the same code from its start patch: a new round, so the old one ends `new_round`), **Reveal** ("Reveal the target", while the round is open), **New round** (the round's settings with a fresh seed; GR1's "want more").

The drawer never reads a component's `target` or `answer` readings, nor SS's `jnd`, `floor` and `scale`.

**The score overlay** (`recreate/overlay.rs`, `RoundOverlay`, built from each frame's round view): after the first score, a Good / Near / Bad ring with its glyph on every row of the structure score that has a control in the player's patch (`RoundView::rings`, `answer_addr`), live after that (the session's `Rings` jobs). A knob draws its own ring; a switch, a segmented control, a route's matrix cell or route-list row and a module's enable toggle get `overlay::paint_score` (a thin outline and the glyph at the top right). Route rows (`lfo1 -> filter1.cutoff`) and enable rows (`osc2.enabled`) are read with `RingAt::parse` (the session's `rings()`, added beside `knobs()`). A row whose control the player lacks (a missing route) has nothing to ring. The `dim_unused` assist (the settings page's "Dim the modules the target leaves alone") dims every module none of whose parameters the target randomized (`RoundView::params`), and the built-ins' unrandomized parameters; nothing is ever hidden. **It counts as an assist** (lane HINT, FU1): once the dimming shows in a round (the assist on, the target's parameters known, a phase the session accepts), `Recreate::set_round` queues `GameIntent::DimUnused` once, the shell applies it with `game_dim_unused`, and the round is assisted from then on (`RoundView::dim_unused`, `AssistsUsed::dim_unused` in the round log), even if the assist is turned off later.

**Hint highlighting** (lane HINT, FU1; `recreate/overlay.rs`, `RoundOverlay::point`). The latest hint (`RoundView::hint`, kept on the coach's ladder by the session) marks what its text names on the player's controls: an outline in `color.accent.value` (`stroke.thick`, a `space.tight` gap outside the control, `radius.small`), with ↑ or ↓ (`glyph::RAISE`, `glyph::LOWER`) inside its top left corner when the text says raise or lower; never a value, never colour alone for the direction. `Overlay` grew `ParamOverlay::hint` (a `Pointer`: `Here`, `Raise`, `Lower`) and `module_hint`, which `overlay::apply` copies to `ParamView::hint` and `CardView::hinted`; `card.rs` paints them with `overlay::paint_hint`.

| Level | The text says | Marked |
| --- | --- | --- |
| 1 | which aspect is off, and how | nothing (an aspect is not a control) |
| 2 | which module (or region) | the module's card; nothing for a region (the voice settings, the modulation routes, general advice) |
| 3 | which parameter, and which way | the parameter's control, with ↑ or ↓ (a categorical parameter or a route's destination: the outline alone); its card instead while "More" hides the control (`CardView::hint_behind_more`) |
| 4 | a value range (a route: its source too) | as level 3; a route hint also outlines its source module's card |

The mark clears when the next hint replaces it, at a reveal (the answer is loaded), and when the round ends. `Close` hints (nothing to fix) point at nothing. A control drawn outside a card (the header's master knob) is not marked.

**The settings page** (**Settings…**) is a sheet over the body, like the preset browser's: the level (1–5, a preset's settings) and the difficulty (0–100), an amount per category (Oscillators, Filter, Envelopes, Modulation, Effects, Structure: "Auto" follows the level, else 0–100 %), Musical (0–100 %), the template (this build has the starter superset only) and the assist; **Start round** starts from them. It makes a `RandomSpec` and nothing else (`Settings`, integers only, the generator and the seed left to the shell); a level's settings give a short code, any other a long one, and the page says which.

**No peeking** (`tests/recreate.rs::no_target_value_or_reading_is_visible_or_reachable_until_reveal`): during a level-3 round, scored and hinted, no text the editor shows contains a randomized target value as the editor writes it ("989 ms", "587 Hz", "+12 st") or a component reading (whole tokens, three significant digits or more). It reads every painted galley (tooltips, menus and popups included) and every accessible label, value and description, while hovering each of the 50-odd controls with the drawer up and again with the overview up, with the End menu open and with each randomized control's right-click menu open. Values the start patch shows anyway are the player's own and are left out. After Reveal the same check finds the target's values on the knobs, so it can see them.

**A silent target is dealt again** (R1/S1 lane INT; lane GC found that a silent target scores any silent answer 100 %). `prepare_round` refuses it and the round breaks with `GameError::SilentTarget` before anything loads. For a round the editor dealt (a level's **Start**, **Start round**, **New round**), `set_round` queues the same settings again (`New(spec)`, a fresh seed from the shell), once per broken round and up to `MAX_REDEALS` (8) in a row, with "That target was silent: dealing another…" on the status line; after eight it stops and asks for more Musical. A pasted code or **Try again** stays broken with the hint. The broken round was never played, so it leaves no round-log line (`state.rs` tests; `tests/recreate.rs::a_silent_target_is_dealt_again_with_a_fresh_seed`).

**The seam**, unchanged from SKR (`set_round`, `apply_game`, `hold_scores`, `Intent::Game`): `Recreate::push` keeps view changes (`GameIntent::View`: the mode, the level, the code field's text, Start, the settings page, the drawer, the note) and queues the round's intents for the shell: `Start { level }`, `New(spec)` (the seed replaced by the shell's), `Code(code)`, `Listen`, `Submit`, `Rate`, `Hint`, `Reveal`, `Vote`, `Dispute(note)`, `End`. A pushed intent asks egui for one more pass, so the change shows without waiting for input.

**Repaint.** The Recreate UI asks for no frames of its own: with a scored round live, the drawer up and the rings drawn, an idle editor's frames ask for `Duration::MAX` (`an_idle_editor_with_a_scored_round_asks_for_no_frames`); the timer's next second and settled jobs are the shell's `RoundView::wake_at_ms`, as before.

**Accessibility labels** (kittest finds the controls by them): "Recreate", "Level 1"…"Level 5", "Challenge code", "Start", "Settings…", "Leave Recreate"; "Level n of 5", "Target ▶", "Mine ▶", "A/B", "Time m:ss", "Submit", "Hint", "Hint level n of 4", "Reveal", "End", "End and restore my patch", "End and keep this patch"; "How close is yours to the target?", "Rate 1"…"Rate 5", "Skip"; "Sound n %", "✓ Passed • pass mark 90 %" or "✗ Not yet • …", "Structure n %", "Combined n %", each component as "<badge> <words>", "Hint n/4: <text>", "Too low", "About right", "Too high", "Disagree…", "Dispute note", "Send", "Cancel", "Try again", "Reveal the target", "New round", "Show modulation", "Show results"; the settings page's "Recreate settings", "Close settings", "Settings level 1"…"5", "<Category> follows the level", "<Category> amount", "Template", "Dim unused modules", "Start round".

| Token (`theme/sizes/recreate.rs`) | Value | For |
| --- | --- | --- |
| `size.recreate.level_dot` | 14 | one level dot (a click target before a round); also a component row's badge column |
| `size.recreate.code_field` | 132 | the code field |
| `size.recreate.timer` | 40 | the timer, fixed so the bar does not shift |
| `size.recreate.drawer_score` | 180 | the drawer's score column |
| `size.recreate.drawer_component` | 188 | one of the two component columns |
| `size.recreate.drawer_row` | 16 | a component row, a line of the drawer's text |
| `size.recreate.settings_width` | 560 | the settings page's card |
| `size.recreate.settings_label` | 120 | its label column |
| `size.recreate.settings_slider` | 220 | its sliders |
| `size.recreate.dispute_width` | 320 | the "Disagree…" note's card |
| `size.recreate.dispute_rows` | 3 | the note field's rows |

Glyphs: `DOT_ON` ●, `DOT_OFF` ○, `PLAY` ▶, `GOOD` ✓, `NEAR` ~, `BAD` ✗, `CLOSE` ×, `BULLET` •; colours `score.good`, `score.near`, `score.bad` with their glyphs.

**Frame cost** (`examples/frame_bench.rs`, a fourth argument `recreate`: every case inside a level-5 round whose patch is the case's, scored once and hinted; callgrind on release, (I(250) − I(50)) / 200, measured on the same machine and build):

| Case | No round | In a round |
| --- | --- | --- |
| P1 default, idle | 6.83 M | 7.03 M |
| Maximum patch, idle | 9.10 M | 8.95 M |
| Maximum patch, live with the spectrum, minus `engine` (10.43 M) (the worst case) | 9.70 M | 9.41 M |

The drawer costs less than the overview it replaces at the maximum patch (eleven tiles and a scrolling route list), so a round's worst case keeps 5.9 % of the proposed 10 M limit. Without a round the worst case is 9.70 M on this build (AM measured 9.58 M before PBU's header and the later merges).

**Tests** (`crates/enth-ui/tests/recreate.rs`, through a real `Session`, the real `sound/1` and `structure/1` scorers on the test's worker, by label): a round from Recreate to End through the bar and the drawer (the A/B switch, the rating held before the score, the drawer's numbers and components against the report, the rings against the rings, a hint, the vote, a dispute line with its note, Reveal, End and restore, the round log's lines as JSONL); Skip; the rings following the player's edits without a submit; a level-5 round's route and enable-toggle rings, and the overview switch; Try again and New round (`new_round` log lines); a pasted code and a bad one; the settings page's custom spec (a long code) and the dim assist; the dim assist marking the round assisted and the round log saying so, against the same start without it (lane HINT); a hint highlighting what its level names, level by level, cleared by a reveal and the end (lane HINT, `a_hint_highlights_its_control`); nothing scrolling at 1200 × 800; no bar without a shell that plays rounds; no peeking; no idle frames; snapshots; REAPER's click points. Snapshots (lavapipe, 1200 × 800): `recreate_before.png` (the bar before a round), `recreate_round_live.png` (a round, Target ▶ on), `recreate_rating.png` (the blind rating), `recreate_results.png` (the drawer and the rings), `recreate_settings.png`, `recreate_hint.png` (lane HINT: a level-3 hint's outline and ↑ on its knob). Unit tests: `state.rs` (the hold, Start from the code field or the settings, the drawer's rules), `settings.rs` (presets give short codes, custom settings are integers and valid), `overlay.rs` (rings on params, routes and toggles; the dim assist; what each hint level marks, lane HINT). The plugin's `tests_game.rs::the_vote_and_the_dispute_reach_the_round_log_file`: through the real worker, the dispute line is in the file at once and the `end` line carries the vote and the rating.

**Left for later:**

- ~~The `dim_unused` assist is an editor setting: `AssistsUsed` has no field for it, so a dimmed round is not marked assisted.~~ Closed by lane HINT (FU1): `AssistsUsed::dim_unused` (additive, written only when true), recorded by the session (`game_dim_unused`) once the editor sees the dimming show; the round log and the results carry it.
- ~~The coach's structured fields (`aspect`, `module`, `param`) could highlight a module or knob, but `CoachHint` carries only the level and the text.~~ Closed by lane HINT (FU1): `CoachHint` carries them (docs/session.md, "What a hint points at"), the plugin's hint job fills them, and the overlay marks the hinted control ([Hint highlighting](#hint-highlighting-lane-hint-fu1)).
- A route hint's matrix cell and route-list row are not marked: the results drawer covers the overview while a hint shows. Its destination control and source card are.
- No "Daily" seed yet (the code field takes a daily's code when one exists).
- Route rings show only while the overview is up (the drawer takes its slot); a route the player lacks has no ring anywhere, only its share of structure %.

## The Learn view (lane LUI)

**A lesson is a layout plus an overlay: the lesson pane beside the cards, and the step's view laid over them.** Lane LUI replaced lane SKL's minimal panel (F2l) with the view in `editor/learn/` (feature `learn`, which the plugin's `learn` feature turns on). The design of record is [learn.md](learn.md#the-learn-view); the lesson types, the player and the markdown AST are `enth-learn`'s, the live binding `enth-session`'s ([session.md](session.md#learn-lane-sl-r2)).

**The seam**, copied from Recreate: `Editor::set_lesson(LearnEdit::lesson())` before every frame (the session's read model), `Editor::set_library(&Library, Progress)` when the window opens (the shell's installed packs, the refused ones, and the progress file; SKL's `set_lessons` still works), `Intent::Learn(LearnIntent)` while drawing, and `Editor::apply_learn(&mut dyn LearnEdit)` after the frame. The intents: `Toggle` (show or hide the pane), `Browse(bool)`, `Shelf`, `Start(i)`, `Next`, `Back`, `Hint`, `Show`, `Choose(i)`, `Listen(Option<i>)`, `Flip` (A/B), `Review` (a placeholder for lane REV) and `End(Restore | Keep)`. A queued intent asks egui for one more pass, never a timer. The plugin's glue (`Glue::round_frame`, `Glue::set_lessons`) does all of it ([plugin.md](plugin.md#learn-lane-skl-r2)).

### Where the pane goes

**The built-in layout `learn`** (`layout/learn.json`, in `layout::BUILTIN` with the `learn` feature) is drawn while the pane shows, unless the editor's own layout places the `lesson` region itself (then that layout is kept, with the pane in its region):

| Row | Holds |
| --- | --- |
| `size.bar.header` | the header and the output region, as in layout 1: a lesson's round keeps the whole header for its challenge bar |
| share | the cards column (macros, then layout 1's signal row of sources and the filter lane, the modulator band, the effects lane at its right) and the **`lesson` region**, `size.learn.pane` (320 px) wide |
| `size.learn.overview_height` (98) | the overview **across the whole window** (1,184 px at 1200 × 800, wider than layout 1's 956), so a round's results drawer and the route list keep their width |
| `size.bar.status` | the status line |

**Hiding the pane is the collapse.** The pane's **Hide** (and the header's entry) toggles it: hidden, the editor draws its own layout over the whole window, the lesson goes on (its overlay stays), and the header's entry reads **Lesson n/m**; a click brings the pane back. In Recreate mode the entry steps aside for the challenge bar, as the Presets group does, so a lesson's Recreate step keeps the pane (its **Hide** is disabled there).

**Focus.** A step whose view says `layout = "focus"` shows, beside the pane, only the modules it highlights or leaves editable (the built-ins stay); with the pane hidden, focus gives way and the whole patch shows. A module the step hides (or focus leaves out) also loses its source tile and its routes in the overview.

**The overflow report at 1200 × 800** (`tests/learn_view.rs`, `Editor::report()`):

| Case | What does not fit |
| --- | --- |
| The steps of How a lesson works and Low-pass cutoff that hide what they do not use or are focus steps (6 of their 16) | nothing |
| Their Recreate steps after Submit (the results drawer in the overview row) | nothing |
| Their steps with no start of their own that carry the player's patch over (7 of 16; the test's player has Init) | nothing for Init; a patch the size of the P1 default overflows as the next rows say |
| Their Listen and Choose steps right after a round, which carry the round's full starter over (3 of 16) | down only (lane UIL; report 03 measured the band 276 px past its right edge): the strips by 144 px, the band by 214 px and the effects lane by 84 px for a patch the size of the P1 default |
| The P1 default with the browser open | the same, and the browser's list scrolls by 49 px in the pane (LUI measured 4 px; since lane UIL the bar has a lane of its own while the list scrolls, so its lines are narrower) |
| The pane hidden (layout 1), the P1 default | nothing |
| The maximum patch, the pane open | every card region scrolls on its own (sources 104, filter lane 723, effects 546, the band down past its rows of two cards, where it ran 1,188 px sideways) and the route list by 63 |

So a lesson fits beside the pane when its steps hide what they do not use: the content lanes should give a step that carries a full starter over (the Check steps after a round, a Name step on the player's own patch) a `hide` list or `layout = "focus"`; a player can always hide the pane.

**Beside the Create panel** (lane SK3's minimal panel, feature `create`; merged with this layout by lane SK3M). The Create panel is not a layout region: while it is open it takes a column `size.create.pane` (320 px) wide at the window's right edge, `space.gap` in, **under the layout's top row**, and the layout places the rest left of it (`frame.rs`, `beside`: the regions of the header's row come from the layout over the whole window, the others from the layout over what the column leaves, so the header keeps its width as it does for a lesson's round). A layout whose header is not in its top row, or whose regions would then overlap (a custom one), goes left of a column the window's height. The four cases: neither (the editor's layout over the window), Learn only (the layout `learn`), Create only (the editor's layout beside the panel) and both (the layout `learn` beside the panel: the lesson pane sits left of the Create panel). A file dropped anywhere on the window goes to Create whenever the shell says create is available, whatever is open (it opens the panel). The overflow report lists the pane's scroll as `learn` and the panel's as `create`.

| At 1200 × 800 (`tests/learn_create.rs`) | What does not fit |
| --- | --- |
| Init, in each of the four cases | nothing; with both open the cards column is 1200 − 2 × 320 − the gaps (528 px), and the layout `learn_beside` stacks dense cards in it (lane UIL; the layout `learn` gave the strips 72 px there and squeezed the card) |
| The P1 default, both open | down only: the strips by 217 px, the effects lane by 369, the band by 175; the overview row (as narrow as the cards column) by 51 (tiles) and 63 (routes) |
| The P1 default, Create only | the layout `beside`: the effects lane by 34 px and the modulators lane by 94, down; the route list by 3 |

Snapshot: `learn_create_open.png` (both open over Init, lavapipe). The rule for every column is [above](#beside-a-column-no-card-is-cut-sideways-lane-uil): no card is cut sideways; a player who wants a full patch without scrolling hides one of the two, or widens the window.

### The pane

**With no lesson** (or after **Lessons** over a live one) the pane is **the lesson browser**: a tab per track, **the tour first** (its lessons in order, numbered; a lesson whose pack is missing is listed as not installed), and **All lessons** (each pack's title, id, version and lessons in order). A row is **Start** (**Restart** for the live lesson), the title, its progress ("3/10", "✓ 10/10" once every step is done, in the score ink with the glyph) and the objective. Refused packs are listed with their reasons. **Review** is there and disabled ("comes in a later update") until lane REV feeds it. The progress is the file the shell handed over, plus the steps the view saw pass since (the file stays the shell's: `LearnRequest::Record` writes it).

**In a lesson**, top to bottom: the title row (the lesson's title, **Lessons**, **Hide**); the progress row (a dot per step: the current one in the value accent, done ones in the label ink; "Step n of m • <kind> • <state>", with Listen, Read, Try, Recreate and Choose for the kinds and "✓ Passed", "Checking…", "Lesson complete" for the state); the step's text, which scrolls; and **the controls, anchored to the pane's bottom** so they stand at the same place whatever the text (the REAPER `lesson` scenario clicks them by position):

| From the bottom up | What |
| --- | --- |
| The way on | **◀ Back**, **End** (a menu: **End and restore my patch**, **End and keep this patch**), **Next ▶** (**Finish ▶** on the last step) |
| Do and Choose | **Hint** and **Show me** (both mark the step helped) |
| Choose | a button per answer, under "Your answer:" |
| Listen and Choose | **■ Stop** and **A/B** (the other of the last two examples played, at the same position: they share the Target ▶ slot), above them a **▶** per example in rows that fit |
| Above | the verdict ("✓ Right.", "✗ Not that one: listen again.", "✓ The answer is B."), the latest hint in the value accent, "Working out a hint…", the last refusal in the bad-score ink |

A **Recreate** step is played with the Recreate UI unchanged (the challenge bar in the header, the rings, the results drawer in the overview row); the pane keeps its text and a line that says where the round's controls are. Its overlay is the round's laid over the step's (`overlay::Layered`: hidden beats dimmed beats highlighted; rings, the round's hint and the dim assist from the round; locks from the step).

**The text** is `enth-learn`'s block AST (`markdown::parse`), drawn with tokens only; the pane never sees markdown:

| AST | Drawn as |
| --- | --- |
| Heading 1, 2–3 | `text.title`, `text.strong` |
| Paragraph; list (bulleted, numbered, nested) | runs that flow and wrap, `text.body`; `•` or `n.` markers in the label ink, items indented by `space.section` |
| Strong, emphasis, code | `text.strong`; italics; `text.value` on `surface.recessed` |
| `enth:<selector>` link | underlined in the value accent; **hovering it outlines its control on the cards** (a route: its destination and its source's card; a module: its card). The pane is drawn before the cards, so the outline shows in the same frame |
| `enth:play/n` link, `play n` widget | plays example (or option) n, or stops it while it plays ("Play <label>" for the widget) |
| `https:` link | opens the browser through egui's `OpenUrl` (no network code) |
| `control <param>` widget | the live knob, under its own id (`ids::param(addr).with("lesson")`), so it never clashes with the card's: the same gestures (one undo step a drag), dimmed when locked; hovering it outlines the card's control. A switch or a short enum shows its value as a chip; a module, route or macro selector shows as a chip that outlines it |
| `scope` widget | the live scope from the telemetry the output region draws, `size.learn.scope_height` tall |
| `shape <module>` widget | an envelope's stages or an LFO's wave from the live patch, `size.learn.shape_height` tall |

### The overlay's highlight and lock

Additive in `overlay.rs` (docs at the top of the file):

- **`Emphasis::Highlighted`**: what a step highlights (`view.highlight`) and the hovered link. A control gets a thin outline in the value accent a tight gap outside it (`paint_highlight`, `stroke.thin`); a module's highlight outlines its card. Static, so it asks for no frames. A revealed hint's thick outline still reads stronger.
- **`Overlay::locked` and `Overlay::module_locked`** (default false): what the step locks (`view.locked`). The control is drawn dimmed with a **lock glyph** on its top right corner (`paint_lock`: a shackle over a filled body, `size.learn.lock`, the label ink; Inter has no padlock), a locked module's card carries it on its title row, left of "More" or "…". Hovering a locked control sets the not-allowed cursor and the status line reads "<path> <value> Locked in this step: the lesson keeps it where it is, so you hear only what it teaches", as a refused drag-to-modulate target names its reason. **The session refuses the edit anyway** (`SessionError::Locked`), and its hint shows at the status line's right end.
- `ParamView::locked`, `CardView::highlighted` and `CardView::locked` carry them to the cards (`cards/view.rs`, `cards/card.rs`, additive).

**Repaint.** The Learn view asks for no frames of its own: a settled lesson's frames ask for `Duration::MAX` on every step kind (an example playing, a passed Try step, the browser); job results and the lesson's settle moment (`LearnView::wake_at_ms`) wake the editor through the shell. In a Recreate step the round's own clock asks for its next second, as in any round.

**Accessibility labels** (kittest drives the view by them): "Learn" or "Lesson n/m" (the header's entry); "Lessons", "Hide lesson", "Hide lessons", "Back to the lesson", "Review", the track titles and "All lessons" (tabs), "Start <title>", "<title> progress d/n"; "Step n of m <state>" (a status); "Back", "Next", "Finish", "End lesson", "End and restore my patch", "End and keep this patch"; "Listen <label>", "Stop listening", "A/B", "Choose <label>", "Hint", "Show me"; links by their text; "Play <label>" for a play widget.

**Tests.** `crates/enth-ui/tests/learn_view.rs`, over a real `Session` with the worker's real functions (`evaluate_sounds`, `prepare_challenge`, `score_round`, `score_structure`) and the `basics` pack built from `content/lessons/basics`: **two lessons completed by label** (How a lesson works and Low-pass cutoff, every step kind: examples played and A/B flipped, the Try steps walked to the witness, the rounds matched and submitted, the answers chosen; every step recorded done; the browser shows both complete); the browser (the tour first, a missing pack's lesson, All lessons, the disabled Review); hiding the pane and the header's "Lesson n/m"; a step's highlight, locks and focus; a hovered link's outline; links and every widget (a play link, a play widget, the text's live knob turning the cutoff as one undo step); a locked control's reason; **no peeking** in a lesson's Recreate step (no text the editor shows, hovering every control, the Hint and the End menu, contains the drawn value; after Reveal it does); **the overflow report**; **no idle frames**. Snapshots (lavapipe, 1200 × 800): `learn_browser.png`, `learn_name_link.png` (a link hovered), `learn_try_focus.png` (a focus step's outline), `learn_round.png` (a lesson round, the lock glyphs), `learn_locked_hidden_pane.png` (the pane hidden on a step that locks three modules). `tests/learn_panel.rs` (lane SKL's) plays the example pack through the pane and pins the REAPER points; `tests/learn.rs` the header's entry; unit tests in `overlay.rs` and `learn/state.rs`.

| Token (`theme/sizes/learn.rs`) | Value | For |
| --- | --- | --- |
| `size.learn.pane` | 320 | the lesson pane's column in the layout `learn` |
| `size.learn.overview_height` | 98 | the overview row across the window in the layout `learn` (what layout 1 leaves its overview) |
| `size.learn.lock` | 9 | the lock glyph's side |
| `size.learn.scope_height` | 64 | a `scope` widget in a step's text |
| `size.learn.shape_height` | 56 | a `shape` widget |
| `size.learn.progress_width` | 56 | the browser's progress column |

Glyphs: `STOP` ■ (new, Inter covers it), `PLAY` ▶, `PREVIOUS` ◀, `NEXT` ▶, `DOT_ON` ●, `DOT_OFF` ○, `BULLET` •, `GOOD` ✓, `BAD` ✗.

**Lane LFU's follow-ups (2026-10-21):**

- **"How close am I?"** joins a lesson's Recreate step after a Submit that did not pass (`LearnView::closest`, the session's `LearnJobKind::Closest`; [learn.md](learn.md#learn-follow-ups-lane-lfu)). From the bottom up, in rows that fit: **How close am I?** (enabled while `closest.available`), **Look harder** once it has answered (about 1,000 renders), **■ Stop** while it searches ("Stop searching"; cancels), and **Try a new one** when a sibling redo is due (after a reveal, the coach's last hint or a passing answer). Above them, in the value accent: "Looking for the nearest passing sound… 42 of 300 renders" while it runs, then "N moves away: Cutoff (filter1.cutoff) down a little; …" (the session's `move_size`: a touch, a little, a lot, or change for a switch), with each control's exact values ("1.20 kHz → 850 Hz") only once the round is revealed, or "No passing sound found near yours…" when it found none. **On the cards**, `LessonOverlay` rings each control the answer would move (Good when it stays, Near for a touch or a little, Bad for a lot or a switch) with the hint's pointer (↑, ↓, or the outline alone); in `overlay::Layered` the step's ring and pointer now read over the round's when it has one. Labels: "How close am I?", "Look harder", "Stop searching", "Try a new one". `tests/learn_view.rs`'s `how_close_am_i_after_a_failed_submit` plays it by label, no value before Reveal.
- **The browser's bottom row:** **Open packs folder** (`LearnIntent::OpenPacksFolder`; the shell, which knows the folder through `Editor::set_packs_folder`, makes it if missing and opens it through egui's `OpenUrl`, read with `Editor::take_open_packs_folder` after the frame, since the editor does no I/O; disabled without a folder) and **Get more lessons** (`OpenUrl` to the releases page, `browser::RELEASES_URL`). The list scrolls above them, so its first row stays where it was. Snapshot `learn_browser.png` updated, and `learn_round.png` for the pane's line about the button.
- The plugin bundles the basics pack and turns `learn` on by default ([plugin.md](plugin.md#learn-lane-skl-r2)).
- One Show me now satisfies a `touched` predicate (the player notes the knob's value before its op).
- The basics ear questions after a round are focus steps with nothing highlighted, so they fit beside the pane.

**Left for later:**

- Review waits for lane REV. *(Since built by lane REV: the browser's **Review • N due** plays the weakest due skill's round and is disabled while a lesson is live or before a lesson with a round is passed; [learn.md's Review](learn.md#review-lane-rev), `editor/learn/browser.rs`, snapshot `learn_review.png`.)*
- A route selector in a link outlines its destination and its source's card, not its matrix cell or route-list row; a macro selector outlines nothing (the macro bar takes no overlay).
- A Name step on the player's own patch (no start of its own) still carries a full starter over and overflows beside the pane (LUI's report); a content lane can give it a `hide` list or `layout = "focus"`.

## The Create view (lane PUI)

**"Create from sound" is a column at the window's right edge: drop a sound (or browse to one), watch K candidates grow, hear each against the upload, take one, undo it.** Lane PUI replaced lane SK3's minimal panel (F2s) with the view in `editor/create/` (feature `create`, which the plugin's `create` feature turns on; off by default). The design of record is [r3.md](r3.md#the-create-view-and-the-session); the job runs in the plugin ([plugin.md](plugin.md#create-lane-sk3-r3)), the state machine is the session's ([session.md](session.md#create-lane-sk3-r3)). Where the column goes, beside layout 1 or beside the lesson pane, is [above](#where-the-pane-goes) ("Beside the Create panel", lane SK3M): `size.create.pane` (320 px) wide, under the layout's top row.

**The seam**, copied from Recreate and Learn: `Editor::set_create(CreateEdit::create())` before every frame (a shell that calls it says create is available: the header shows **Create** and a file dropped anywhere on the window is taken), `Intent::Create(CreateIntent)` while drawing, `Editor::apply_create(&mut dyn CreateEdit)` after the frame; and for the folder browser (the editor does no I/O) `Editor::take_create_browse()` after the frame (a `BrowseAt`: the shell's starting folder or a path) and `Editor::set_create_folder(Folder)` with the shell's listing. The intents: `Toggle`, `Choose(path)`, `Start`, `Cancel`, `Audition(branch, which)`, `AuditionUpload`, `Flip(branch)` (the A/B), `StopAudition`, `Use(branch, which)`, `Clear`, `Select(branch)`, `Browse(at)`, `CloseBrowser`. A queued intent asks egui for one more pass, never a timer. The plugin's glue (`Glue::round_frame`) does all of it, the listing with `create::browse::list_at` (one `read_dir` on the GUI thread).

### The column

Top to bottom, on `surface.card`:

| Part | What |
| --- | --- |
| Title | **Create from sound** and **×** (Close; a running job goes on) |
| The drop zone | `size.create.drop_zone` (56) tall on `surface.recessed`: "Drop a sound file here" and "WAV, AIFF, FLAC, Ogg Vorbis or MP3, any length" (AIFF added by lane INTa); the chosen file's name and, after the intake, its length and note ("0.80 s • A3"; a clip under 0.1 s in milliseconds); a file dropped while another file's job runs is only chosen, and says "Start it once pluck.wav is done". While files are dragged over the window it lights (`accent.value_wash`, a `stroke.thin` outline in `accent.value`) and reads "Drop to make patches from this sound" |
| **Browse…**, **Start** | Browse… shows the folder browser (drawn selected while it shows). **A drop or a pick starts a job at once** when none runs; Start runs the chosen file again, each run with the next seed, so it gives new candidates. The last refusal follows in the bad-score ink |
| The intake's findings | How it decoded ("WAV, 16-bit, 48000 Hz, mono"); **which proposal model the job uses, or why none** (R3b, lane PUIb: the shell's `CreateIntake::model` line, "Model: propose-v0-pilot (enth-model-propose-v0-pilot.bin)", "No model: search alone (no enth-model-*.bin found)", "No model: enth-model-x.bin was refused (model_mismatch); search alone"; nothing from a shell that looks for no model); "Note A3 (220.0 Hz) • held 0.30 s of 0.60 s" ("No stable pitch" when unpitched); the trim and the damage in one line ("Trimmed 12 ms before the onset • short: kept whole • low-passed at 11.0 kHz • clipped • noise at −60 dBFS", what applies); then each warning of the intake, a bullet in the near-score ink (a chord, a phrase, several notes, a sound past the cap, channels that cancel). **A short sound is shown as it is and never refused** |
| The progress | The phase ("Reading the file…", "Searching…", "Cancelling…", "Done", "Stopped", "Time's up: best so far kept", "Could not create") with **Cancel** at its right (**Stop** in a quality run); **"Stopped" is a stop the user asked for, "Time's up: best so far kept" a run the clock's cap ended** (lane UIP: the shell posts `Cancelled` for both, so the session records whether a cancel was asked, `CreateView::stop_asked`, and `CreateView::time_capped()` says which); one bar (`size.create.progress_height`) for renders against the cap or time against the cap, whichever is further, reading "800 of 4,000 renders • 1 of 60 s"; **the rungs**: "Rungs 8 › 4 › 2", the branches that reached each rung of successive halving so far (the current one in the value accent while it runs), then "• 4 searching" or "• 2 finalists". A failure shows "✗ message (code)" and its hint instead |
| The K tiles | `size.create.tile_columns` (2) to a row, `size.create.tile_height` (40) tall, **in branch order** so a tile never moves while the ranks change: the rank (1 is the closest) in `text.title`, the start's provenance ("heuristic", "template pluck_1osc", "k-NN 3", and in R3b "model 2" for a branch that grew from the model's hypothesis 2, numbered from 1), the distance in `text.value` ("–" before the first evaluation) and the state (proposed, searching, done, pruned; a pruned tile is dimmed and stays playable and usable), "✓ used" on the one taken last. A click selects it (the value accent's wash and outline); with nothing selected the closest is |
| The compare area | The selected tile: "Candidate 2 • k-NN 2", "start 0.510 → 0.170 • 100 renders • rung 1"; **▶ Candidate**, **▶ Start** (the proposal it grew from), **▶ Upload**; **A/B**, **■ Stop sound** (named "Stop audition"; not "Stop", which is the job's own button in a quality run; lane UIP) and what was asked for last ("▶ the upload"); **Use this** and **Use the start**; "✓ Took candidate 1: the header's Undo gives your patch back" |
| Notes | The shell's notes on the job (the objective, a missing k-NN bank and where it looked, the model file found or each one refused with its hint, a hypothesis dropped, "model propose-v0-pilot: 6 of its 8 hypotheses became starts, 3 of them branches (inference 0.61 s)", the cap), in the dimmed ink. **A path to a bank or model file reads as its file name** ("S2a bank: enth-bank-v2.bin (20000 entries)"), with the note as the shell wrote it, full path included, in the hover (`panel::short_note`, lane UIP; the session's notes and every record are unchanged); a note that lists where a file was looked for keeps its paths |

While the folder browser shows it takes the place of everything under Browse…: **◀ Up** (the parent folder), the folder's name (its path as the tooltip) and **×**; the list, `size.create.browser_row` (20) per row, scrolling inside itself after `size.create.browser_rows` (22) rows: sub-folders first ("Samples ›", a click opens it), then the sound files (`browser::is_sound`: wav, wave, aif, aiff, aifc, flac, ogg, oga, mp3; a click chooses the file, closes the browser and starts the job), each with its size; a folder that cannot be read shows why. Under it a path field ("or type a path") with **Choose**: a sound file's path is chosen, anything else opens as a folder. The browser opens at the listed folder, else the chosen file's, else the shell's start (the plugin: Documents, else home). Nothing is filtered by length or size.

### Audition, A/B and Use this

- **Each ▶ plays once** through the plugin's audition path (lane SK3's one-shot `AuditionSlot`, mixed into the plugin's output): the candidate or its start rendered with the job's performance at the host's rate, or the upload (the job's scored clip, mono, resampled to the host's rate). Nothing plays unless a button is pressed, and the editor never plays audio itself.
- **A/B** plays the selected candidate if the upload was asked for last (or nothing was), else the upload, so repeated clicks alternate; after **▶ Start** the A/B alternates the start and the upload. **Level-matched** by RMS in the plugin: a candidate louder than the upload plays at the upload's level, and the upload plays at the level of the candidate auditioned last when it is the louder; nothing is amplified. Each side restarts from its beginning (a clip is at most 3 s, `create::SCORE_S`). The button is drawn selected while the upload was asked for last.
- **Use this** (and **Use the start**) is `CreateEdit::create_use`: one undo step through the session's preset load (one plan, no host writes, `PatchEdited`), the patch named after the file's stem; refused while a lesson is live, with the hint on the panel. The header's **Undo** gives the patch before back.

**The scroll bar** (lane UIP): the column scrolls when its content does not fit (the frame report lists it as `create`), and then the floating bar gets a lane of its own (`floating_allocated_width` = the bar's width and its two margins, from the theme's scroll style; nothing is reserved while the column fits), so it never covers the last letter of a full-width line. The duel card and the lesson pane (its step's text and its browser's list) reserve the same lane (lane UIL, in `duel/card.rs` and `learn/pane.rs`), and the Ear column its own (lane EUI).

**Repaint.** The view asks for no frames of its own: the progress bar never animates, and the shell's posts wake the editor (each post asks the open editor for a repaint). In every state an idle editor asks for `Duration::MAX` (`an_idle_create_view_asks_for_no_frames`).

**The model's line and tiles** (lane PUIb, `tests/create_model.rs`, by label over a real `Session`): the findings name the model, or say why there is none; a tile from hypothesis k reads "model k+1" and the compare area "Candidate n • model k+1"; the end's note says what the model gave; no line from a shell without a lookup; an idle view with the model's line and tiles asks for no frames. The line is drawn only when the shell sends one, so the existing snapshots are unchanged.

**Accessibility labels** (kittest drives the view by them): "Create" (the header), "Close create", "Drop zone: <file> <length> • <note>", "Browse files", "Start create", "Cancel create"; the phase ("Searching…"), the bar's text ("800 of 4,000 renders • 1 of 60 s"), "Rungs 8 › 4"; "Select candidate n"; "Candidate n • <provenance>", "Play candidate n", "Play the start of candidate n", "Play the upload", "A/B candidate n against the upload", "Stop audition", "Played last: <what>", "Use candidate n", "Use the start of candidate n", "Took candidate n"; the browser's "Parent folder", "Close browser", "Open folder <name>", "Choose <name>", "Sound file path", "Choose file"; each finding and warning by its text.

| Token (`theme/sizes/create.rs`) | Value | For |
| --- | --- | --- |
| `size.create.pane` | 320 | the column's width (lane SK3) |
| `size.create.drop_zone` | 56 | the drop zone's height |
| `size.create.choose` | 88 | the room the browser's path field leaves for **Choose** |
| `size.create.tile_height` | 40 | one candidate tile |
| `size.create.tile_columns` | 2 | tiles per row (K = 8: four rows) |
| `size.create.rank_width` | 18 | a tile's rank column |
| `size.create.browser_row` | 20 | one row of the folder list |
| `size.create.browser_rows` | 22 | the rows the list shows before it scrolls |
| `size.create.progress_height` | 16 | the progress bar |

Glyphs (existing): `CLOSE` ×, `PLAY` ▶, `STOP` ■, `PREVIOUS` ◀, `PATH` › (a folder, the rungs), `SEND` → (start to candidate), `BULLET` •, `GOOD` ✓, `BAD` ✗, `MENU` … (a cut name).

**The overflow report at 1200 × 800 with Create open** (`tests/create_view.rs`, `Editor::report()`; the four states: the empty panel, the browser over 31 entries, a job running with K = 8 after round 2 with the intake's chord warning and a long bank note, a finished job with the A/B and a candidate taken):

| Case | What does not fit |
| --- | --- |
| Init, every state | nothing |
| The P1 default, the empty panel, the browser, a job running | the layout `beside` next to the panel ([lane UIL](#beside-a-column-no-card-is-cut-sideways-lane-uil)): the effects lane by 34 px and the modulators lane by 94, down, no card cut sideways; the route list by 3; **the panel itself never scrolls** (its list scrolls inside itself) |
| The finished job (its candidate taken, Init with another level) | nothing |
| A real K = 8 job at its end (quality or flash, the notes the plugin posts: both banks, the model, the cap and the model's summary, with absolute paths), over Init and the P1 default | **the panel does not scroll** (`a_real_jobs_notes_do_not_make_the_panel_scroll`; the live check at 7ee1f4d saw it scroll by 72 px before the paths were cut to file names) |

**Tests.** `crates/enth-ui/tests/create_view.rs`, over a real `Session`, the test playing the shell (the intake of a real clip through `enth_analysis`'s intake, re-exported by the session: a synthetic chord, so its warning is real; rounds of K = 8 through rungs 8, 4, 2; the end) and listing folders from a table, by label: **the flow from a drop** (the drop starts the job, the intake's findings and warning, eight tiles, the rungs, a tile selected, its candidate and start played, the A/B both ways, Stop, Done, **Use this** as one undo step named after the file, the header's **Undo** back to the patch before, **Use the start** and undo); **the flow from the folder browser** (the start folder, a folder opened, ◀ Up, a typed folder, a file chosen, a 20 ms clip shown in milliseconds and kept whole); **cancel** (a file dropped meanwhile waits for Start; one `Cancel` in the click's frame, never twice, "Cancelling…", the cancelled job's candidates still usable) and a failure's message and hint; **the overflow report**, with a real job's notes (lane UIP: `a_real_jobs_notes_do_not_make_the_panel_scroll`, `the_time_cap_does_not_read_as_a_stop`, `the_audition_stop_is_not_labelled_like_the_jobs`); **no idle frames**; snapshots (lavapipe, 1200 × 800): `create_empty.png`, `create_browser.png`, `create_running.png`, `create_done.png`. `tests/create_panel.rs` (lane SK3's, kept: the typed path now lives in the browser) and `tests/learn_create.rs` (lane SK3M's; its snapshot `learn_create_open.png` redrawn with the view's empty panel) still pass. Unit tests: `state.rs` (a choice starts a job, a second Start takes the next seed, the browser asks once), `browser.rs` (the listing's order and filter, sizes), `drop_zone.rs` (lengths, note names), `progress.rs` (counts). The plugin: `tests_create.rs`'s `the_upload_plays_level_matched_against_the_candidate_played_last` (a real job; the candidate, then the upload, within 5 % in RMS, louder or quieter) and the resampler and gain; `create/browse.rs` (a real folder: folders first, sound files only, hidden ones left out, a one-byte file listed); the session: `tests/create.rs`'s `the_upload_plays_once_the_intake_read_the_file`.

**Left for later:**

- The A/B restarts each side from its beginning; a flip at the same position (as Recreate's) needs a two-clip player on the audio thread.
- The settings (K, the time cap) are the session's defaults (8, 60 s); the view has no control for them yet.
- Whether REAPER drags media items into the plugin window as files is still the open check of [r3.md](r3.md#file-input); the browser is the fallback either way.
- The dev window does not run create jobs (it has no `enth-create` thread); the view is exercised in kittest and the plugin.

## The duel card (lane DUI)

**Duels with a friend over any chat: share a round's result, paste their whole message, check their answer on this computer, compare side by side, open their sealed answer once you have played, load it as one undo step, and find every duel again in the history.** Lane DUI grew lane SKD's minimal card (F2d) into the card in `editor/duel/` (feature `duel`, which the plugin's `duel` feature turns on; a default feature of the plugin since lane INT5, 2026-11-29, and still off in `enth-ui`'s own defaults). The design of record is [duels.md](duels.md); the jobs, the salt and the history file are the plugin's ([plugin.md](plugin.md#duels-lane-skd-r5a), `enth-plugin/src/duel/`), the state machine is the session's ([session.md](session.md#duel-lane-se-r5a)).

**Where.** No header entry: **Duel** sits in the overview region's bottom-left corner while the card is closed, and the card takes a column at the window's right edge (`size.duel.pane`, 340 px, under the layout's top row), as the Create panel does; the duel card wins the column while both are open. A duel that opens (a paste, a Share, **Open** in the history) opens the card.

**The seam.** `Editor::set_duel(DuelEdit::duel(), ShellDuel)` before every frame (a shell that calls it says duels are available); `Intent::Duel(DuelIntent)` while drawing; `Editor::apply_duel(&mut dyn DuelEdit)` after the frame; then `Editor::take_duel_asks()` (lane DUI; `take_duel_share()` is lane SKD's and still works) hands the shell a `ShellAsks`: **Share** clicked, a history entry to reopen, the codes a Read imported (so the shell keeps the friend's in the history) and the friend's name typed. `ShellDuel` carries the shell's codes, "making", what it said, the history rows (`HistoryRow`, newest first), the open duel's history entry and its name. A queued intent or ask asks egui for one more pass, never a timer.

**The card,** top to bottom on `surface.card`; the rows of controls never move (the REAPER `duel` scenario clicks them by position, and `reaper_points_hit_their_duel_controls` pins the points):

| Part | What |
| --- | --- |
| Title | **Duel** and **×** (closes the card; the duel stays open) |
| Share row | **Share result** (the shell makes the scorecard and the answer code on its worker, the salt from OS randomness, and keeps them in the history before they reach the card), **Copy message**, **Copy answer** (egui's `copy_text`, inside the click and nowhere else) |
| The paste box | `size.duel.paste_height` (72) tall, "Paste your friend's whole message here (Ctrl+V)"; **Paste** at its right (`size.duel.paste_button`, 52, kept for it) |
| Their row | **Read** (paste-anything on the box: every challenge, scorecard and answer code in a whole chat message, mangled or not), **Verify**, **Use theirs**, **▶ Theirs** / **■ Stop** |
| Play row | **Play** (a Recreate round on the duel's challenge, through the bar's code start) and **Close duel** |
| What was said | the shell's and the session's refusals in the bad-score ink with ✗; "Reading the clipboard… If nothing arrives, click the box and press Ctrl+V." while a Paste click waits |
| **You** | your result ("Passed, 3 submits: 93.4 % sound in 2:41 (reported)"), why it cannot be shared yet, the share message, "Scorecard 51 symbols; answer code 68 symbols: send it once your friend has played." and, **over 64 symbols, "Your answer code is longer than 64 symbols: an enth from before duels calls it "bad length". Your friend needs to update enth."** |
| **Your friend** | their name (optional, "kept on this computer"; at most 40 characters; sent to the shell when the field is left, never in a code); what the last Read found; "Duel on <code>"; **the two results side by side**; their scorecard **as reported**; the sealed answer; the check **checked on your computer**, with both engines or scorer sets when they differ, the commitment, your own patch re-scored on the same check, their time "reported by their app; enth can't check times"; "Their patch is loaded: Undo takes it back." |
| **History** | the newest `history::SHOWN` (8) duels kept on this computer, newest first: "2026-10-24 · 1080-1000-0001-AB · you 93.4 % · them 92.9 % checked here, as reported · from Sam" (their sound **reported** until a check ran), each with **Open** ("Open now" on the open duel); then "N older duels are kept in the history file." |
| About | "Duel codes are for friends. A code proves what a patch scores, not who made it or how long it took. enth's own tools can solve any challenge.", said once |

**Side by side** (`verify::sides`): a grid of three columns (the row's name, **You**, and **Them** or the name you typed), at least `size.duel.side_column` (72) each: sound, passed, submits (up to the compared one), time, assists. Your sound is your round's until a check re-scores it beside theirs; theirs is their scorecard's until the check. **A score says on the cell where it comes from** ("100.0 %, checked", "93.4 %, reported"); times and assists are reported on both sides, which the line under the grid says ("Checked: scored on this computer. Times and assists are reported by each app; enth can't check them."). Each cell's accessible name says whose and what ("Their sound: 93.4 %, checked on your computer", "Your time: 2:41, reported").

**The clipboard.** Written only by **Copy message** and **Copy answer**, inside the click. **Read only on an explicit Paste:** the platform's own (Ctrl+V, ⌘V) into the focused box, which the integration turns into text, or the card's **Paste**, whose click (and no other frame) sends egui's `ViewportCommand::RequestPaste`; the `Event::Paste` that answers it replaces the box's text and is read at once (a box with the keyboard focus takes a paste itself, so it is never inserted twice). egui-winit (the dev window) answers `RequestPaste`, and so does **egui-baseview in the plugin since fork patch 13 (lane FK4)**: it reads the clipboard once per request and hands the next frame one `Event::Paste`. An empty clipboard answers nothing, and the note under the box says to press Ctrl+V in the box instead. The REAPER `duel` scenario pastes the friend's message with Ctrl+V and their answer with **Paste**, through the X clipboard.

**The sealed answer.** Their answer code stays sealed until you have a scored submit or have given up (the session's guard): nothing of it shows, and Verify, Use theirs and ▶ Theirs stay off ("Their answer opens once you have submitted or given up"). A live round with nothing submitted keeps it sealed. **Use theirs** loads their checked patch as **one undo step** through the session's preset load (no host writes), refused while a round is live ("end your round first"); the header's **Undo** gives your patch back.

**The history** is the plugin's file (`<Documents>/enth/Duels/duels.json`, `ENTH_DUELS_DIR`; [duels.md](duels.md#the-duel-history)): the card only lists the rows the shell hands it and asks for **Open**. The shell restores the duel (your result, its salt and codes, so **Copy answer** gives the same code as before, their codes) and checks it again if it was checked; a duel that opens on a code you played before (their message pasted the next day) resumes by itself.

**Repaint.** The card asks for no frames of its own: nothing animates, the shell's posts wake the editor, and a Paste click waits without a timer. Idle, it asks for `Duration::MAX` with a duel checked, its history listed, and a Paste click waiting (`an_idle_duel_card_asks_for_no_frames`).

**Accessibility labels** (kittest drives the card by them): "Open duel card", "Close duel card", "Share result", "Copy message", "Copy answer", "Paste box", "Paste from clipboard", "Read pasted codes", "Verify their answer", "Use their patch", "Audition their patch", "Stop audition", "Play this challenge", "Close duel", "Friend's name", "Open duel <id>"; the grid's "Column: You", "Column: <name>", "<Your|Their> <sound|passed|submits|time|assists>: <value>[, <where it comes from>]"; every line by its text.

| Token (`theme/sizes/duel.rs`) | Value | For |
| --- | --- | --- |
| `size.duel.pane` | 340 | the card's column (lane SKD) |
| `size.duel.paste_height` | 72 | the paste box (lane SKD) |
| `size.duel.opener` | 64 | **Duel** in the overview's corner (lane SKD) |
| `size.duel.paste_button` | 52 | the room kept at the paste box's right for **Paste** |
| `size.duel.side_column` | 72 | the narrowest column of the side-by-side grid |

Glyphs (existing): `CLOSE` ×, `PLAY` ▶, `STOP` ■, `BAD` ✗.

**Tests.** `crates/enth-ui/tests/duel.rs`, over a real `Session`, the test playing the game worker and the duel worker with the real `enth-challenge` functions, by label: the card opens and closes; **copy** (the clipboard written only inside a Copy click); **no clipboard read without Paste** (hovering, typing, every other click and many frames send no `RequestPaste`; one Paste click sends one; its answer is read; a paste into the focused box goes in once); **a whole chat message** pasted, mangled as a phone does it, and read; **the sealed answer** opening after a give-up and after a submit (not while a round runs with nothing submitted); **verify** ("as reported", the commitment matched) and **side by side** by the cells' names; **a load as one undo step** that one Undo takes back; the history rows and **Open**; the name sent when the field is left; the over-64-symbols note; **no idle frames**; the REAPER points. Unit tests: `state.rs`, `history.rs` (dates from day numbers, a row's wording). The plugin's side is in `enth-plugin`'s `duel/history.rs` and `tests_duel.rs` (`a_duel_survives_closing_the_plugin`).

**Left for later:**

- The history has no "forget this duel" control; the file is the user's to edit or delete.
- An answer code over 64 symbols reads "bad length" on an enth from before duels: a code-format question for the R5a release step ([duels.md](duels.md#the-card-and-the-history-lane-dui)), not the card's.

## The Ear view (lane EUI)

**Ear training in a right column: a workout that ends, each round type, the replay with the answer, thresholds per skill and a calendar of practised days.** Lane EUI replaced lane SKE's minimal panel (F2e) with the column in `editor/ear/` (feature `ear`, which the plugin's `ear` feature turns on; off by default until lane INT4 decides). The design is [ear.md](ear.md#the-ear-view-as-built-lane-eui); the shell's side is [plugin.md](plugin.md#ear-games-lane-ske-r4).

**Where.** The header's **Ear** (left of Create, drawn only when a shell says the games are available) toggles a column at the window's right edge (`size.ear.pane`, 340 px, under the layout's top row), as the Create panel's: the layout places everything else beside it, so a parameter game keeps its card in view. **The Ear and Create columns are exclusive**: the one that opens closes the other. A game goes on while the column is closed.

**The seam** is Create's and Learn's, with one call more:

| Call | When | What |
| --- | --- | --- |
| `Editor::set_ear(view, ShellEar)` | before the frame | the session's ear run (`EarEdit::ear()`), and what the shell offers: the games (`EarGame`: id, generator, title, levels, items, the skills it can drill, its ladder's unit, whether its rounds are Match-it rounds, whether it is opt-in and its note), the per-user progress as last read (`Arc<Progress>`), today's day, what the shell refused, a Match-it round's state, and the confusable skill pairs for the composer |
| `Intent::Ear(EarIntent)` | while it draws | `Toggle`, `Tab`, `Back` take effect at once; `Workout`, `OneMore`, `Start(game)`, `Answer(option)`, `Value(bits)`, `Next`, `Play(clip)`, `Stop`, `Close` wait for the frame's end |
| `Editor::apply_ear(session, now_ms, seed)` | after the frame | the queued intents, on the session's `EarEdit` and the drill |
| `Editor::take_ear_records()` | after `apply_ear` | what the shell writes to the progress file: `EarRecord::Drill(summary)` (`Progress::observe_drill`), `WorkoutDone` (`Progress::finish_workout`), and `Match { spec, index }` / `MatchEnd` for a Match-it round |

**The drill player's loop runs in the view's state** (`ear/state.rs`), on `enth-learn`'s pure types, so kittest plays the loop the plugin plays and the shell only does the I/O:

- **A workout** is `workout::compose` over the progress and the day the shell handed over: up to three games, each a `Drill`. **One more** is `workout::one_more`. **A game picked by hand** is one drill that starts where its staircase ended (`drill::start_level`).
- **An item is a one-question run of the session** (`Item::plan`, the one mapping): the 3-down/1-up staircase names the level, `ear_start` asks for the question, the session judges the answer and the drill takes it (`Drill::answer`); **Next** asks the next item. So the session's run always has one question, and "Question 3 of 16" is the drill's count.
- **A drill that ends, or is closed with answers**, leaves its `Summary` for the shell; a game that stayed on one skill records its threshold in the game's unit (`Summary::measuring`), in levels when the game has none. **A workout played to its end** leaves `WorkoutDone`, and the home page then says "Done for today". A workout closed half-way keeps its answers and is not done.
- **The editor plays no audio, holds no key and touches no file.** The key reaches the read model only with the answer; the staircase's run counter stays in `enth-learn` (no streak is shown anywhere).

**The column**, top to bottom, with the controls in rows that do not move:

1. **Ear** and **×**; the pages **Practice** and **Progress**.
2. **Home:** "Today's workout: 2 games, 36 questions (Spot the change, Interval stacks)" and **Start workout**, with the warm-up's line after a break; or "Done for today" and **One more**; then one button per game, the opt-in ones last under "Optional, never in a workout", each with its note (note naming's honest copy).
3. **A game:** "Question 3 of 16, level 2" and **Close game**; the game's title and its place in the workout; the round; **Next** (**Finish** after the last), in its row from the start and enabled by the answer; then the replay.
4. **The end:** "Done for today" after a workout, "Done: 29 of 36 right", a line per game ("Spot the change: 12 of 16 right, level 2 to 3"; with the session's threshold in the game's unit when its ladder has one and the staircase turned often enough: "…, threshold about 2.0 semitones"), **Back to games** and **One more**.

**Round types** (`ear/rounds.rs`), read off the question's shape, so a new game needs no code here:

| Round | The question | Drawn as | Labels kittest uses |
| --- | --- | --- | --- |
| Label choice (interval, chord, band, which knob moved) | clips, and options that are labels | the clips in a row, **■ Stop**, one button per label | "Play A", "Play B", "Play clip", "Stop playing", "Answer <label>" |
| Clip choice, A/B, odd one out (Ear check) | options that are the clips themselves | one row per clip: **▶ 1** and **Pick 1** | "Play 1", "Answer 1" |
| Slider estimate | a slider (`EarQuestion::value`: a name, a unit, a range, logarithmic for Hz and ms) | the clips, the slider, **Submit estimate** | "Your estimate of <name>", "Submit estimate" |
| Match it (Dial it in) | no session question: a constrained Recreate round the shell starts on `EarRecord::Match` and reports through `ShellEar::matched` | what to turn and, once submitted, how close it came; **the Recreate UI is reused unchanged** | "Next question" |
| Tap back | lane TAP's | — | — |

**The replay with the answer** (`ear/replay.rs`). Once a question is answered: the answer in words about the sound ("✓ It was Cutoff", or "~ It was Cutoff": a near mark, never a cross; a slider's value in its unit beside the estimate), the generator's words about the sound ("Cutoff went down 16 semitones, from 2kHz to 794Hz"; "A perfect octave: 12 semitones, F#4 and F#5 together"), the question's own clips still enabled in their row, and the replay-only clips (`EarExample::replay`: "Resonance instead", what another option would have sounded like) in a row labelled **Replay**. Nothing plays by itself.

**Progress** (`ear/progress.rs`), from the progress file's `drills` field: **thresholds per skill** in the unit they were measured in, the latest beside the first ("Filter Cutoff: 2.4 semitones, from 4.0"); **each game's level** with the highest reached; **the practised days**, a grid of the 30 days ending today in weeks from Monday with a count ("Practised on 12 of the last 30 days"). The calendar is cumulative: a practised day stays, and nothing counts a gap. **After a break** (more than a week since the game was played) a game starts one level below where its staircase ended, and the view says only "Warm-up: the first questions are one level easier."

**Wording rules kept:** no streak, no leaderboard, no currency, no loss message, no "you missed N days"; a wrong answer is the near mark with the right answer, and feedback names the sound, never the person.

**Tokens** (`theme/sizes/ear.rs`): `size.ear.pane` 340 (the column), `size.ear.slider` 200 (a slider estimate's slider), `size.ear.day` 14 (a calendar cell).

**Measured (kittest, `crates/enth-ui/tests/ear.rs`):**

- **Overflow at 1200 × 800:** the column's content fits without scrolling in every state the test visits (home with a workout, the Progress page, a label question open, playing, answered, the end, an odd one out, a clip choice, a slider estimate, Match it): `Editor::report()` lists no `ear` entry in any. The header's known overlap stays: at 1200 px with Recreate, Learn, Create and Ear all showing, Ear's left third lies under the presets' **Save** (lane SKE's finding, pinned by the same test; without `create` nothing overlaps).
- **0 idle frames** in each of those states: the column asks for no repaint once input stops. A question that arrives wakes the editor through the shell's post, as a Create rung does.

**Not built here:** the tap pad (lane TAP). Lane EUF closed the rest ([ear.md](ear.md#the-ear-views-open-items-as-built-lane-euf)): the plugin runs Dial it in's Recreate round, hands the ladders that have a physical unit, lists the opt-in note naming with its copy and fills the confusable pairs; a generator asks a slider question (Frequency finder's level 11). `tests/ear.rs` drives each by label: `frequency_finders_slider_level_is_a_slider_round`, `the_replay_says_what_the_sound_was_in_physical_units`, `note_naming_is_listed_opt_in_with_its_copy_and_never_in_a_workout`, `confusable_skills_from_the_shell_are_met_alone_first`, `the_end_page_says_the_threshold_in_the_games_unit`.

## The MIDI menu (lane PLG)

The instance's MIDI settings, which lanes PB and MPE saved in the `enth` field's `midi` object with no control: a **MIDI** button at the left end of the header's right-hand row (drawn last, so no other button moves and the REAPER click points hold), shown only when the shell calls `Editor::set_midi_settings(true)` (the plugin's `Glue::new` does; kittest and snapshot editors keep their header) and hidden in Recreate mode, where the challenge bar takes the free span. Its menu: **Bend range**, whole semitones 0 to 96 (0 ignores pitch bend; the hover text says that under MPE the members bend ±48 and the master ±2 unless RPN 0 says otherwise); **MPE**, Off, Lower or Upper; **Member channels**, 1 to 15, for the zone that is on (a zone starts with 15 and a switch of zones keeps the count; a state with both zones shows "Both zones: lower N, upper M" and picking one replaces them); Close. A change is `Intent::BendRange(u8)` or `Intent::Mpe(MpeZones)`, applied after the frame through `SessionEdit::set_bend_range` / `set_mpe`, which store it in the instance state and push `ShellRequest::InstanceEdited` so the shell marks the host project dirty. Not an undo step: no instance setting is (the monitor bypass has no editor control at all; of the editor preferences, only lane UIA's "Experimental modules" switch has one, [above](#starters-and-experimental-modules-lane-uia)).

**A preset sets the bend range it proposes** (lane BND, [ADR-0009](adr/0009-route-via-bend-range-fx-slots.md) B): loading a patch that carries `bend_range` from the browser (the `bent-bass` starter proposes 12) gives the instance that range, and the menu shows it from the next frame; undoing the load leaves it (the menu sets it back). A project that opens keeps the range it saved. No editor code changed for it: the session adopts the range ([session.md](session.md#the-bend-range-a-preset-proposes-lane-bnd)) and the menu reads the instance.

## Tokens (`theme/sizes/editor.rs`, `modulation.rs`, `output.rs`, `add_module.rs`, `dense.rs`, `bodies.rs`)

| Token | Value | For |
| --- | --- | --- |
| `size.editor.band_height` | 224 | a band of lane cards (layout 1's modulators): one envelope card, the tallest P1 modulator |
| `size.editor.header_knob` | 112 | an inline knob in the header (dial, label, "−12.0 dB") |
| `size.editor.entry_width` | 120 | the "Type value…" field; also the menu's minimum width |
| `size.editor.entry_hint_width` | 240 | where the field's error hint wraps |
| `size.modulation.depth_handle` | 3 | radius of a knob's depth handle (ED2) |
| `size.modulation.depth_reach` | 6 | its grab radius, and the wash behind it while hovered or dragged |
| `size.modulation.route_min_width` | 176 | the narrowest column of the route list ("Env 2 → Filter 1 Cutoff +40") |
| `size.modulation.route_source_width` | 40 | the source name at the start of a route-list row |
| `size.output.width` | 208 | the output region in a layout (layout 1: right of the header) |
| `size.output.meter_width` | 4 | one channel's meter bar |
| `size.output.meter_floor_db` | −60 | the bottom of the meters and the spectrum |
| `size.output.meter_fall_db_per_s` | 24 | how fast a meter falls back after a peak |
| `size.output.scope_samples` | 1,024 | the samples the scope draws and the spectrum analyses (21 ms at 48 kHz; a power of two) |
| `size.add_module.menu_width` | 20 | a card's "…" menu button at the right end of its title row (lane AM) |
| `size.add_module.slot_height` | 32 | the dashed "+ Add" slot under a strip or lane region's cards |
| `size.add_module.slot_width` | 40 | the dashed "+ Add" slot after a band's cards |
| `size.add_module.dash`, `dash_gap` | 4, 4 | the slot outline's dashes and the space between them |
| `size.window.min` | 1200 × 800 | the smallest logical window (lane AM raised it from 1000 × 680; [above](#the-minimum-window)) |
| `size.dense.knob_diameter` | 28 | a dense card's knob (layout 1: `size.knob.diameter`, 36); lane EDS |
| `size.dense.cell_width` | 48 | a dense knob cell (layout 1: 56) |
| `size.dense.header_height` | 20 | a dense card's title row (layout 1: 24) |
| `size.dense.strip_height` | 84 | a dense generator strip with one row of cells (layout 1: 96) |
| `size.dense.display_width`, `display_height` | 96, 28 | the display in a dense strip, in a dense lane card (layout 1: 128, 40) |
| `size.dense.band_height` | 224 | the dense layout's modulator band |
| `size.dense.macro_height` | 44 | the dense layout's macro bar (layout 1: 56) |
| `size.dense.control_height` | 20 | a dense segmented control or button (layout 1: 24) |
| `size.bodies.bars_height`, `dense_bars_height` | 72, 56 | a harmonic bar graph (A, B, the result); lane UIB |
| `size.bodies.bars_min_width` | 168 | the narrowest bar graph; narrower, the three wrap |
| `size.bodies.bar_gap` | 2 | between two bars |
| `size.bodies.off_band` | 4 | the band at a graph's bottom where a press or a paint means off |
| `size.bodies.row_height`, `dense_row_height` | 18, 16 | a row of the partial table |
| `size.bodies.index_width` | 16 | the table's row-number column |
| `size.bodies.column_width`, `dense_column_width` | 62, 58 | a value column ("−15.6 dB" with a tight gap each side) |
| `size.bodies.plot_height`, `dense_plot_height` | 56, 40 | the partial plot |
| `size.bodies.plot_width` | 160 | the plot beside the table in a strip |
| `size.bodies.wave_height`, `dense_wave_height` | 72, 56 | (lane UIC) the sound of an `attack` or `grain`, three marker lanes |
| `size.bodies.marker_grab` | 10 | the width a marker is grabbed by, centred on its line |
| `size.bodies.marker_flag` | 4 | a marker's flag in its lane |

The depth arcs and the wire use the existing strokes and the modulation accent (`accent.modulation`, `accent.modulation_wash`); the editor asks for live frames at `motion.scope_hz` (lane AM). The "+ Add" slot is a `stroke.thin` outline in `line.grid` (`text.label` while hovered), no fill; its glyphs are `glyph::ADD` and `glyph::MENU`.

## The dev window

`examples/dev_window.rs`, feature `dev-window` (eframe on glow, X11): the real editor over a real `Session` activated at 48 kHz, the engine rendering 256-frame blocks at real-time pace on its own thread into buffers nobody hears, so plans swap and the return ring drains as in a host. **It opens a window: Xvfb, or the owner's display with work saved; never an agent on the real display** (AGENTS.md).

```sh
xvfb-run -a -s "-screen 0 1920x1080x24" \
  cargo run -p enth-ui --example dev_window --features dev-window -- --patch content/templates/pad_2osc.patch.json
```

Options: `--patch FILE`, `--layout NAME|FILE` (or `ENTH_LAYOUT`), `--theme FILE` (or `ENTH_THEME`), `--frames N` (quit after N frames and print the frame report, including the repaint the last frame asked for: a smoke test), `--dump-layout NAME` (a variant's starting point), `--dump-theme`. Keys: F2, F5, and F3 (ED2) to hold or release an audition note (middle C) so the rings, tiles, scope and meters move. The engine thread turns the tap's wake flag into a repaint, as the plugin's `process()` does.

## Frame cost

`examples/frame_bench.rs`: the editor's egui pass and tessellation, headless, release build, callgrind, (I(250 frames) − I(50 frames)) / 200 (research 02's method):

| Case | ED1 | ED2 |
| --- | --- | --- |
| P1 default, idle (pointer moving over the header, nothing changes) | 6.55 M | 6.59 M |
| P1 default, a knob drag (an edit through the session every frame) | 6.81 M | 6.88 M |
| Maximum patch, idle | 8.74 M | 8.84 M |
| P1 default, live: a held note, telemetry drawn (rings, tile levels, scope, meters) | — | 6.94 M |
| P1 default, live with the spectrum | — | 7.23 M |
| Maximum patch, live | — | 9.09 M |
| Maximum patch, live with the spectrum (the worst case) | — | 9.43 M |

The live cases (ED2) render 1,600 frames of audio before each frame through an active session; the editor's share is that case minus `engine` (the same audio, no editor: 5.91 M per frame at the P1 default, 10.43 M at the maximum patch). ED2's additions cost +0.04 M idle at the P1 default and +0.10 M at the maximum patch (depth handles, range arcs, the route list, the output region); a `ui.scope` per control for the refused-target dimming had cost 0.25–0.4 M, so only a refused control gets one. Everything stays under the proposed 10 M limit; the maximum patch with the spectrum has 6 % to spare.

**Lane AM** (R1/S1; the "…" button on every module card, the region menus, the "+ Add" slots), measured against F0r (`c5efbf2`) on the same machine and toolchain:

| Case | F0r | AM |
| --- | --- | --- |
| P1 default, idle | 6.61 M | 6.73 M |
| Maximum patch, idle | 8.83 M | 8.97 M |
| Maximum patch, live with the spectrum, minus `engine` (10.43 M) (the worst case) | 9.45 M | 9.58 M |

The worst case keeps 4.2 % of the proposed 10 M limit (5.5 % before). A first cut with `Shape::dashed_line` cost 6.98 M at the P1 default: one shape per dash.

Research 02 measured 4.55 M (idle) and 4.90 M (animating) for a generated editor without the macro bar, matrix or overview, and expected 7–8 M for the real one; the spike panel was 6.69 M and 7.64 M. The top costs are epaint's tessellator (stroke and fill, 12 %), `memcpy` (12 %) and glyph hinting (4 %). The proposed gungraun case keeps a hard limit of 10 M per animating frame.

## Tests

| What | Where |
| --- | --- |
| Interaction through a real `Session`, by accessibility label (no renderer): a knob drag is one undo step and the header's Undo and Redo take it back and forth; "Automate" assigns slot 1 and a drag is then one host gesture; "Stop automating"; "Type value…" with units, a note name and the U+2212 minus; a bad value keeps the field with its hint and Escape cancels; "Reset to default"; a macro drag is one gesture and one host gesture; the master knob in the header and voice settings in the effects lane; a disabled module stays editable; envelope handles and knobs stay in sync; the status line's text; ids across two layouts; a drag across a layout switch; no scrolling at 1200 × 800 for the P1 default; the maximum patch scrolls inside its regions; a refused layout keeps the current one | `crates/enth-ui/tests/editor.rs` |
| Layout geometry; the reserved regions with and without their features | `crates/enth-ui/tests/layout.rs` |
| Every built-in parses, checks and round-trips; refusals name the problem; the no-op overlay changes nothing and a lesson overlay dims, hides and scores; undo step names | unit tests in `layout.rs`, `overlay.rs`, `describe.rs` |
| Whole-editor snapshots, layout 1 at the P1 default and the maximum patch | `crates/enth-ui/tests/editor_snapshots.rs` |
| (ED2) Through a real `Session`: dropping a source on a knob makes one route at 25 % and one undo step, and the target's status reading says so; a voice source on a global target and a non-modulatable parameter are refused with the reason on the status line; the drop check against the patch's own rules; the depth handle sets the newest route's depth as one undo step with depth events only (the epoch does not move); "Remove … modulation"; the route list fits the P1 default at 1200 × 800 with all eight routes editable; the grid comes back where it fits | `crates/enth-ui/tests/modulation.rs` |
| (ED2) Repaint gating with exact delays through a real session and engine: 0 frames idle and a wake-up on new data; exactly 1/60 s while visible data changes (1/30 s until lane AM); a closed editor; a stalled engine; visibility of a scrolled-out widget | `crates/enth-ui/tests/repaint.rs` |
| (AM) Through a real `Session`, by accessibility label: every module kind added from the header and removed from its card's menu, each one op and one undo step, with Undo and Redo; a removal takes its routes and automation slot, says so on the status line, and undo puts them back in place; a right-click on empty region space opens that region's Add menu (and not over a card); the "+ Add" slot only where there is room, nothing scrolling, and adding there; Duplicate, Move up, Rename… and an empty rename, the amp envelope's refused Remove and Make amp envelope; Add after; a full section's items disabled; an add on an active session is one plan, its undo another; the minimum window keeps every region and every tile's handle | `crates/enth-ui/tests/add_module.rs` |
| (ED2) Live snapshots from synthetic telemetry: range and live arcs, the depth handle, tile levels, the output region as scope and spectrum | `crates/enth-ui/tests/live_snapshots.rs` (`region_live.png`, `region_live_spectrum.png`) |
| (ED2) The tap's quiet rule: an editor opened in silence sees the plan sent while it was closed; a global LFO keeps publishing; a macro or value moved in silence publishes until it settles | `crates/enth-engine/tests/tap.rs` |
| The plugin's glue: gestures, "More", the layout choice (`ENTH_LAYOUT`, the saved name, a refused file), a headless drag through the session | `crates/enth-plugin/src/editor.rs` |
| (PBU) The preset browser through a real `Session`: browse hides the body and Escape and × close; a click loads one undo step with no host writes and one `PatchEdited`, Undo and Redo take it back and again; a double-click loads and closes; the search with words, `#tag` and `by:`; tabs; favorites saved by the store; ◀ ▶ step and wrap and follow the search; the edited mark; the Save dialog's tags, its confirm before replacing and its refusals with hints; ▶ held loads and sounds through an active engine until release; audition without an engine says why; the crash notice never blocks and is offered once; the REAPER scenario's click points | `crates/enth-ui/tests/browser.rs` |
| (PBU) Snapshots: the header with an edited preset, the browse panel and the Save dialog at 1200 × 800 | `crates/enth-ui/tests/browser_snapshots.rs` (`browser_header.png`, `browser_panel.png`, `browser_save.png`) |
| (PBU) The plugin's browser over a folder store (a load, its undo step, no host writes, a save with a confirm, exactly `to_json()`), the crash folder offered once | `crates/enth-plugin/src/editor.rs` |
| (UIL) No card is cut beside a column: the Create panel, the duel card, the Ear panel, the lesson pane and the lesson pane with Create, each opened by label over a real `Session`, over the P1 default and the maximum patch at 1200 × 800 and 1920 × 1080: nothing on the x axis of a card region's overflow, every named control inside its region's width, the y figures pinned, a layout of the shell's own kept ([above](#beside-a-column-no-card-is-cut-sideways-lane-uil)); three snapshots. Needs `--features create,learn,ear,duel` | `crates/enth-ui/tests/columns.rs` (`editor_beside_create_p1.png`, `editor_beside_duel_p1.png`, `editor_learn_p1.png`) |
| (SK3M) The lesson pane and the Create panel together over a real `Session`, by label, at 1200 × 800: neither, Learn only, both and Create only, where each pane goes (the Create column under the header row, the lesson pane left of it, nothing else in the column) and the overflow report for Init and the P1 default; a file dropped beside the lesson pane goes to Create; the snapshot of both open | `crates/enth-ui/tests/learn_create.rs` (`learn_create_open.png`) |
| (PUI) The Create view over a real `Session`, by label, the test playing the shell: the flow from a drop (the intake's findings, K = 8 tiles through the rungs, select, ▶ candidate and start, the A/B against the upload, Use this as one undo step, the header's Undo), the flow from the folder browser (a short clip kept whole), cancel and a failure, the overflow report at 1200 × 800, no idle frames; snapshots | `crates/enth-ui/tests/create_view.rs` (`create_empty.png`, `create_browser.png`, `create_running.png`, `create_done.png`) |
| (EDS) S2a patches loaded from files (the growl reference, report 04's reese and wobble) through a real `Session`, by label: nothing scrolls at 1200 × 800 in the dense layout and layout 1 scrolls three regions for the growl reference; a P1 patch is drawn by layout 1 whatever the policy, to the pixel; a layout asked for by name is never replaced; every basic and intermediate control is on screen; every label, enum item and value fits the 48 px cell and every segmented row fits its card; the audio-route drag (one route at 100 %, one undo step, undo and redo, AM too, refusals with their reasons, self-drive and loops, no handle on a P1 patch); two snapshots | `crates/enth-ui/tests/s2a_density.rs` (`editor_dense_g2.png`, `editor_audio_drag.png`) |
| (EDS) The dense editor for the growl reference asks for a frame every 1/60 s while a note runs and for none when nothing is new | `crates/enth-ui/tests/repaint.rs` |
| (EDS) The plugin draws S2a patches densely at an open with no `ENTH_LAYOUT`, and layout 1 when a layout was asked for and for a P1 patch; the dense tokens, the density field and the old-file reads | `crates/enth-plugin/src/editor.rs`, unit tests in `theme/sizes/dense.rs` and `layout.rs` |
| (SKS) A `wt` and an audio route through a real `Session`, by label ([above](#the-wt-card-and-audio-routes-lane-sks-f2m)): the basic controls and "More", the minimum window's overflow report, `wt` out of the Add menu, one undo step per edit, the route's texts, no depth handle and a refused drop, depth as depth events, removal with undo; four snapshots | `crates/enth-ui/tests/wt.rs` (`card_wt.png`, `card_wt_more.png`, `editor_wt_fm.png`, `editor_wt_p1.png`) |
| (EUI) The Ear view over a real `Session`, by label, the test playing the worker and the progress file ([above](#the-ear-view-lane-eui)): each round type (label choice, odd one out, clip choice, slider estimate, Match it), the replay opening with the answer, a workout to "Done for today" with its records and **One more**, a game closed half-way, thresholds, levels and the calendar on the Progress page, the warm-up after a break, a threshold in the game's unit, the overflow report at 1200 × 800 and 0 idle frames in every state, the exclusive columns, the REAPER scenario's click points | `crates/enth-ui/tests/ear.rs` |
| (PLG) The MIDI menu over a real `Session`, by label, at 1200 × 800: off until the shell turns it on; no overlap with any other header control (with Recreate and, under `learn`, Learn showing); the bend range, the zones and the member count reach the instance state, each change with `InstanceEdited`, none an undo step | `crates/enth-ui/tests/midi.rs` |
| (UIB) The card bodies on patches the test builds (`fixture`): snapshots of each body in layout 1's theme and the dense one, and with "More" open; a stroke over a `pad`'s bars paints every bar it crosses on a line, through a real `Session`, as one undo step; a click and "Type value…" on a bar; a `pad` stroke held until the release and shown meanwhile, a `spectrum` stroke live; a locked bar is not painted, a hidden one not drawn, a dimmed one editable; every parameter drawn once with its id; the status line over a bar; a cell's drag as one undo step; a double-click and the menu type a value; the rows shown before and after "More", "off" and "hold"; a locked cell takes no drag; every parameter of every body in every starter (read from disk) drawn once; every cell value and caption fits in both densities; no body kind in a generated patch or a lesson, nor in an Add menu with the "Experimental modules" switch off, and only in the "Experimental" submenu with it on (reconciled with lane UIA); an `attack` without a sound says so | `crates/enth-ui/tests/bodies.rs` (13 `body_*.png`, `card_attack_no_sound.png`) |
| (UIB) Frame time painting a `pad`'s and a `spectrum`'s bars through a real session and engine (printed; the plans sent and the one undo step asserted) | `crates/enth-ui/tests/body_frames.rs` |
| (PLG) Every module card and every parameter of the seven starters can be scrolled into view with the wheel over its region, in the dense layout the plugin draws for S2a kinds and in layout 1, with each card's More opened by a click | `crates/enth-ui/tests/starters.rs` |
| (UIA) The "Experimental modules" switch over a real `Session`, by label: off by default with no hidden kind offered; on and off from the header's menu, saved in the instance, `InstanceEdited`, no undo step, the old bytes when off again; every hidden kind added from the submenu, moved, removed, each one op and one undo step with Undo and Redo; a region's slot offers its own sections' hidden kinds; a full effects section (`MAX_FX` effects) disables them and says how to make room; every starter's cards whatever the switch (the same tree); an `attack` and a `grain` added from the submenu: the item says it starts with no sound stored, the card shows UIB's "No sound stored" and its help names `enth asset add`; two snapshots | `crates/enth-ui/tests/experimental.rs` (`experimental_menu_off.png`, `experimental_menu_on.png`) |
| (UIA) Recreate and lessons ignore the switch: the Add menu's whole accessibility tree, the dealt patch, the round, its code, score and log, switch on against off | `crates/enth-ui/tests/recreate.rs`, `learn_panel.rs` |
| (UIA) The starters in the browser: the Starters tab with each starter's macros and its README line (every starter on disk has a row in the README's table), search by name and by a macro's name, a load is one undo step with no host writes and `ShowPatch`, a restricted browser lists and loads none; the tab's snapshot (fixture starters, so the real files can change) | `crates/enth-ui/tests/browser.rs`, `browser_snapshots.rs` (`browser_starters.png`) |

## For the next lanes

**After UIB (card bodies).**

- `vocal`'s vowel pad, a waveform and drop zone for `attack` and `grain`, "fill from a sound" (a file dropped on a card), and `string`'s pick-position drawing are bodies to add the way above. A drop zone needs the card to take a file drop (egui's `dropped_files` over the card's rect) and an intent that stores an asset (an `Op` for `patch.assets`, as `enth asset add` does); "fill from a sound" needs an analysis call off the editor's thread (`enth-analysis`), its result applied as one list edit (`spectra::set_ops`, `partial_lists::set_ops`).
- The held edits make a `pad` stroke smooth, but its release still builds the table on the editor's thread (130 ms in the debug run). Compiling plans off the editor's thread (in the session) would remove that last frame and let the stroke sound as it goes.
- A ratio shows three significant digits ("2.76" for 2.756, 3 cents off), as every value does; "Type value…" pre-fills that text, so Enter on it unchanged moves the ratio. The partial table may want four digits for ratios.

**After EDS (the dense layout and the audio drag).**

- Four of report 04's sketches (s04, s05, s08, s09) do not fit the dense layout (table above). A focus region (a `Region` variant that draws one card large and the others as title rows, chosen by a click on a header) would take them, and could take "More" too; the dense layout is the base it would sit on.
- The S2a kinds draw no picture (`has_picture`): a `dist` transfer curve, a `ladder` response, an MSEG shape (a card's display slot is dropped for them now), an EQ curve and an OTT band view are display work, not layout work.
- A wavetable that takes audio shows its source in the overview and the route list only; a small "← Osc 1" on the input's cell would say it where the drop happened.
- The audio depth is 100 % at a drop; a depth handle for audio inputs needs a place on the knob that means "share of the source", which a ring does not have.
- The frame cost of the dense layout is not in `frame_bench` yet (its cases are layout 1), and the leak gate opens the Init patch, which layout 1 draws.
- While the lesson pane shows, the built-in `learn` layout places the editor (as for any patch), so an S2a patch opened under a lesson is drawn with normal-size cards and scrolls; the Create and duel columns take their width from whichever layout is drawing (`beside`), dense included, which this lane did not test with an S2a patch.

**ED2 (modulation and feedback)** is done (above). Left for later lanes:

- The depth handle edits a knob's newest route only; older routes are edited in the overview (grid or list). A per-source focus (hover a tile, see that source's handle on every knob it drives) would make multi-route knobs direct; nothing in the data model stops it.
- Macros are sources the patch allows but the overview has no tiles for them, so they cannot be dragged yet (routes from macros show and edit like any other).
- Velocity and key are not in the tap, so their tiles show no level; a per-note value in the tap (an engine change) would add them.
- A value scrolled out of view still wakes the editor through the tap, at up to 30 Hz (the engine does not know what is visible).
- The route list fits eight routes at 1200 × 800; a ninth scrolls it. A layout that gives the overview more height gets the grid back automatically.

**After AM (adding and removing modules).** Left for later lanes:

- The header's right end is, right to left: the inline knobs, Redo, Undo, "+ Add". PBU's ◀ name ▶ / Browse / Save and RUI's challenge bar take the rest of the row (their hooks draw on the whole header `Ui`).
- A preset load is one `Entry::load` step (lane PBC); `describe::entry` names it "Load <name>" (lane PBU). Add and remove steps read "add osc3", "remove filter1" there (the ids), which a later polish can turn into titles.
- Reordering is the menu's Move up and down; a header drag (`CardOutput::header`, "Move <title>") still does nothing. Duplicate copies no routes; there is no kind replacement (report 03: deferred).
- The "+ Add" slot appears only where a region has room; in layout 1 the sources and the effects lane rarely do, so the header's "+ Add" and the cards' menus are the dependable ways in. A variant with spare room shows slots by itself.

**LV (a layout variant).** A variant is one JSON file and two snapshots:

1. `cargo run -p enth-ui --example dev_window --features dev-window -- --dump-layout lanes > my.json` (under Xvfb) gives a start; edit it and try it with `--layout my.json` and F5, or in REAPER with `ENTH_LAYOUT=/path/my.json`.
2. Save it as `crates/enth-ui/src/editor/layout/<name>.json` and add one line to `layout::BUILTIN` (`("<name>", include_str!("layout/<name>.json"))`); the unit test checks that every built-in parses, passes the rules and round-trips.
3. Add its two snapshots beside `tests/editor_snapshots.rs`'s (`editor_<name>_p1`, `editor_<name>_max`, through the same `snapshot` helper with `Editor::with_layout`), and run `tests/editor.rs`'s overflow check against it if it promises no scrolling.
4. Sizes are tokens or shares only. A region size of its own goes into `theme/sizes/editor.rs` as a token with a serde default (an additive crossing into ED1's file; say so in the report).
5. Regions and parts are fixed sets; a variant that needs a new kind of region (a compact "focus" card region) adds a `Region` variant and its drawing in `Editor::frame`. The `output` region (scope or spectrum, and meters) exists since ED2 and is optional: place it anywhere with a `size.output.width`-wide column or row, or leave it out.
