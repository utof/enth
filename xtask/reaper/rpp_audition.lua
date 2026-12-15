-- rpp-audition (lane CAP): the project `enth rpp audition` renders through REAPER's command line, built and saved here.
--
--   build: track 2 "enth" holds the instance (the dark baseline patch, ENTH_STATE_CHUNK_FILE) with a JS gain stage
--          after it at -6 dB. Track 1 "notes" holds the only MIDI item (A2 from 0.6 s to 1.6 s, D3 from 1.9 s to 2.6 s)
--          and reaches the instance by a MIDI send. Track 3 "reference" holds only a JS tone generator (a steady sine)
--          and is MUTED: it must not reach the mix. The master has a JS gain stage at -3 dB. Saved as
--          rpp-audition-<tag>.rpp; then the reference is unmuted and the project saved again as
--          rpp-audition-unmuted-<tag>.rpp (the control: there the tone is in the mix).
-- The xtask runs `enth rpp audition` on both files with a brighter candidate and checks the clips.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local tag = os.getenv("ENTH_TAG")

local function add(track, names, pos)
  for _, name in ipairs(names) do
    local i = reaper.TrackFX_AddByName(track, name, false, pos)
    if i >= 0 then return i, name end
  end
  return -1, "none of " .. table.concat(names, ", ")
end

local function build()
  local enth, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(enth, fx)
  reaper.GetSetMediaTrackInfo_String(enth, "P_NAME", "enth", true)

  -- Track 1 "notes" holds the only MIDI item and reaches the instance by a MIDI send.
  reaper.InsertTrackAtIndex(0, true)
  local notes = reaper.GetTrack(0, 0)
  reaper.GetSetMediaTrackInfo_String(notes, "P_NAME", "notes", true)
  local item = reaper.CreateNewMIDIItemInProj(notes, 0, 4, false)
  local take = reaper.GetActiveTake(item)
  local function ppq(s) return reaper.MIDI_GetPPQPosFromProjTime(take, s) end
  reaper.MIDI_InsertNote(take, false, false, ppq(0.6), ppq(1.6), 0, 45, 100, true)
  reaper.MIDI_InsertNote(take, false, false, ppq(1.9), ppq(2.6), 0, 50, 100, true)
  reaper.MIDI_Sort(take)
  local send = reaper.CreateTrackSend(notes, enth)
  reaper.SetTrackSendInfo_Value(notes, 0, send, "I_SRCCHAN", -1)
  reaper.SetTrackSendInfo_Value(notes, 0, send, "I_MIDIFLAGS", 0)
  check("midi-send", send >= 0 and reaper.GetMediaTrackInfo_Value(enth, "IP_TRACKNUMBER") == 2, "track 1 -> track 2")

  local gain, gn = add(enth, { "JS: utility/volume", "JS:utility/volume", "utility/volume" }, -1)
  if gain >= 0 then reaper.TrackFX_SetParam(enth, gain, 0, -6) end
  local db = gain >= 0 and select(1, reaper.TrackFX_GetParam(enth, gain, 0)) or 0
  check("gain-after-instance", gain == fx + 1 and math.abs(db + 6) < 0.01, gn .. " at " .. tostring(db) .. " dB")

  -- Track 3 "reference": a steady tone, muted.
  reaper.InsertTrackAtIndex(2, true)
  local ref = reaper.GetTrack(0, 2)
  reaper.GetSetMediaTrackInfo_String(ref, "P_NAME", "reference", true)
  local tone, tn = add(ref, { "JS: synthesis/tonegenerator", "JS:synthesis/tonegenerator", "synthesis/tonegenerator" }, -1)
  check("reference-tone", tone >= 0, tn)
  reaper.SetMediaTrackInfo_Value(ref, "B_MUTE", 1)

  -- The master: a JS gain stage at -3 dB (in the mix only).
  local master = reaper.GetMasterTrack(0)
  local mg, mn = add(master, { "JS: utility/volume", "JS:utility/volume", "utility/volume" }, -1)
  if mg >= 0 then reaper.TrackFX_SetParam(master, mg, 0, -3) end
  local mdb = mg >= 0 and select(1, reaper.TrackFX_GetParam(master, mg, 0)) or 0
  check("master-gain", mg >= 0 and math.abs(mdb + 3) < 0.01, mn .. " at " .. tostring(mdb) .. " dB")

  wait_until(function() local s = X.read(enth, fx); return s ~= nil and s.patch:find("reaper-test rpp-audition", 1, true) ~= nil end,
    4, 0.1, function(loaded)
    check("patch-loaded", loaded, "the plugin holds the dark baseline")
    local muted = OUT .. "/rpp-audition-" .. tag .. ".rpp"
    reaper.Main_SaveProjectEx(0, muted, 0)
    data("project", muted)
    data("patch-fingerprint", X.read(enth, fx).fingerprint)
    reaper.SetMediaTrackInfo_Value(ref, "B_MUTE", 0)
    local unmuted = OUT .. "/rpp-audition-unmuted-" .. tag .. ".rpp"
    reaper.Main_SaveProjectEx(0, unmuted, 0)
    data("unmuted", unmuted)

    finish()
  end)
end

safe(build)()
