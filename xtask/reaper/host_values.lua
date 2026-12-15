-- host-values (lane PLG): what REAPER holds and shows for the 8 macros after each way a patch reaches the plugin, and
-- what a later small move of a macro does. Every step logs the host's values (`TrackFX_GetParamNormalized` and the
-- formatted text of macro 1) before it dumps the plugin's state (`chunk-<tag>-hv-<step>.b64`, which the xtask decodes:
-- the saved `params` and the patch's own macro values); reading the state folds the host's values into the patch, so
-- the host values are always read first.
--
--   live:  P1 (ENTH_STATE_CHUNK_FILE, a starter, the patch alone: how the harness and the test host load a patch file)
--          is loaded as state; the project is saved (hv-<tag>-load.rpp, 32 short notes) for the xtask to render. Then
--          macro 1 is moved by +0.02 from what the host shows, as a hand or an envelope would, and the project is saved
--          again (hv-<tag>-touch.rpp). Then P2 (ENTH_HV_P2, a file) goes in through the shipped exchange library's
--          state_with: the instance's own parameters and P2's patch in one state, the way "enth: apply patch" does it,
--          in an undo block after a checkpoint; REAPER's undo and redo of it follow. The project is saved with P1 in
--          the instance (hv-<tag>-p1.rpp) for `enth rpp apply`, which the xtask runs between the phases.
--   rpp:   the copy `enth rpp apply` wrote (hv-<tag>-rpp.rpp: P1's instance with P2's patch) opened in a new process.
--   modes: an envelope on macro 1 (0.25 flat over 0-10 s), P1 loaded. In read mode and in each of REAPER's touch,
--          latch and write modes: the transport plays; 0.6 s in, P2 arrives as state (as an apply would); 0.8 s later
--          the transport stops; the envelope's points are counted and listed, the host's macro 1 read and the state
--          dumped (`hv-mode-<mode>-<what>`: the patch's macro 1 after the save's fold). Then, in the three writing
--          modes, the same with a script's move of macro 1 instead of the load (the control: does REAPER record a
--          value set from outside the plugin?). Finally, in read mode with the transport stopped, what the host shows
--          for macro 1 right after a load while the envelope holds 0.25.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local tag = os.getenv("ENTH_TAG")
local phase = os.getenv("ENTH_PHASE")
local NOTES, KEY = 32, 48
local MACRO_1, MACRO_2 = 0, 1
-- REAPER's track automation modes (`SetTrackAutomationMode`).
local MODES = { read = 1, touch = 2, write = 3, latch = 4 }

local function slurp(path)
  local f = assert(io.open(path, "rb"))
  local text = f:read("a")
  f:close()
  return text
end

-- The 8 macros as the host shows them, as one data line `hv-<step>-host` ("v1,...,v8"), and macro 1's text.
local function host(step, track, fx)
  local v = {}
  for i = 0, 7 do v[#v + 1] = string.format("%.6f", norm(track, fx, i)) end
  data("hv-" .. step .. "-host", table.concat(v, ","))
  local _, text = reaper.TrackFX_GetFormattedParamValue(track, fx, MACRO_1, "")
  data("hv-" .. step .. "-text", text)
  return tonumber(v[1])
end

-- Host values first (reading the state folds them), then the state.
local function snapshot(step, track, fx)
  local m1 = host(step, track, fx)
  dump_chunk("hv-" .. step, track, fx)
  return m1
end

local function notes(track)
  local item = reaper.CreateNewMIDIItemInProj(track, 0, NOTES * 0.125 + 0.1, false)
  local take = reaper.GetActiveTake(item)
  local function ppq(s) return reaper.MIDI_GetPPQPosFromProjTime(take, s) end
  for i = 0, NOTES - 1 do
    reaper.MIDI_InsertNote(take, false, false, ppq(i * 0.125), ppq(i * 0.125 + 0.11), 0, KEY, 100, true)
  end
  reaper.MIDI_Sort(take)
end

local function save(name, render)
  if render then
    reaper.GetSetProjectInfo_String(0, "RENDER_FILE", OUT, true)
    reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", "render-" .. name, true)
    reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "evaw", true)
    reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
    reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
    reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
  end
  local path = OUT .. "/" .. name .. ".rpp"
  reaper.Main_SaveProjectEx(0, path, 0)
  check("saved-" .. name, reaper.file_exists(path), path)
end

-- The patch's name (its first `"name"`: `meta.name` comes before every module and macro), whatever the text's layout:
-- the plugin saves the patch in its own canonical form, not the bytes it was given.
local function name_of(text)
  return text and text:match('"name"%s*:%s*"([^"]*)"')
