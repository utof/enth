-- "enth: export patch" with a time selection (`scripts/reaper/enth_capture.lua`) on the stub REAPER, end to end: the
-- capture it writes (`enth.reaper-capture/1`) is built by the real CLI (ENTH_BIN, run through the stub's
-- `reaper.ExecProcess` as REAPER runs it), so the script and `enth perf from-reaper` must agree on the capture's
-- version and shape. A bass with no items of its own, fed by a MIDI send from a keys track, macro 1 automated in a
-- straight line. Lane HRN, 2026-12-19.

local T = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/testing.lua")
local S = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/reaper_stub.lua")
local DIR = T.env("ENTH_INSTALLED")
local BIN = T.env("ENTH_BIN")
local X = dofile(DIR .. "/enth_exchange.lua")

local PATCH = '{"schema":1,"engine":"0.4.0","meta":{"name":"Bass"},"macros":[{"name":"Edge","value":0.0}],'
  .. '"generators":[{"id":"osc1","kind":"osc","params":{"wave":"saw"}}]}'

-- REAPER's ExecProcess: "<exit code>\n<output>".
local function exec(cmd)
  local p = assert(io.popen(cmd .. " 2>&1; echo \"__exit=$?\""))
  local out = p:read("a")
  p:close()
  local code = out:match("__exit=(%d+)%s*$")
  return code .. "\n" .. out:gsub("__exit=%d+%s*$", "")
end

local function on(ppq, key, vel) return { ppq, string.char(0x90, key, vel) } end
local function off(ppq, key) return { ppq, string.char(0x80, key, 0) } end

-- 120 BPM, 960 ticks a quarter note: 1920 ticks a second.
local function project()
  local st = S.new({ exec_result = exec })
  reaper.SetExtState("enth", "cli", BIN, true)
  local keys = st:track("Keys")
  local bass = st:track("Bass")
  bass.selected = true
  local fx = st:enth(bass, { patch = PATCH })
  bass.receives[1] = { from = keys, to = bass, I_MIDIFLAGS = 0, B_MUTE = 0, I_SRCCHAN = -1, I_SENDMODE = 0,
    I_MIDI_SRCBUS = 0, I_MIDI_DSTBUS = 0 }
  st:envelope(fx, 0, { { 0.5, 0.0, 0 }, { 2.5, 1.0, 0 } })
  st.span = { 0.5, 2.5 }
  return st, keys, bass, fx
end

T.test("the capture is built by the CLI: notes from the send, a held note's lead-in, the macro's line", function()
  local st, keys, bass = project()
  st:midi_item(keys, 0.0, 3.0, {
    on(480, 45, 90),    -- A2 at 0.25 s, held into the span
    on(1440, 57, 100),  -- A3 at 0.75 s
    off(1920, 45),      -- A2 off at 1.0 s
    off(2400, 57),      -- A3 off at 1.25 s
    on(2880, 60, 64),   -- C4 at 1.5 s
    off(3840, 60),      -- C4 off at 2.0 s
  })
  st:run_action(DIR, "enth_export_patch.lua")
  local said = st:said()
  T.has(said, "enth: exported ")
  T.has(said, "enth: captured 0.500-2.500 s")
  T.lacks(said, "did not build")
  local base = X.exchange_dir() .. "/" .. X.id(bass, 0)
  local cap = T.decode(T.slurp(base .. ".capture.json"))
  T.eq(cap.schema, "enth.reaper-capture/1")
  T.eq(cap.state.fingerprint, X.fingerprint(PATCH, { 0 }))
  T.eq(#cap.tracks, 2, "the bass and the track that sends it MIDI")
  T.eq(#st.executed, 1)
  T.has(st.executed[1], " perf from-reaper ")
  local perf = T.decode(T.slurp(base .. ".perf.json"))
  local receipt = T.decode(T.slurp(base .. ".receipt.json"))
  T.eq(perf.schema, "enth.perf/1")
  T.eq(receipt.schema, "enth.perf-from-reaper/1")
  T.spit(T.env("ENTH_LUA_TMP") .. "/capture-perf.json", T.slurp(base .. ".perf.json"))
  T.spit(T.env("ENTH_LUA_TMP") .. "/capture-receipt.json", T.slurp(base .. ".receipt.json"))
  -- Three notes, in the CLI's own words; the Rust side checks their times (lua_scripts.rs).
  T.eq(#perf.notes, 3, "A2 (held in), A3 and C4")
end)

T.test("without a CLI the console says the command to run", function()
  local st, keys = project()
  reaper.SetExtState("enth", "cli", T.env("ENTH_LUA_TMP") .. "/no-such-enth", true)
  st:midi_item(keys, 0.0, 3.0, { on(1440, 57, 100), off(2400, 57) })
  st:run_action(DIR, "enth_export_patch.lua")
  T.has(st:said(), "the enth CLI did not build the performance")
  T.has(st:said(), "perf from-reaper")
end)

T.done()
