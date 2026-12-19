-- overlap (lane HRN, C1 of the fourth review): two notes of one key that overlap in a MIDI item, and what the plugin
-- plays of them, which shows whether REAPER's note-offs carry note ids (a note-off with an id ends its own note; one
-- without, id -1, is the engine's wildcard and ends every held voice of the key).
--
--   build: `enth-overlap.patch.json` (a reset-phase sine whose level follows velocity: 127 plays 1.0, 40 plays 0.315)
--          loaded as state; one MIDI item, 0-7 s, A3 (key 57) on channel 1 only:
--            pair A (overlapping): 0.5-1.5 s at velocity 127, then 1.0-2.5 s at velocity 40;
--            pair B (nested):      3.5-6.0 s at velocity 127, then 4.0-4.5 s at velocity 40,
--          inserted as notes (MIDI_InsertNote, as REAPER's editor and recording store them). What REAPER's take then
--          holds is logged twice: its notes (MIDI_GetNote: REAPER's own pairing) and its raw events in order. The time
--          selection 0.25-7.0 s is captured by the shipped "enth: export patch" action (the CLI the xtask built is the
--          ExtState "enth"/"cli"), and the project is saved as overlap-<tag>.rpp for the xtask's offline render.
-- The xtask reads the levels of REAPER's render in each stretch of the pairs and sets `enth render` of the captured
-- patch and performance against them.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local tag = os.getenv("ENTH_TAG")
local KEY = 57
-- {start s, end s, velocity}
local NOTES = { { 0.5, 1.5, 127 }, { 1.0, 2.5, 40 }, { 3.5, 6.0, 127 }, { 4.0, 4.5, 40 } }
local SPAN_START, SPAN_END = 0.25, 7.0

-- The shipped export action, run as REAPER runs an action (as capture.lua does).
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

safe(function()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(track, fx)
  local item = reaper.CreateNewMIDIItemInProj(track, 0, 7.0, false)
  local take = reaper.GetActiveTake(item)
  local function ppq(s) return reaper.MIDI_GetPPQPosFromProjTime(take, s) end
  for _, n in ipairs(NOTES) do
    reaper.MIDI_InsertNote(take, false, false, ppq(n[1]), ppq(n[2]), 0, KEY, n[3], true)
  end
  reaper.MIDI_Sort(take)

  -- REAPER's notes (its own pairing of the note-ons and note-offs).
  local _, count = reaper.MIDI_CountEvts(take)
  local notes = {}
  for i = 0, count - 1 do
    local _, _, _, s, e, chan, pitch, vel = reaper.MIDI_GetNote(take, i)
    notes[#notes + 1] = string.format("%.3f-%.3f ch%d key%d vel%d", reaper.MIDI_GetProjTimeFromPPQPos(take, s),
      reaper.MIDI_GetProjTimeFromPPQPos(take, e), chan + 1, pitch, vel)
  end
  data("take-notes", table.concat(notes, "; "))
  check("take-holds-four-notes", count == #NOTES, count .. " notes: " .. table.concat(notes, "; "))
  -- The raw events in order: what the item plays.
  local ok, buf = reaper.MIDI_GetAllEvts(take, "")
  local events, pos, at = {}, 1, 0
  while ok and pos + 8 <= #buf do
    local offset, _, msg, nextpos = string.unpack("i4Bs4", buf, pos)
    at = at + offset
    pos = nextpos
    local status = msg:byte(1) or 0
    if #msg == 3 and (status & 0xE0) == 0x80 then
      local kind = ((status & 0xF0) == 0x90 and msg:byte(3) > 0) and "on" or "off"
      events[#events + 1] = string.format("%s %.3f key%d vel%d", kind, reaper.MIDI_GetProjTimeFromPPQPos(take, at),
        msg:byte(2), msg:byte(3))
    end
  end
  data("take-events", table.concat(events, "; "))
  check("take-plays-on-on-off-off", #events == 8, table.concat(events, "; "))

  -- The capture, through the shipped action.
  local dir = OUT .. "/overlap-" .. tag
  reaper.RecursiveCreateDirectory(dir, 0)
  reaper.SetExtState("enth", "exchange_dir", dir, false)
  reaper.SetExtState("enth", "cli", os.getenv("ENTH_BIN"), false)
  reaper.SetOnlyTrackSelected(track)
  reaper.GetSet_LoopTimeRange2(0, true, false, SPAN_START, SPAN_END, false)
  local said = run_entry("enth_export_patch.lua")
  local base = dir .. "/" .. X.id(track, fx)
  check("captured", reaper.file_exists(base .. ".perf.json") and said:find("enth: captured", 1, true) ~= nil, said)
  data("capture-base", base)

  -- The whole project offline, for the xtask.
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", OUT, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "render-overlap-" .. tag, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "evaw", true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
  local project = OUT .. "/overlap-" .. tag .. ".rpp"
  reaper.Main_SaveProjectEx(0, project, 0)
  check("project-saved", reaper.file_exists(project), project)
  finish()
end)()