end

local function holds(track, fx, text)
  local st = X.read(track, fx)
  return st ~= nil and name_of(st.patch) ~= nil and name_of(st.patch) == name_of(text)
end

-- Runs `steps` in order; each takes `next`.
local function run(steps)
  local i = 0
  local function go()
    i = i + 1
    if i > #steps then return finish() end
    safe(steps[i])(go)
  end
  go()
end

local p1 = slurp(os.getenv("ENTH_HV_P1"))
local p2 = slurp(os.getenv("ENTH_HV_P2"))

if phase == "live" then
  local track, fx
  run({
    function(next)
      track, fx = new_project_with_fx()
      if fx < 0 then return finish() end
      notes(track)
      host("fresh", track, fx)
      -- (a) a state load: the patch alone (the parameters keep what they had).
      inject_state(track, fx)
      wait_until(function() return holds(track, fx, p1) end, 4, 0.1, function(ok)
        check("p1-loaded", ok, "the instance holds P1")
        wait(0.5, next) -- a moment for a host that re-reads values later
      end)
    end,
    function(next)
      snapshot("a-load", track, fx)
      save("hv-" .. tag .. "-load", true)
      -- A small move from where the host shows macro 1, as a hand on REAPER's knob or an envelope would make it.
      local shown = norm(track, fx, MACRO_1)
      data("hv-a-touch-to", string.format("%.6f", shown + 0.02))
      reaper.TrackFX_SetParamNormalized(track, fx, MACRO_1, shown + 0.02)
      wait_until(function() return math.abs(norm(track, fx, MACRO_1) - (shown + 0.02)) < 1e-4 end, 4, 0.1, function(ok)
        check("touch-taken", ok, string.format("macro 1 = %.4f", norm(track, fx, MACRO_1)))
        wait(0.3, next)
      end)
    end,
    function(next)
      snapshot("a-touch", track, fx)
      save("hv-" .. tag .. "-touch", true)
      save("hv-" .. tag .. "-p1", false)
      -- (b) the live apply: the instance's own parameters with P2's patch, after a checkpoint, as one undo point.
      local st = X.read(track, fx)
      reaper.Undo_BeginBlock2(0)
      reaper.Undo_EndBlock2(0, X.UNDO_CHECKPOINT, X.UNDO_STATE_FX)
      reaper.Undo_BeginBlock2(0)
      local ok = reaper.TrackFX_SetNamedConfigParm(track, fx, st.key, X.state_with(st, p2))
      reaper.Undo_EndBlock2(0, X.UNDO_NAME, X.UNDO_STATE_FX)
      check("apply-accepted", ok, "TrackFX_SetNamedConfigParm")
      wait_until(function() return holds(track, fx, p2) end, 4, 0.1, function(took)
        check("p2-applied", took, "the instance holds P2")
        wait(0.5, next)
      end)
    end,
    function(next)
      snapshot("b-apply", track, fx)
      -- (d) REAPER's undo of the apply, then its redo.
      reaper.Undo_DoUndo2(0)
      wait_until(function() return not holds(track, fx, p2) end, 4, 0.1, function(undone)
        check("undo-apply", undone, "the instance no longer holds P2")
        wait(0.5, next)
      end)
    end,
    function(next)
      snapshot("d-undo", track, fx)
      reaper.Undo_DoRedo2(0)
      wait_until(function() return holds(track, fx, p2) end, 4, 0.1, function(redone)
        check("redo-apply", redone, "the instance holds P2 again")
        wait(0.5, next)
      end)
    end,
    function(next)
      snapshot("d-redo", track, fx)
      -- A small move of macro 2 after the apply.
      local shown = norm(track, fx, MACRO_2)
      data("hv-b-touch-to", string.format("%.6f", shown + 0.02))
      reaper.TrackFX_SetParamNormalized(track, fx, MACRO_2, shown + 0.02)
      wait_until(function() return math.abs(norm(track, fx, MACRO_2) - (shown + 0.02)) < 1e-4 end, 4, 0.1, function()
        wait(0.3, next)
      end)
    end,
    function(next)
      snapshot("b-touch", track, fx)
      next()
    end,
  })
elseif phase == "rpp" then
  run({
    function(next)
      reaper.Main_openProject("noprompt:" .. OUT .. "/hv-" .. tag .. "-rpp.rpp")
      wait(1.5, next)
    end,
    function(next)
      local track = reaper.GetTrack(0, 0)
      check("rpp-opened", track ~= nil and reaper.TrackFX_GetCount(track) == 1, "one enth on track 1")
      if not track then return finish() end
      check("rpp-holds-p2", holds(track, 0, p2), "the copy's instance holds P2")
      snapshot("rpp", track, 0)
      next()
    end,
  })
