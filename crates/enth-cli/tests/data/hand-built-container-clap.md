# `hand-built-container-clap.rpp`: HAND-BUILT, not saved by REAPER

Lane FXB, 2026-12-15 (finding F3 of the second review). No project that REAPER saved with enth inside an FX
container exists in the repository, and the lane could not start REAPER. This file was built by hand from
`xtask/src/preset/roundtrip-clap.rpp` (saved by REAPER 7.82 on Linux; CRLF line endings kept), so `enth rpp` could
be tested on the layout the review describes. **Check it against a project a real REAPER 7 saves before trusting any
detail below.** The parser change it tests (`crate::rpp::instances`) relies only on the first point; `rpp apply`,
`rpp automate` and `rpp audition` refuse an instance inside a container until the rest is checked.

What was changed from the REAPER fixture:

- The track's chain is: a JS `utility/volume` (FX 0, its block copied from REAPER 7.82's song fixture,
  `tests/data/reaper-7.82-song.rpp`, with that fixture's FXID), then an FX container (FX 1) holding the enth CLAP
  instance of the original fixture (its state lines, `MULTIFXLINK`, `FLOATPOS` and `FXID` unchanged, indented two
  more spaces).
- An automation envelope on enth's macro 1 (`<PARMENV 0:825615486 … "Bright / enth"`), copied in shape from the song
  fixture's macro 1 envelope, with two points.
- An automation envelope on the container's own parameter 0 (`<PARMENV 0 0 1 1 "Volume / Container"`).

What is assumed (none of it measured):

1. **A container is a block `<CONTAINER …>` in its chain, holding its own chain**: the inner FX each with their own
   `BYPASS` line before the plugin block and `FXID`, `WAK` (and any `<PARMENV`) after it, as in a track's
   `<FXCHAIN>`; after the container's closing `>`, its own `FLOATPOS`, `FXID`, envelopes and `WAK` in the outer
   chain, as for any plugin.
2. **The opening line** `<CONTAINER Container "Container" ""` and the lines `CONTAINER_CFG 2 2 2 0`, `SHOW 0`,
   `LASTSEL 0`, `DOCKED 0` at the top of the container's block: written from memory of REAPER 7's format, not copied
   from a file. The parser reads only the tag `CONTAINER`.
3. **The envelope of an FX inside a container sits inside the container's block, after that FX's `FXID`**, like an
   envelope in a track chain. REAPER 7 may instead keep such envelopes on the container (as envelopes of container
   parameters mapped to the inner FX's): if so, the inner instance has no envelope of its own in the file, and the
   container's mapped envelopes say nothing to the fingerprint.
4. **A container's own parameter envelope** is named `0` (an index with no `:ident`) here; its real naming is not
   known. It was given index 0 on purpose: before the fix it was read as enth's macro 1 envelope.
5. Nested containers (a container inside a container) are read the same way by the parser; this fixture has none.
