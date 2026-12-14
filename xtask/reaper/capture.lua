-- capture (lane CAP): the passage an enth instance plays over a time selection, captured by the shipped "enth: export
-- patch" action (scripts/reaper/enth_export_patch.lua with enth_capture.lua) and turned into a performance by the enth
-- CLI the xtask built (ENTH_BIN, given to the action as the ExtState "enth"/"cli").
--
--   build: track 1 "notes" holds the only MIDI item: A3 held from 0.5 s to 2.6 s with a pitch bend that starts before
--          the span (a straight line from centre at 1.0 s to +1 semitone at 1.8 s, a step back to centre at 2.6 s), and C4
--          from 2.8 s to 3.4 s. It reaches the enth instance on track 2 (which has NO items) only by a MIDI send. Macro 1
--          (osc1's level down) is automated in straight lines (0.2 until 1.0 s, up to 0.7 at 3.0 s), macro 2 (osc1's fine
--          tune) with a step at 2.2 s and a curved rise from 2.6 s to 3.2 s. The span is 1.5 s to 3.5 s: it starts in
--          the middle of A3 and of the bend. Saved as capture-<tag>.rpp (it renders 0 to 3.5 s) before any capture.
--          Capture 1 (dir capture-<tag>-1). Then one envelope point moves (macro 2's step 0.5 -> 0.4): capture 2. Then a
--          JS gain stage goes after the instance and a JS MIDI transposer before it: capture 3. Then patch B
--          (ENTH_STATE_CHUNK_FILE_B: macro 2 renamed and remapped) and capture 4 in capture 3's folder, whose receipt
--          the action passes as --previous.
-- The xtask reads the three receipts and the performance, renders the project, and compares `enth render` of the
-- captured patch and performance with REAPER's render of the same passage.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local tag = os.getenv("ENTH_TAG")
local MACRO_1, MACRO_2 = 0, 1
local SPAN_START, SPAN_END = 1.5, 3.5

local function slurp(path)
  local f = io.open(path, "rb")
  if not f then return "" end
  local text = f:read("a")
  f:close()
  return text
end

-- One of the shipped entry scripts, run as REAPER runs an action (as exchange.lua does).
local function run_entry(name)
  local scripts = os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper"
  local said = {}
  local real_ctx, real_msg = reaper.get_action_context, reaper.ShowConsoleMsg
  reaper.get_action_context = function() return false, scripts .. "/" .. name, 0, 0, 0, 0, 0 end
  reaper.ShowConsoleMsg = function(m) said[#said + 1] = m end
  local chunk, err = loadfile(scripts .. "/" .. name)
  if chunk then
    local ok, e = pcall(chunk)
    if not ok then said[#said + 1] = "error: " .. tostring(e) end
  else
    said[#said + 1] = "error: " .. tostring(err)
  end
  reaper.get_action_context, reaper.ShowConsoleMsg = real_ctx, real_msg
  return (table.concat(said):gsub("[\r\n\t]+", " | "))
end

-- Runs the export action with the exchange folder capture-<tag>-<n>; logs where the files are.
local function capture(n, track, fx, folder)
  local dir = OUT .. "/capture-" .. tag .. "-" .. (folder or n)
  reaper.RecursiveCreateDirectory(dir, 0)
  reaper.SetExtState("enth", "exchange_dir", dir, false)
  reaper.SetOnlyTrackSelected(track)
  local said = run_entry("enth_export_patch.lua")
  local base = dir .. "/" .. X.id(track, fx)
  local made = reaper.file_exists(base .. ".capture.json") and reaper.file_exists(base .. ".perf.json")
    and reaper.file_exists(base .. ".receipt.json")
  check("capture-" .. n, made and said:find("enth: captured", 1, true) ~= nil, said)
  data("capture-" .. n, base)
  return made
end

local function point(env, t, v, shape)
  reaper.InsertEnvelopePoint(env, t, v, shape, 0, false, true)
end

local function build()
  local enth, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(enth, fx)
  reaper.GetSetMediaTrackInfo_String(enth, "P_NAME", "enth", true)
  reaper.InsertTrackAtIndex(0, true)
  local notes = reaper.GetTrack(0, 0)
  reaper.GetSetMediaTrackInfo_String(notes, "P_NAME", "notes", true)
  check("instance-on-track-2", reaper.GetMediaTrackInfo_Value(enth, "IP_TRACKNUMBER") == 2, "")

  -- The notes and the bend, on track 1 only.
  local item = reaper.CreateNewMIDIItemInProj(notes, 0, 5, false)
  local take = reaper.GetActiveTake(item)
  local function ppq(s) return reaper.MIDI_GetPPQPosFromProjTime(take, s) end
  reaper.MIDI_InsertNote(take, false, false, ppq(0.5), ppq(2.6), 0, 57, 100, true)
  reaper.MIDI_InsertNote(take, false, false, ppq(2.8), ppq(3.4), 0, 60, 90, true)
  -- 14-bit bend: centre 8192 (lsb 0, msb 64), +1 semitone at the default range of 2 is 12288 (msb 96).
  reaper.MIDI_InsertCC(take, false, false, ppq(1.0), 0xE0, 0, 0, 64)
  reaper.MIDI_InsertCC(take, false, false, ppq(1.8), 0xE0, 0, 0, 96)
  reaper.MIDI_InsertCC(take, false, false, ppq(2.6), 0xE0, 0, 0, 64)
  reaper.MIDI_Sort(take)
  -- The first bend's shape: a straight line to the next.
  local _, _, ccs = reaper.MIDI_CountEvts(take)
  for i = 0, ccs - 1 do
    local _, _, _, pos = reaper.MIDI_GetCC(take, i)
    if math.abs(reaper.MIDI_GetProjTimeFromPPQPos(take, pos) - 1.0) < 1e-6 then
      check("bend-shape-set", reaper.MIDI_SetCCShape(take, i, 1, 0, true), "linear from 1.0 s")
    end
  end
  reaper.MIDI_Sort(take)

  -- The MIDI send: no audio, all MIDI channels.
  local send = reaper.CreateTrackSend(notes, enth)
  reaper.SetTrackSendInfo_Value(notes, 0, send, "I_SRCCHAN", -1)
  reaper.SetTrackSendInfo_Value(notes, 0, send, "I_MIDIFLAGS", 0)
  check("midi-send", send >= 0 and reaper.GetTrackNumSends(enth, -1) == 1, "track 1 -> track 2")

  -- The two macro envelopes.
  local m1 = reaper.GetFXEnvelope(enth, fx, MACRO_1, true)
  point(m1, 0, 0.2, 0)
  point(m1, 1.0, 0.2, 0)
  point(m1, 3.0, 0.7, 0)
  reaper.Envelope_SortPoints(m1)
  local m2 = reaper.GetFXEnvelope(enth, fx, MACRO_2, true)
  point(m2, 0, 0.0, 1)
  point(m2, 2.2, 0.5, 1)
  point(m2, 2.6, 0.5, 2)
  point(m2, 3.2, 1.0, 1)
  reaper.Envelope_SortPoints(m2)
  check("envelopes", reaper.CountEnvelopePoints(m1) == 3 and reaper.CountEnvelopePoints(m2) == 4,
    reaper.CountEnvelopePoints(m1) .. " and " .. reaper.CountEnvelopePoints(m2) .. " points")
  for _, key in ipairs({ "mod.active", "lfo.active", "acs.active", "plink.active", "learn.midi1" }) do
    local ok, v = reaper.TrackFX_GetNamedConfigParm(enth, fx, "param.0." .. key)
    data("named-" .. key, tostring(ok) .. " '" .. tostring(v) .. "'")
  end
  local _, lane1 = reaper.GetEnvelopeName(m1)
  local _, lane2 = reaper.GetEnvelopeName(m2)
  data("lane-names", lane1 .. " | " .. lane2)

  reaper.GetSet_LoopTimeRange2(0, true, false, SPAN_START, SPAN_END, false)
  reaper.SetEditCurPos(0, false, false)
  -- REAPER renders 0 to 3.5 s: the performance starts at A3's note-on, 0.5 s in.
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", OUT, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "render-capture-" .. tag, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "evaw", true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 0, true)
  reaper.GetSetProjectInfo(0, "RENDER_STARTPOS", 0, true)
  reaper.GetSetProjectInfo(0, "RENDER_ENDPOS", SPAN_END, true)
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
  reaper.SetExtState("enth", "cli", os.getenv("ENTH_BIN"), false)

  wait_until(function() local s = X.read(enth, fx); return s ~= nil and s.patch:find("reaper-test capture", 1, true) ~= nil end,
    4, 0.1, function(loaded)
    check("patch-loaded", loaded, "the plugin holds the capture patch")
    reaper.Main_SaveProjectEx(0, OUT .. "/capture-" .. tag .. ".rpp", 0)
    data("project", OUT .. "/capture-" .. tag .. ".rpp")
    if not capture(1, enth, fx) then return finish() end
    -- After the capture: REAPER puts macro 1's envelope value at the edit cursor (0.2) into the instance when it gets
    -- to it, and a host move folds into the saved patch, so the fingerprint read before could be the injected text's.
    data("patch-fingerprint", X.read(enth, fx).fingerprint)

    -- One envelope point moves: macro 2's step at 2.2 s goes to 0.4 (and the curve's start with it).
    for i = 0, reaper.CountEnvelopePoints(m2) - 1 do
      local _, t, _, shape, tension = reaper.GetEnvelopePoint(m2, i)
      if math.abs(t - 2.2) < 1e-6 then reaper.SetEnvelopePoint(m2, i, t, 0.4, shape, tension, false, true) end
    end
    reaper.Envelope_SortPoints(m2)
    -- Lane EXC: the project with the moved point, for `enth rpp check` (an audition of the first save is then stale
    -- for the performance and not for the patch).
    local moved = OUT .. "/capture-" .. tag .. "-moved.rpp"
    reaper.Main_SaveProjectEx(0, moved, 0)
    data("moved-project", moved)
    capture(2, enth, fx)

    -- A JS gain stage after the instance and a JS MIDI transposer before it.
    local function add(names, pos)
      for _, name in ipairs(names) do
        local i = reaper.TrackFX_AddByName(enth, name, false, pos)
        if i >= 0 then return i, name end
      end
      return -1, "none of " .. table.concat(names, ", ")
    end
    local after, an = add({ "JS: utility/volume", "JS:utility/volume", "utility/volume" }, -1)
    local before, bn = add({ "JS: midi/midi_transpose", "JS:midi/midi_transpose", "midi/midi_transpose" }, -1000)
    data("js-added", an .. " | " .. bn)
    local _, inst = X.selected()
    check("chain", after >= 0 and before >= 0 and inst == 1 and reaper.TrackFX_GetCount(enth) == 3,
      string.format("gain %d, transposer %d, instance now at %s of %d", after, before, tostring(inst), reaper.TrackFX_GetCount(enth)))
    capture(3, enth, 1)

    -- Patch B renames macro 2 ("Detune" -> "Shimmer") and doubles its depth: capture 4, in capture 3's folder, has
    -- capture 3's receipt to compare with, so the action passes it as --previous.
    inject_state(enth, 1, "ENTH_STATE_CHUNK_FILE_B")
    wait_until(function() local s = X.read(enth, 1); return s ~= nil and s.patch:find("Shimmer", 1, true) ~= nil end, 4, 0.1,
      function(renamed)
        check("patch-b-loaded", renamed, "macro 2 is now Shimmer")
        local _, lane2b = reaper.GetEnvelopeName(m2)
        local _, name2b = reaper.TrackFX_GetParamName(enth, 1, MACRO_2, "")
        data("lane-names-after-rename", lane2b .. " | parameter " .. name2b)
        capture(4, enth, 1, 3)
        finish()
      end)
  end)
end

safe(build)()
