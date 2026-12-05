-- ear (lane SKE, F2e; lane EUI moved the click points to its Ear column and the two log markers its one-question
-- runs and replay clips changed, and has not run the scenario since): the two skeleton ear games played through the
-- plugin's Ear column, with real X events
-- (xinput.py, under Xvfb only), **the transport stopped**. Needs a bundle built with the `ear` feature
-- (`cargo xtask reaper-test --features ear`). The project starts from Init (a fresh instance).
-- Phase `play` (REAPER's defaults: "Run FX when stopped" on). Checks:
--   transport-stopped: the transport never runs in this scenario (stimuli carry their own time);
--   quiet-before:      with no clip playing the track is silent;
--   stacks-prepared:   Ear, then Interval stacks: the worker generates the questions and renders the first clip, and
--                      the ear log (ENTH_EAR_LOG) says `asking` for game 5;
--   stacks-sounds:     ▶ Play: the track's peak meter read for 1.5 s is above silence (REAPER keeps calling process()
--                      while stopped: the clip plays through the Target slot);
--   plays-once:        5 s after the click (the clip is 3 s) the track is silent again: from the top, once, no loop;
--   stacks-judged:     the first option: the log has the judged answer (`result`, game 5) and the key;
--   stacks-next:       Next: question 2 is asked;
--   closed:            Close game: the run is gone;
--   spot-prepared:     Spot the change: `asking` for game 1, with clips A and B;
--   spot-a-sounds:     ▶ A sounds;
--   spot-b-sounds:     ▶ B while A still sounds: B sounds (A fades out first, B starts from its top);
--   stop-silences:     ■ Stop: silent again;
--   spot-judged:       the first option: the log has the judged answer (`result`, game 1);
--   no-crash:          the crash folder is empty (the debug bundle aborts on an allocation in process()).
-- Phase `fx-off` (the xtask turned REAPER's "Run FX when stopped" off for this launch): no check, one reading:
--   fx-off-peak:       ▶ Play's peak with that preference off, for the docs (lane SKE's open check in phase-4.md).
-- Audio is measured, never listened to.
--
-- The click points are offsets into the plugin's window (layout "lanes" at 1200 x 800).
-- `reaper_points_hit_their_ear_controls` in crates/enth-ui/tests/ear.rs asserts the same numbers against the editor,
-- so a layout change fails there first.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")

local POINTS = {
  ear = { 490, 28 },
  -- With the Create entry in the header too (a bundle built with `create`: ENTH_EAR_BESIDE_CREATE).
  ear_beside_create = { 429, 28 },
  spot = { 900, 194 },
  stacks = { 900, 222 },
  close_game = { 1140, 132 },
  play_first = { 875, 194 },
  play_b = { 925, 194 },
  stop_two = { 980, 194 },
  option_first = { 872, 222 },
  next = { 880, 250 },
}
local LOG = os.getenv("ENTH_EAR_LOG")
local CRASHES = os.getenv("ENTH_CRASH_DIR")
local PHASE = os.getenv("ENTH_PHASE")
local SILENT = 0.001

local function crash_files()
  local n = 0
  if not CRASHES then return 0 end
  while reaper.EnumerateFiles(CRASHES, n) do n = n + 1 end
  return n
end