elseif phase == "modes" then
  local track, fx, env
  local function points()
    local list = {}
    for i = 0, reaper.CountEnvelopePoints(env) - 1 do
      local _, t, v = reaper.GetEnvelopePoint(env, i)
      list[#list + 1] = string.format("%.2f:%.3f", t, v)
    end
    return #list, table.concat(list, " ")
  end
  local function fresh_envelope()
    reaper.DeleteEnvelopePointRange(env, -1, 1000)
    reaper.InsertEnvelopePoint(env, 0, 0.25, 0, 0, false, true)
    reaper.InsertEnvelopePoint(env, 10, 0.25, 0, 0, false, true)
    reaper.Envelope_SortPoints(env)
  end
  -- One pass: reset the envelope and the patch, set the mode, play, act 0.6 s in, stop 0.8 s later, list the points.
  local function pass(mode, what, act)
    return function(next)
      reaper.SetTrackAutomationMode(track, MODES.read)
      fresh_envelope()
      inject_state(track, fx)
      wait_until(function() return holds(track, fx, p1) end, 4, 0.1, function()
        reaper.SetEditCurPos(0, false, false)
        reaper.SetTrackAutomationMode(track, MODES[mode])
        -- A moment before the transport starts: right after the project is built, REAPER ignores a play (the first
        -- pass's transport stayed at 0 when it started at once).
        wait(1.0, function()
          reaper.OnPlayButton()
          wait(0.6, function()
            act()
            wait(0.8, function()
              data("hv-mode-" .. mode .. "-" .. what .. "-played", string.format("%.2f", reaper.GetPlayPosition()))
              reaper.OnStopButton()
              reaper.SetTrackAutomationMode(track, MODES.read)
              wait(0.3, function()
                local n, list = points()
                data("hv-mode-" .. mode .. "-" .. what, n .. " points: " .. list)
                data("hv-mode-" .. mode .. "-" .. what .. "-host", string.format("%.6f", norm(track, fx, MACRO_1)))
                dump_chunk("hv-mode-" .. mode .. "-" .. what, track, fx)
                next()
              end)
            end)
          end)
        end)
      end)
    end
  end
  local function load_p2()
    local st = X.read(track, fx)
    reaper.TrackFX_SetNamedConfigParm(track, fx, st.key, X.state_with(st, p2))
  end
  local function script_move() reaper.TrackFX_SetParamNormalized(track, fx, MACRO_1, 0.9) end
  local steps = {
    function(next)
      track, fx = new_project_with_fx()
      if fx < 0 then return finish() end
      notes(track)
      env = reaper.GetFXEnvelope(track, fx, MACRO_1, true)
      local _, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
      data("hv-envelope-arm", chunk:match("ARM %d") or "?")
      reaper.SetEnvelopeStateChunk(env, (chunk:gsub("ARM %d", "ARM 1")), false)
      fresh_envelope()
      next()
    end,
  }
  -- Read mode first: the envelope (flat at 0.25) plays while P2 arrives; what does the host show after it, and what
  -- does the patch hold once the state is read (a save folds what the host changed)?
  steps[#steps + 1] = pass("read", "load", load_p2)
  for _, mode in ipairs({ "touch", "latch", "write" }) do
    steps[#steps + 1] = pass(mode, "load", load_p2)
    steps[#steps + 1] = pass(mode, "script", script_move)
  end
  -- Read mode, stopped: the envelope holds 0.25 at the cursor; a load arrives; what does the host show?
  steps[#steps + 1] = function(next)
    reaper.SetTrackAutomationMode(track, MODES.read)
    fresh_envelope()
    inject_state(track, fx)
    wait_until(function() return holds(track, fx, p1) end, 4, 0.1, function()
      reaper.SetEditCurPos(1.0, false, false)
      wait(0.5, function()
        data("hv-read-before", string.format("%.6f", norm(track, fx, MACRO_1)))
        load_p2()
        wait_until(function() return holds(track, fx, p2) end, 4, 0.1, function()
          data("hv-read-after-load", string.format("%.6f", norm(track, fx, MACRO_1)))
          wait(1.0, function()
            data("hv-read-after-1s", string.format("%.6f", norm(track, fx, MACRO_1)))
            dump_chunk("hv-read", track, fx)
            save("hv-" .. tag .. "-read", true)
            next()
          end)
        end)
      end)
    end)
  end
  run(steps)
end
