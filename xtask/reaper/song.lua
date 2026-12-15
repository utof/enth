-- song-roundtrip (lane DOG): the whole round trip a musician's agent makes, on a song-like project, with the shipped
-- actions (scripts/reaper/) and the enth CLI the xtask hands over (ENTH_BIN, the ExtState "enth"/"cli").
--
--   build:  track 1 "bass notes" holds the bass line's only MIDI item: E2 held from 0.5 s to 3.0 s with a pitch bend
--           (centre until 1.2 s, a straight line to +1 semitone at 1.8 s, back to centre by a step at 2.8 s), then G2,
--           A2 and E2. It reaches the enth instance on track 2 "bass" (which has NO items) only by a MIDI send. The
--           bass's chain: the instance, a JS gain stage at +3 dB, a JS saturation at 100 %. Macro 1 ("Edge", the low-pass) is
--           automated in straight lines, macro 2 ("Tide", the sub's level) with a step and a curve. Track 3 "lead" holds
--           a second instance (a glottis into a vocal filter, both hidden kinds) with its own MIDI item and macro 1
--           ("Vowel") automated. Track 4 "singer" and track 5 "drums" hold audio items the xtask synthesised
--           (ENTH_SONG_SINGER, ENTH_SONG_DRUMS). The master has a JS limiter. The time selection is the span 1.5 s to
--           6.0 s (it starts inside the held E2 and inside the bend). Saved as song-<tag>.rpp; then both instances are
--           captured with "enth: export patch" into the default exchange folder (enth-exchange beside the project).
--   edit:   the musician's last change: song-<tag>.rpp reopened, macro 1's point at 4.0 s moved from 0.7 to 0.55, the
--           project saved over itself and the bass captured again.
--   reopen: the copy `enth rpp apply` wrote with a candidate in each instance (ENTH_SONG_COPY) in a new process: what
--           every track holds (items, chains, sends, envelopes, the instances' fingerprints), for the xtask to compare
--           with what was built and applied.
--   live:   song-<tag>.rpp reopened; the xtask has put the candidate into the exchange folder as the bass's
--           <guid>.patch.json; "enth: apply patch" writes it as one undo point; one undo restores the old patch, and
--           the action's watch writes the undo into <guid>.exchange.json (lane ENV: event "undone").
--   automated: (lane ENV) the copy `enth rpp automate` wrote with the gesture's Edge curve (ENTH_SONG_AUTOMATED), in a
--           new process: Edge's points as REAPER reads them (full precision), what every track holds, and a new capture
--           of the span with "enth: export patch".
--   automate-live: (lane ENV) song-<tag>.rpp reopened; the xtask has written the plan (<guid>.automation.json) with
--           `enth rpp automate --live`; "enth: write automation" writes it as one undo point; one undo takes it back.
-- Every fact the xtask needs is a `data` line; the xtask runs the CLI steps between the phases.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local tag = os.getenv("ENTH_TAG")
local phase = os.getenv("ENTH_PHASE")
local SPAN_START, SPAN_END = 1.5, 6.0
local MOVED_AT, MOVED_FROM, MOVED_TO = 4.0, 0.7, 0.55
local PROJECT = OUT .. "/song-" .. tag .. ".rpp"

-- One of the shipped entry scripts, run as REAPER runs an action (as capture.lua does).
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
  return said, function()
    reaper.get_action_context, reaper.ShowConsoleMsg = real_ctx, real_msg
    return (table.concat(said):gsub("[\r\n\t]+", " | "))
  end
end

local function add(track, names, pos)
  for _, name in ipairs(names) do
    local i = reaper.TrackFX_AddByName(track, name, false, pos)
    if i >= 0 then return i, name end
  end
  return -1, "none of " .. table.concat(names, ", ")
end

-- The enth instance on a track (the first FX REAPER identifies as enth).
local function instance(track)
  for i = 0, reaper.TrackFX_GetCount(track) - 1 do
    if X.format_of(track, i) then return i end
  end
  return -1
end

local function track_named(name)
  for i = 0, reaper.CountTracks(0) - 1 do
    local t = reaper.GetTrack(0, i)
    local _, n = reaper.GetSetMediaTrackInfo_String(t, "P_NAME", "", false)
    if n == name then return t end
  end
  return nil
end

local function point(env, t, v, shape)
  reaper.InsertEnvelopePoint(env, t, v, shape, 0, false, true)
end

local function points(env)
  local out = {}
  for i = 0, reaper.CountEnvelopePoints(env) - 1 do
    local _, t, v, shape = reaper.GetEnvelopePoint(env, i)
    out[#out + 1] = string.format("%.3f=%.4f/%d", t, v, shape)
  end
  return table.concat(out, " ")
end

-- An envelope's points as REAPER holds them, in full: "t=v/shape" with every digit (17 significant).
local function exact(env)
  if not env then return "" end
  local out = {}
  for i = 0, reaper.CountEnvelopePoints(env) - 1 do
    local _, t, v, shape = reaper.GetEnvelopePoint(env, i)
    out[#out + 1] = string.format("%.17g=%.17g/%d", t, v, shape)
  end
  return table.concat(out, " ")
end

-- A track's items as "position+length:source file name" (the take's source; MIDI shows as MIDI).
local function items(track)
  local out = {}
  for i = 0, reaper.CountTrackMediaItems(track) - 1 do
    local item = reaper.GetTrackMediaItem(track, i)
    local take = reaper.GetActiveTake(item)
    local src = take and reaper.GetMediaItemTake_Source(take)
    local file = src and reaper.GetMediaSourceFileName(src, "") or ""
    out[#out + 1] = string.format("%.3f+%.3f:%s", reaper.GetMediaItemInfo_Value(item, "D_POSITION"),
      reaper.GetMediaItemInfo_Value(item, "D_LENGTH"), file:match("[^/\\]*$") or "")
  end
  return table.concat(out, " ")
end

-- The chain of a track: each FX's name.
local function chain(track)
  local out = {}
  for i = 0, reaper.TrackFX_GetCount(track) - 1 do
    local _, n = reaper.TrackFX_GetFXName(track, i, "")
    out[#out + 1] = n
  end
  return table.concat(out, " | ")
end

-- What the reopen and live phases compare: every track's items, chain and envelopes, the sends, the master's chain.
local function survey(prefix)
  for i = 0, reaper.CountTracks(0) - 1 do
    local t = reaper.GetTrack(0, i)
    local _, n = reaper.GetSetMediaTrackInfo_String(t, "P_NAME", "", false)
    data(prefix .. "items-" .. n, items(t))
    data(prefix .. "chain-" .. n, chain(t))
    data(prefix .. "sends-" .. n, reaper.GetTrackNumSends(t, 0))
    local fx = instance(t)
    if fx >= 0 then
      local st = X.read(t, fx)
      data(prefix .. "fingerprint-" .. n, st and st.fingerprint or "")
      data(prefix .. "patch-name-" .. n, st and (st.patch:match('"name"%s*:%s*"([^"]*)"') or "") or "")
      for m = 0, 1 do
        local env = reaper.GetFXEnvelope(t, fx, m, false)
        if env then data(prefix .. "macro" .. (m + 1) .. "-" .. n, points(env)) end
      end
    end
  end
  data(prefix .. "chain-master", chain(reaper.GetMasterTrack(0)))
end

-- An audio item from a file, at 0 s, as long as the file.
local function audio_item(track, path)
  local item = reaper.AddMediaItemToTrack(track)
  local take = reaper.AddTakeToMediaItem(item)
  local src = reaper.PCM_Source_CreateFromFile(path)
  reaper.SetMediaItemTake_Source(take, src)
  local len = reaper.GetMediaSourceLength(src)
  reaper.SetMediaItemInfo_Value(item, "D_POSITION", 0)
  reaper.SetMediaItemInfo_Value(item, "D_LENGTH", len)
  reaper.UpdateItemInProject(item)
  return len
end

-- "enth: export patch" on the instance of `track`, the time selection set: the capture's files, or nil.
local function capture(label, track, fx)
  reaper.GetSet_LoopTimeRange2(0, true, false, SPAN_START, SPAN_END, false)
  reaper.SetOnlyTrackSelected(track)
  local _, done = run_entry("enth_export_patch.lua")
  local said = done()
  local base = OUT .. "/enth-exchange/" .. X.id(track, fx)
  local made = reaper.file_exists(base .. ".capture.json") and reaper.file_exists(base .. ".perf.json")
    and reaper.file_exists(base .. ".receipt.json")
  check("capture-" .. label, made and said:find("enth: captured", 1, true) ~= nil, said)
  data("capture-" .. label, base)
  data("fingerprint-" .. label, X.read(track, fx).fingerprint)
  return made
end

local function build()
  reaper.Main_OnCommand(40023, 0) -- File: New project
  reaper.SetCurrentBPM(0, 120, false)
  local names = { "bass notes", "bass", "lead", "singer", "drums" }
  for i, n in ipairs(names) do
    reaper.InsertTrackAtIndex(i - 1, true)
    reaper.GetSetMediaTrackInfo_String(reaper.GetTrack(0, i - 1), "P_NAME", n, true)
  end
  local notes, bass, lead, singer, drums = reaper.GetTrack(0, 0), reaper.GetTrack(0, 1), reaper.GetTrack(0, 2),
    reaper.GetTrack(0, 3), reaper.GetTrack(0, 4)

  -- The bass: the instance, a JS saturation, a JS gain stage at +3 dB.
  local bfx = reaper.TrackFX_AddByName(bass, os.getenv("ENTH_FX"), false, -1)
  check("load-bass", bfx == 0, os.getenv("ENTH_FX"))
  inject_state(bass, bfx)
  local gain, gn = add(bass, { "JS: utility/volume", "JS:utility/volume", "utility/volume" }, -1)
  if gain >= 0 then reaper.TrackFX_SetParam(bass, gain, 0, 3) end
  local sat, sn = add(bass, { "JS: loser/Saturation", "JS:loser/Saturation", "loser/Saturation" }, -1)
  if sat >= 0 then reaper.TrackFX_SetParam(bass, sat, 0, 100) end
  check("bass-chain", gain == 1 and sat == 2, gn .. " | " .. sn)

  -- The bass line, on track 1 only, sent to the bass by MIDI.
  local item = reaper.CreateNewMIDIItemInProj(notes, 0, 7, false)
  local take = reaper.GetActiveTake(item)
  local function ppq(s) return reaper.MIDI_GetPPQPosFromProjTime(take, s) end
  for _, n in ipairs({ { 0.5, 3.0, 40, 100 }, { 3.2, 4.0, 43, 96 }, { 4.2, 5.2, 45, 100 }, { 5.4, 6.4, 40, 92 } }) do
    reaper.MIDI_InsertNote(take, false, false, ppq(n[1]), ppq(n[2]), 0, n[3], n[4], true)
  end
  -- 14-bit bend: centre 8192 (lsb 0, msb 64); +1 semitone at the default range of 2 is 12288 (msb 96).
  reaper.MIDI_InsertCC(take, false, false, ppq(1.2), 0xE0, 0, 0, 64)
  reaper.MIDI_InsertCC(take, false, false, ppq(1.8), 0xE0, 0, 0, 96)
  reaper.MIDI_InsertCC(take, false, false, ppq(2.8), 0xE0, 0, 0, 64)
  reaper.MIDI_Sort(take)
  local _, _, ccs = reaper.MIDI_CountEvts(take)
  for i = 0, ccs - 1 do
    local _, _, _, pos = reaper.MIDI_GetCC(take, i)
    if math.abs(reaper.MIDI_GetProjTimeFromPPQPos(take, pos) - 1.2) < 1e-6 then
      check("bend-shape-set", reaper.MIDI_SetCCShape(take, i, 1, 0, true), "linear from 1.2 s")
    end
  end
  reaper.MIDI_Sort(take)
  local send = reaper.CreateTrackSend(notes, bass)
  reaper.SetTrackSendInfo_Value(notes, 0, send, "I_SRCCHAN", -1)
  reaper.SetTrackSendInfo_Value(notes, 0, send, "I_MIDIFLAGS", 0)
  check("midi-send", send >= 0 and reaper.CountTrackMediaItems(bass) == 0, "bass notes -> bass; the bass has no items")

  -- The bass's macros: Edge in straight lines, Tide with a step and a curve.
  local e1 = reaper.GetFXEnvelope(bass, bfx, 0, true)
  point(e1, 0, 0.2, 0)
  point(e1, 2.0, 0.2, 0)
  point(e1, MOVED_AT, MOVED_FROM, 0)
  point(e1, 6.5, 0.3, 0)
  reaper.Envelope_SortPoints(e1)
  local e2 = reaper.GetFXEnvelope(bass, bfx, 1, true)
  point(e2, 0, 0.5, 1)
  point(e2, 3.2, 0.8, 2)
  point(e2, 5.5, 0.3, 0)
  reaper.Envelope_SortPoints(e2)
  check("bass-envelopes", reaper.CountEnvelopePoints(e1) == 4 and reaper.CountEnvelopePoints(e2) == 3, points(e1) .. " / " .. points(e2))

  -- The lead: its own MIDI item and macro 1 automated.
  local lfx = reaper.TrackFX_AddByName(lead, os.getenv("ENTH_FX"), false, -1)
  check("load-lead", lfx == 0, os.getenv("ENTH_FX"))
  inject_state(lead, lfx, "ENTH_STATE_CHUNK_FILE_B")
  local litem = reaper.CreateNewMIDIItemInProj(lead, 0.8, 6.6, false)
  local ltake = reaper.GetActiveTake(litem)
  local function lppq(s) return reaper.MIDI_GetPPQPosFromProjTime(ltake, s) end
  for _, n in ipairs({ { 1.0, 2.4, 67, 90 }, { 2.6, 3.6, 69, 90 }, { 3.8, 5.8, 72, 96 } }) do
    reaper.MIDI_InsertNote(ltake, false, false, lppq(n[1]), lppq(n[2]), 0, n[3], n[4], true)
  end
  reaper.MIDI_Sort(ltake)
  local l1 = reaper.GetFXEnvelope(lead, lfx, 0, true)
  point(l1, 0, 0.0, 0)
  point(l1, 1.0, 0.0, 0)
  point(l1, 5.0, 1.0, 0)
  reaper.Envelope_SortPoints(l1)

  -- The singer and the drums: audio items.
  local sl = audio_item(singer, os.getenv("ENTH_SONG_SINGER"))
  local dl = audio_item(drums, os.getenv("ENTH_SONG_DRUMS"))
  check("audio-items", sl > 6 and dl > 6, string.format("singer %.3f s, drums %.3f s", sl, dl))

  -- The master: a JS limiter.
  local master = reaper.GetMasterTrack(0)
  local lim, ln = add(master, { "JS: loser/masterLimiter", "JS:loser/masterLimiter", "loser/masterLimiter" }, -1)
  check("master-limiter", lim >= 0, ln)

  reaper.GetSet_LoopTimeRange2(0, true, false, SPAN_START, SPAN_END, false)
  reaper.SetEditCurPos(0, false, false)
  reaper.SetExtState("enth", "cli", os.getenv("ENTH_BIN"), false)

  local function loaded(t, f, marker)
    local s = X.read(t, f)
    return s ~= nil and s.patch:find(marker, 1, true) ~= nil
  end
  wait_until(function() return loaded(bass, bfx, "reaper-test song bass") and loaded(lead, lfx, "reaper-test song lead") end,
    6, 0.1, function(ok)
    check("patches-loaded", ok, "the bass and the lead hold their patches")
    reaper.Main_SaveProjectEx(0, PROJECT, 0)
    data("project", PROJECT)
    -- Saving under a name does not name the open project (EnumProjects still gives none, and the exchange folder would
    -- be REAPER's resource folder): reopen it, as a musician's project is open under its own name.
    reaper.Main_openProject("noprompt:" .. PROJECT)
    bass, lead = track_named("bass"), track_named("lead")
    bfx, lfx = instance(bass), instance(lead)
    reaper.SetExtState("enth", "cli", os.getenv("ENTH_BIN"), false)
    wait_until(function() return X.read(bass, bfx) ~= nil and X.read(lead, lfx) ~= nil end, 6, 0.1, function()
      local _, named = reaper.EnumProjects(-1)
      check("project-named", named == PROJECT, tostring(named))
      data("bass-guid", X.id(bass, bfx))
      data("lead-guid", X.id(lead, lfx))
      if not capture("bass-1", bass, bfx) then return finish() end
      capture("lead-1", lead, lfx)
      survey("built-")
      finish()
    end)
  end)
end

-- The musician's last change: one point of the Edge curve moved, the project saved, the bass captured again.
local function edit()
  reaper.Main_openProject("noprompt:" .. PROJECT)
  local bass = track_named("bass")
  local fx = bass and instance(bass) or -1
  check("reopened", fx == 0, PROJECT)
  if fx < 0 then return finish() end
  reaper.SetExtState("enth", "cli", os.getenv("ENTH_BIN"), false)
  wait_until(function() return X.read(bass, fx) ~= nil end, 6, 0.1, function()
    local env = reaper.GetFXEnvelope(bass, fx, 0, false)
    local moved = false
    for i = 0, reaper.CountEnvelopePoints(env) - 1 do
      local _, t, v, shape, tension = reaper.GetEnvelopePoint(env, i)
      if math.abs(t - MOVED_AT) < 1e-6 and math.abs(v - MOVED_FROM) < 1e-6 then
        moved = reaper.SetEnvelopePoint(env, i, t, MOVED_TO, shape, tension, false, true)
      end
    end
    reaper.Envelope_SortPoints(env)
    check("point-moved", moved, points(env))
    data("edge-after-edit", points(env))
    reaper.Main_SaveProjectEx(0, PROJECT, 0)
    capture("bass-2", bass, fx)
    finish()
  end)
end

-- The CLI's copy (both candidates applied, ENTH_SONG_COPY), in a new process: what it holds, for the xtask to compare.
local function reopen()
  local copy = os.getenv("ENTH_SONG_COPY")
  reaper.Main_openProject("noprompt:" .. copy)
  local bass, lead = track_named("bass"), track_named("lead")
  local bfx, lfx = bass and instance(bass) or -1, lead and instance(lead) or -1
  check("copy-opened", bfx == 0 and lfx == 0, copy)
  if bfx < 0 or lfx < 0 then return finish() end
  wait_until(function() return X.read(bass, bfx) ~= nil and X.read(lead, lfx) ~= nil end, 6, 0.1, function()
    survey("copy-")
    finish()
  end)
end

-- The live apply of the patch file the xtask put in the exchange folder: one undo point, and one undo restores the old
-- patch. The plugin keeps a patch in its own form, so the fingerprints are compared (ENTH_SONG_CANDIDATE_FP: the
-- candidate's, as `enth rpp apply` counted it).
local function live()
  reaper.Main_openProject("noprompt:" .. PROJECT)
  local bass = track_named("bass")
  local fx = bass and instance(bass) or -1
  check("project-opened", fx == 0, PROJECT)
  if fx < 0 then return finish() end
  local want = os.getenv("ENTH_SONG_CANDIDATE_FP")
  wait_until(function() return X.read(bass, fx) ~= nil end, 6, 0.1, function()
    local before = X.read(bass, fx)
    data("live-before", before.fingerprint)
    local env = reaper.GetFXEnvelope(bass, fx, 0, false)
    data("live-edge-before", points(env))
    reaper.SetOnlyTrackSelected(bass)
    local said, done = run_entry("enth_apply_patch.lua")
    wait_until(function() return table.concat(said):find("enth: applied", 1, true) ~= nil
        or table.concat(said):find("not applied", 1, true) ~= nil end, 5, 0.1, function()
      local words = done()
      local now = X.read(bass, fx)
      check("live-applied", now.fingerprint == want and words:find("enth: applied", 1, true) ~= nil, words)
      check("live-one-undo-point", reaper.Undo_CanUndo2(0) == X.UNDO_NAME, tostring(reaper.Undo_CanUndo2(0)))
      data("live-after", now.fingerprint)
      data("live-edge-after", points(env))
      reaper.Undo_DoUndo2(0)
      wait_until(function() return X.read(bass, fx).patch == before.patch end, 4, 0.1, function(undone)
        local back = X.read(bass, fx)
        check("live-undo-restores", undone, back.fingerprint .. " (before " .. before.fingerprint .. ")")
        data("live-undone", back.fingerprint)
        data("live-edge-undone", points(env))
        -- Lane ENV: the action's watch writes the undo into the exchange record.
        local rec = X.exchange_dir() .. "/" .. X.id(bass, fx) .. ".exchange.json"
        local function event()
          local f = io.open(rec, "rb")
          if not f then return "" end
          local text = f:read("a")
          f:close()
          return text:match('"event":"([^"]*)"') or ""
        end
        wait_until(function() return event() == "undone" end, 3, 0.1, function()
          data("live-record-event", event())
          finish()
        end)
      end)
    end)
  end)
end

-- The copy `enth rpp automate` wrote (ENTH_SONG_AUTOMATED) in a new process: Edge as REAPER reads it, every track,
-- and a new capture of the span into the exchange folder beside the copy.
local function automated()
  local copy = os.getenv("ENTH_SONG_AUTOMATED")
  reaper.Main_openProject("noprompt:" .. copy)
  local bass = track_named("bass")
  local fx = bass and instance(bass) or -1
  check("automated-opened", fx == 0, copy)
  if fx < 0 then return finish() end
  reaper.SetExtState("enth", "cli", os.getenv("ENTH_BIN"), false)
  wait_until(function() return X.read(bass, fx) ~= nil end, 6, 0.1, function()
    data("auto-edge", exact(reaper.GetFXEnvelope(bass, fx, 0, false)))
    survey("auto-")
    reaper.GetSet_LoopTimeRange2(0, true, false, SPAN_START, SPAN_END, false)
    reaper.SetOnlyTrackSelected(bass)
    local _, done = run_entry("enth_export_patch.lua")
    local said = done()
    local base = X.exchange_dir() .. "/" .. X.id(bass, fx)
    check("auto-captured", reaper.file_exists(base .. ".perf.json") and said:find("enth: captured", 1, true) ~= nil,
      said)
    data("auto-capture", base)
    finish()
  end)
end

-- The live write of the plan the xtask wrote (`enth rpp automate --live`): one undo point, and one undo takes it back.
local function automate_live()
  reaper.Main_openProject("noprompt:" .. PROJECT)
  local bass = track_named("bass")
  local fx = bass and instance(bass) or -1
  check("al-project-opened", fx == 0, PROJECT)
  if fx < 0 then return finish() end
  local ready = function() return X.read(bass, fx) ~= nil end
  wait_until(ready, 6, 0.1, function()
    data("al-edge-before", exact(reaper.GetFXEnvelope(bass, fx, 0, false)))
    data("al-undo-before", tostring(reaper.Undo_CanUndo2(0)))
    survey("al-before-")
    reaper.SetOnlyTrackSelected(bass)
    local _, done = run_entry("enth_write_automation.lua")
    local words = done()
    check("al-written", words:find("enth: written", 1, true) ~= nil, words)
    data("al-said", words)
    data("al-undo-after", tostring(reaper.Undo_CanUndo2(0)))
    data("al-edge-after", exact(reaper.GetFXEnvelope(bass, fx, 0, false)))
    survey("al-after-")
    reaper.Undo_DoUndo2(0)
    wait_until(ready, 4, 0.1, function()
      data("al-edge-undone", exact(reaper.GetFXEnvelope(bass, fx, 0, false)))
      data("al-undo-undone", tostring(reaper.Undo_CanUndo2(0)))
      survey("al-undone-")
      finish()
    end)
  end)
end

local phases = { build = build, edit = edit, reopen = reopen, live = live, automated = automated,
  ["automate-live"] = automate_live }
safe(phases[phase])()