local function log_lines()
  local lines = {}
  local f = io.open(LOG, "r")
  if not f then return lines end
  for line in f:lines() do lines[#lines + 1] = line end
  f:close()
  return lines
end

-- Whether one line of the ear log holds every marker; the last such line.
local function logged(...)
  local markers = { ... }
  local found = nil
  for _, line in ipairs(log_lines()) do
    local all = true
    for _, m in ipairs(markers) do
      if not contains(line, m) then all = false break end
    end
    if all then found = line end
  end
  return found ~= nil, found
end

-- Whether the newest state line of the ear log holds every marker.
local function state_is(...)
  local last = nil
  for _, line in ipairs(log_lines()) do
    if contains(line, '"event":"state"') then last = line end
  end
  if not last then return false end
  for _, m in ipairs({ ... }) do
    if not contains(last, m) then return false end
  end
  return true
end

local function window()
  local ok, text = xinput("client " .. string.format("%q", editor_title()))
  if not ok then return nil end
  local x, y, w, h = text:match("^%d+ (%-?%d+) (%-?%d+) (%d+) (%d+)$")
  if not x then return nil end
  return tonumber(x), tonumber(y), tonumber(w), tonumber(h)
end

-- The peak of the track's meter over `sec` seconds, then `fn(peak)`; never blocks REAPER's main thread.
local function peak_for(track, sec, fn)
  local peak, t0 = 0, reaper.time_precise()
  local poll
  poll = safe(function()
    for ch = 0, 1 do peak = math.max(peak, reaper.Track_GetPeakInfo(track, ch)) end
    if reaper.time_precise() - t0 < sec then return reaper.defer(poll) end
    fn(peak)
  end)
  reaper.defer(poll)
end

safe(function()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  show_editor(track, fx, function(drew)
    check("editor-drew", drew, "the editor drew before the clicks")
    if not drew then return finish() end
    local x, y, w, h = window()
    if not x then
      check("editor-window", false, "no plugin window found")
      return finish()
    end
    data("editor-window", string.format("%d,%d %dx%d", x, y, w, h))
    local function click(name)
      local p = POINTS[name]
      xinput(string.format("click %d %d", x + p[1], y + p[2]))
      sleep(0.3)
    end
    local function stopped() return reaper.GetPlayState() & 1 == 0 end
    local function done()
      local crashes = crash_files()
      check("no-crash", crashes == 0, string.format("%d crash file(s) in %s", crashes, tostring(CRASHES)))
      check("transport-stopped", stopped(), "the transport never ran")
      hide_editor(track, fx)
      wait(0.5, finish)
    end

    click(os.getenv("ENTH_EAR_BESIDE_CREATE") == "1" and "ear_beside_create" or "ear")
    click("stacks")
    local t_start = reaper.time_precise()
    wait_until(function() return state_is('"phase":"asking"', '"game":5', '"item":0') end, 30, 0.2, function(ready)
      if PHASE == "fx-off" then
        -- One reading, no check: what ▶ Play does with "Run FX when stopped" off.
        if not ready then
          data("fx-off-peak", "not prepared")
          hide_editor(track, fx)
          return wait(0.5, finish)
        end
        click("play_first")
        return peak_for(track, 1.5, function(peak)
          data("fx-off-peak", string.format("%.6f", peak))
          data("fx-off-stopped", tostring(stopped()))
          -- What else could keep the track's effects running: a record-armed track that monitors its input.
          data("fx-off-armed", reaper.GetMediaTrackInfo_Value(track, "I_RECARM"))
          data("fx-off-monitor", reaper.GetMediaTrackInfo_Value(track, "I_RECMON"))
          -- The same reading with the plugin's window closed: a second ▶ Play needs the window, so read the tail of
          -- this clip (it lasts three seconds) just after closing it.
          hide_editor(track, fx)
          return peak_for(track, 1.0, function(closed)
            data("fx-off-closed-peak", string.format("%.6f", closed))
            wait(0.3, finish)
          end)
        end)
      end
      check("stacks-prepared", ready, ready
        and string.format("Interval stacks asks its first question %.1f s after the click", reaper.time_precise() - t_start)
        or "no question in the ear log: the click points moved? see reaper_points_hit_their_ear_controls in crates/enth-ui/tests/ear.rs")
      if not ready then
        shot("ear-not-prepared", true)
        return done()
      end
      data("stacks-prepare-s", string.format("%.2f", reaper.time_precise() - t_start))
      peak_for(track, 0.7, function(quiet)
        data("quiet-peak", string.format("%.6f", quiet))
        check("quiet-before", quiet < SILENT, string.format("the track peaked at %.4f with no clip playing", quiet))
        click("play_first")
        local t_play = reaper.time_precise()
        peak_for(track, 1.5, function(peak)
          data("stacks-peak", string.format("%.6f", peak))
          check("stacks-sounds", peak > SILENT and stopped(),
            string.format("▶ Play peaked at %.4f with the transport stopped", peak))
          -- The clip is two seconds of notes and a one-second tail: well after its end the track is silent.
          wait(math.max(0, 5.0 - (reaper.time_precise() - t_play)), function()
            peak_for(track, 1.0, function(after)
              data("after-clip-peak", string.format("%.6f", after))
              check("plays-once", after < SILENT,
                string.format("5 s after the click the track peaked at %.4f: the clip played once, from the top", after))
              click("option_first")
              wait_until(function()
                return logged('"event":"result"', '"game":5') and state_is('"phase":"answered"')
              end, 10, 0.2, function(judged)
                local _, line = logged('"event":"result"', '"game":5')
                check("stacks-judged", judged, judged and ("judged at once: " .. tostring(line))
                  or "no judged answer in the ear log")
                click("next")
                -- Lane EUI: an item is a one-question run, so the next question is a new run asking (the newest state was
                -- `answered` until the click).
                wait_until(function() return state_is('"phase":"asking"', '"game":5') end, 10, 0.2, function(moved)
                  check("stacks-next", moved, moved and "question 2 is asked" or "the run did not move on")
                  click("close_game")
                  wait_until(function() return state_is('"run":false') end, 10, 0.2, function(closed)
                    check("closed", closed, closed and "the run is gone" or "the run is still there")
                    click("spot")
                    local t_spot = reaper.time_precise()
                    wait_until(function()
                      return state_is('"phase":"asking"', '"game":1', '"clips":["A","B"')
                    end, 30, 0.2, function(spot)
                      check("spot-prepared", spot, spot
                        and string.format("Spot the change asks, with A and B, %.1f s after the click", reaper.time_precise() - t_spot)
                        or "no Spot the change question in the ear log")
                      if not spot then
                        shot("spot-not-prepared", true)
                        return done()
                      end
                      data("spot-prepare-s", string.format("%.2f", reaper.time_precise() - t_spot))
                      click("play_first")
                      peak_for(track, 1.0, function(a)
                        data("spot-a-peak", string.format("%.6f", a))
                        check("spot-a-sounds", a > SILENT, string.format("▶ A peaked at %.4f", a))
                        click("play_b")
                        -- Let A's fade and the meter's fall pass, then read B alone.
                        wait(0.4, function()
                          peak_for(track, 1.0, function(b)
                            data("spot-b-peak", string.format("%.6f", b))
                            check("spot-b-sounds", b > SILENT, string.format("▶ B, clicked while A sounded, peaked at %.4f", b))
                            click("stop_two")
                            wait(0.6, function()
                              peak_for(track, 0.8, function(off)
                                data("stopped-peak", string.format("%.6f", off))
                                check("stop-silences", off < SILENT, string.format("after ■ Stop the track peaked at %.4f", off))
                                click("option_first")
                                wait_until(function()
                                  return logged('"event":"result"', '"game":1') and state_is('"phase":"answered"')
                                end, 10, 0.2, function(spot_judged)
                                  local _, l = logged('"event":"result"', '"game":1')
                                  check("spot-judged", spot_judged, spot_judged and ("judged at once: " .. tostring(l))
                                    or "no judged answer in the ear log")
                                  if not spot_judged then shot("spot-not-judged", true) end
                                  done()
                                end)
                              end)
                            end)
                          end)
                        end)
                      end)
                    end)
                  end)
                end)
              end)
            end)
          end)
        end)
      end)
    end)
  end)
end)()
