-- mpe (lane MPE): an MPE item plays each note at its own member channel's bend, pressure and CC 74 on top of the master
-- channel's; the MPE mode survives a save and a reopen; and two probes of what REAPER sends (stage 0, Q2): the MPE
-- Configuration Message and RPN 0 inside an item, rendered whole and from mid-item. ENTH_PHASE:
--   create:  the mpe patch loaded as state with MPE mode on in the instance state (`midi.mpe`, the lower zone, 15
--            members; ENTH_STATE_CHUNK_FILE). A MIDI item of 32 notes of A3 (0.11 s every 0.125 s), note i on member
--            channel 2 + (i mod 4); at 0.365 s, between notes 2 and 3, the member channels bend (channel 2 centre, 3
--            -0.75, 4 -1.5, 5 -3 semitones at MPE's 48), channel 3 presses 127 and channel 4 sends CC 74 127; at 2 s the
--            master channel 1 bends 12288 (+1.0001 semitones at the master's 2). Saved as mpe-<tag>-a.rpp; the xtask
--            renders it.
--   reload:  in a NEW REAPER process, open mpe-<tag>-a.rpp, check the MPE mode is still in the plugin's state, save as
--            mpe-<tag>-b.rpp; the xtask renders it.
--   mid:     open mpe-<tag>-a.rpp and render only 2.5-3.0 s: the mode is in the state, so only the channel values
--            have to reach a render that starts there (REAPER 7.82 chases pitch bend and CC 74, not channel pressure).
--   mcm:     the patch only (MPE off in the state; ENTH_STATE_CHUNK_FILE), the same item preceded by the MPE
--            Configuration Message on channel 1 (CC 101 0, CC 100 6, CC 6 15, one tick apart). Saved as
--            mpe-<tag>-mcm.rpp. VST3 maps no RPN controller, so there the item plays as plain channels at the range of 2.
--   mcm-mid: open mpe-<tag>-mcm.rpp and render only 2.5-3.0 s: does REAPER chase the MCM into a render that starts there?
--   rpn:     the patch only; an item whose channel 1 sets RPN 0 to 12 semitones (CC 101 0, CC 100 0, CC 6 12, one tick
--            apart) at 0, bends 16383 at 1 s and back to the centre at 3 s, under 32 notes of A3 on channel 1. Saved as
--            mpe-<tag>-rpn.rpp.
--   rpn-mid: open mpe-<tag>-rpn.rpp and render only 2.5-3.0 s: does REAPER chase RPN 0 into a render that starts there?
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")

local tag = os.getenv("ENTH_TAG")
local phase = os.getenv("ENTH_PHASE")
local function path(name) return OUT .. "/mpe-" .. tag .. "-" .. name .. ".rpp" end
-- { MIDI channel index, 14-bit bend } of the member channels, and their pressure and CC 74.
local MEMBER_BENDS = { { 1, 8192 }, { 2, 8064 }, { 3, 7936 }, { 4, 7680 } }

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

local function save(project)
  reaper.Main_SaveProjectEx(0, project, 0)
  check("project-saved", reaper.file_exists(project), project)
end

-- The events of a take, as text, for the log (what REAPER holds after a sort).
local function events_in(take)
  local _, _, ccs = reaper.MIDI_CountEvts(take)
  local values = {}
  for i = 0, ccs - 1 do
    local _, _, _, ppq, chanmsg, chan, msg2, msg3 = reaper.MIDI_GetCC(take, i)
    values[#values + 1] = string.format("%d:%x/%d:%d=%d", math.floor(ppq), chanmsg, chan + 1, msg2, msg3)
  end
  return ccs, table.concat(values, " ")
end

-- A new project with the instance and its state, and an empty MIDI item from 0 to 4.1 s.
local function project_with_item()
  local track, fx = new_project_with_fx()
  if fx < 0 then return nil end
  inject_state(track, fx)
  local item = reaper.CreateNewMIDIItemInProj(track, 0, 4.1, false)
  return reaper.GetActiveTake(item)
end

-- A control change at `seconds` plus `tick` ticks (RPN parts one tick apart keep their order through a sort).
local function cc(take, seconds, tick, chan, number, value)
  local ppq = reaper.MIDI_GetPPQPosFromProjTime(take, seconds) + tick
  reaper.MIDI_InsertCC(take, false, false, ppq, 0xB0, chan, number, value)
end

local function bend(take, seconds, chan, value)
  local ppq = reaper.MIDI_GetPPQPosFromProjTime(take, seconds)
  reaper.MIDI_InsertCC(take, false, false, ppq, 0xE0, chan, value % 128, value // 128)
end

-- The MPE item: member values at 0.365 s (the first notes are never measured), notes on member channels, the master's
-- bend at 2 s.
local function mpe_item(take)
  local function ppq(seconds) return reaper.MIDI_GetPPQPosFromProjTime(take, seconds) end
  for _, b in ipairs(MEMBER_BENDS) do bend(take, 0.365, b[1], b[2]) end
  reaper.MIDI_InsertCC(take, false, false, ppq(0.365), 0xD0, 2, 127, 0) -- channel 3 presses 127
  cc(take, 0.365, 0, 3, 74, 127)                                         -- channel 4: CC 74 127
  bend(take, 2.0, 0, 12288)                                             -- the master, channel 1
  for i = 0, 31 do
    local start = i * 0.125
    reaper.MIDI_InsertNote(take, false, false, ppq(start), ppq(start + 0.11), 1 + (i % 4), 57, 100, true)
  end
end

safe(function()
  if phase == "create" or phase == "mcm" then
    local take = project_with_item()
    if not take then return finish() end
    if phase == "mcm" then
      cc(take, 0, 0, 0, 101, 0)
      cc(take, 0, 1, 0, 100, 6)
      cc(take, 0, 2, 0, 6, 15)
    end
    mpe_item(take)
    reaper.MIDI_Sort(take)
    local count, text = events_in(take)
    data("events", count .. ": " .. text)
    render_to("render-mpe-" .. tag .. "-" .. (phase == "create" and "a" or "mcm"))
    save(path(phase == "create" and "a" or "mcm"))
  elseif phase == "reload" then
    reaper.Main_openProject("noprompt:" .. path("a"))
    local track = reaper.GetTrack(0, 0)
    local fx = track and reaper.TrackFX_GetByName(track, os.getenv("ENTH_FX"), false) or -1
    check("reloaded", fx >= 0, path("a"))
    if fx < 0 then return finish() end
    local state = state_bytes(track, fx)
    check("state-keeps-mpe", contains(state, 'mpe\\":{\\"lower\\":15') or contains(state, '"mpe":{"lower":15'),
      "the instance state still holds midi.mpe after the reopen")
    render_to("render-mpe-" .. tag .. "-b")
    save(path("b"))
  elseif phase == "rpn" then
    local take = project_with_item()
    if not take then return finish() end
    cc(take, 0, 0, 0, 101, 0)
    cc(take, 0, 1, 0, 100, 0)
    cc(take, 0, 2, 0, 6, 12)
    bend(take, 1.0, 0, 16383)
    bend(take, 3.0, 0, 8192)
    local function ppq(seconds) return reaper.MIDI_GetPPQPosFromProjTime(take, seconds) end
    for i = 0, 31 do
      local start = i * 0.125
      reaper.MIDI_InsertNote(take, false, false, ppq(start), ppq(start + 0.11), 0, 57, 100, true)
    end
    reaper.MIDI_Sort(take)
    local count, text = events_in(take)
    data("events", count .. ": " .. text)
    render_to("render-mpe-" .. tag .. "-rpn")
    save(path("rpn"))
  elseif phase == "mid" or phase == "mcm-mid" or phase == "rpn-mid" then
    local from = ({ mid = "a", ["mcm-mid"] = "mcm", ["rpn-mid"] = "rpn" })[phase]
    reaper.Main_openProject("noprompt:" .. path(from))
    render_to("render-mpe-" .. tag .. "-" .. phase, 2.5, 3.0)
    save(path(phase))
  else
    check("phase", false, "ENTH_PHASE must be create, reload, mid, mcm, mcm-mid, rpn or rpn-mid, not " .. tostring(phase))
  end
  finish()
end)()
