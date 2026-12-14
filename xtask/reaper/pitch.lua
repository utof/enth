-- pitch-bend (lane PB): MIDI pitch bend in a MIDI item bends the notes, survives a save and a reopen, and a render that
-- starts mid-phrase shows whether REAPER chases the bend. ENTH_PHASE:
--   create: a sine patch loaded as state; a MIDI item of 32 notes of A3 (0.11 s every 0.125 s, as render.lua's) under
--           four pitch bends on channel 1: centre at 0 s, 12288 (+1 semitone at the default range of 2) at 1 s, 0
--           (-2 semitones) at 2 s, centre at 3 s. Saved as pitch-<tag>-a.rpp; the xtask renders it.
--   reload: in a NEW REAPER process, open pitch-<tag>-a.rpp, check the bends are still in the item and the plugin's state
--           (the bend range is the default: no `midi` object), save as pitch-<tag>-b.rpp; the xtask renders it.
--   mid:    open pitch-<tag>-a.rpp and render only 2.5-3.0 s (custom render bounds): the last bend before it is -2 semitones
--           at 2 s, so the notes play at -2 when REAPER chases pitch bend at the start of a render (7.82 does) and the
--           plugin's transport-start reset does not override the chased value.
--           Saved as pitch-<tag>-mid.rpp; the xtask renders it.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")

local tag = os.getenv("ENTH_TAG")
local phase = os.getenv("ENTH_PHASE")
local A = OUT .. "/pitch-" .. tag .. "-a.rpp"
-- { seconds, 14-bit value }
local BENDS = { { 0, 8192 }, { 1, 12288 }, { 2, 0 }, { 3, 8192 } }

-- Render settings saved with the project for the xtask's `-renderproject`: the entire project, or `from`-`to` seconds.
local function render_to(pattern, from, to)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", OUT, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", pattern, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "evaw", true)
  if from then
    reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 0, true) -- custom time bounds
    reaper.GetSetProjectInfo(0, "RENDER_STARTPOS", from, true)
    reaper.GetSetProjectInfo(0, "RENDER_ENDPOS", to, true)
  else
    reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true) -- entire project
  end
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
end

local function bends_in_item()
  local track = reaper.GetTrack(0, 0)
  local item = track and reaper.GetTrackMediaItem(track, 0)
  local take = item and reaper.GetActiveTake(item)
  if not take then return 0, "" end
  local _, _, ccs = reaper.MIDI_CountEvts(take)
  local found, values = 0, {}
  for i = 0, ccs - 1 do
    local _, _, _, ppq, chanmsg, chan, msg2, msg3 = reaper.MIDI_GetCC(take, i)
    if chanmsg == 0xE0 then
      found = found + 1
      values[#values + 1] = string.format("%.2fs=%d", reaper.MIDI_GetProjTimeFromPPQPos(take, ppq), msg2 + 128 * msg3)
    end
  end
  return found, table.concat(values, " ")
end

local function save(project)
  reaper.Main_SaveProjectEx(0, project, 0)
  check("project-saved", reaper.file_exists(project), project)
end

safe(function()
  if phase == "create" then
    local track, fx = new_project_with_fx()
    if fx < 0 then return finish() end
    inject_state(track, fx)
    local item = reaper.CreateNewMIDIItemInProj(track, 0, 4.1, false)
    local take = reaper.GetActiveTake(item)
    local function ppq(seconds) return reaper.MIDI_GetPPQPosFromProjTime(take, seconds) end
    for i = 0, 31 do
      local start = i * 0.125
      reaper.MIDI_InsertNote(take, false, false, ppq(start), ppq(start + 0.11), 0, 57, 100, true)
    end
    for _, b in ipairs(BENDS) do
      -- Pitch bend: the low 7 bits, then the high 7 bits.
      reaper.MIDI_InsertCC(take, false, false, ppq(b[1]), 0xE0, 0, b[2] % 128, b[2] // 128)
    end
    reaper.MIDI_Sort(take)
    local found, values = bends_in_item()
    check("bend-events", found == #BENDS, found .. " pitch bends in the MIDI item: " .. values)
    render_to("render-pitch-" .. tag .. "-a")
    save(A)
  elseif phase == "reload" then
    reaper.Main_openProject("noprompt:" .. A)
    local track = reaper.GetTrack(0, 0)
    local fx = track and reaper.TrackFX_GetByName(track, os.getenv("ENTH_FX"), false) or -1
    check("reloaded", fx >= 0, A)
    if fx < 0 then return finish() end
    local found, values = bends_in_item()
    check("bend-events-reloaded", found == #BENDS, found .. " pitch bends after the reopen: " .. values)
    -- What an agent reads: the bend range in the plugin's state (the `enth` field's `midi` object; absent = 2).
    local state = state_bytes(track, fx)
    local range = state:match('bend_range\\?"?:(%d+)')
    data("bend-range", range or "2 (no midi object: the default)")
    check("state-has-patch", contains(state, "reaper-test pitch bend"), "the loaded patch is in the saved state")
    render_to("render-pitch-" .. tag .. "-b")
    save(OUT .. "/pitch-" .. tag .. "-b.rpp")
  elseif phase == "mid" then
    reaper.Main_openProject("noprompt:" .. A)
    render_to("render-pitch-" .. tag .. "-mid", 2.5, 3.0)
    save(OUT .. "/pitch-" .. tag .. "-mid.rpp")
  else
    check("phase", false, "ENTH_PHASE must be create, reload or mid, not " .. tostring(phase))
  end
  finish()
end)()
