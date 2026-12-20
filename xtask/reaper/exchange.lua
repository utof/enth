-- patch-exchange (lane PRF): the live half of the patch exchange, `scripts/reaper/enth_exchange.lua` (the library the
-- shipped "enth: export patch" and "enth: apply patch" scripts use), on one enth instance with a macro 1 envelope and
-- a MIDI item; the xtask runs the `.rpp` half (`enth rpp export|apply`) between the phases and renders the projects.
--
--   build:  patch A (ENTH_STATE_CHUNK_FILE) loaded, macro 1 automated (0 until 2 s, up to 1 at 2.5 s: A and B route
--           macro 1 to osc1's level at -100 %, so the notes after 2.5 s are silent), 32 short A3 notes; saved as
--           exchange-<tag>-a.rpp. Export: the exported text is A exactly. A host move of macro 2 changes the
--           fingerprint, so an apply then is refused and changes nothing; macro 2 back to 0 gives A's fingerprint
--           again. Apply B (ENTH_EXCHANGE_B, a fifth up): the plugin holds B, the step is one undo point named
--           "enth: apply patch" (above a checkpoint holding A), the envelope is still there; saved as exchange-<tag>-live.rpp. Undo gives A back,
--           redo B. Then the shipped actions themselves: "enth: export patch" writes B to the exchange folder, and
--           "enth: apply patch" applies A from the edited file as one undo point.
--           Lane EXC, last: the edit cursor. At 0 s the instance holds A; an envelope on slot 2 is an edit (the
--           fingerprint changes); moving the cursor to 3 s changes the saved patch text (macro 1 and osc1.pw take the
--           envelopes' values there: scheme 1's fingerprint changed) and not the fingerprint; saved at both
--           positions (exchange-<tag>-cursor0.rpp, -cursor3.rpp); a hand move of the automated macro 1 is not
--           counted; an export record with a scheme-1 fingerprint is refused.
--           Lane FXA, after the shipped actions: F1 (a musician's move after an apply refuses the next apply; an
--           export and a candidate rebuilt from it go in) and F2 (a candidate with a module kind the plugin does not
--           know is reported as not loaded, the state and the record say so, one undo restores A).
--   automate (lane FXA, F6): "enth: write automation" with two plans in two folders: it names the one it used, its
--           age and performance, and the other; a plan is used once; a plan for a changed patch is refused.
--   watch (lane FXA, F12): what the apply action's watch costs per edit on the largest patch the plugin takes.
--   container (lane FXA, for FXB's F3): REAPER's own save of an enth inside an FX container.
--   refused (lane HRN; review 8, F1): an apply that a Recreate round open in the instance refuses (a patch with
--           experimental modules): the apply action says the round's patch plays on, the state keeps the round's
--           patch, the state and the record say `experimental_refused` and name the refused text, the patch file
--           keeps the agent's patch; the project saved then (exchange-<tag>-refused.rpp) reopens with the round and
--           its patch; one undo takes the flag back and the round stays.
--   reopen: exchange-<tag>-live.rpp in a new process holds B with its envelope; so does the copy `enth rpp apply`
--           wrote (exchange-<tag>-cli.rpp), with its MIDI.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local tag = os.getenv("ENTH_TAG")
local phase = os.getenv("ENTH_PHASE")
local MACRO_1, MACRO_2 = 0, 1
local NOTES = 32

local function slurp(path)
  local f = assert(io.open(path, "rb"))
  local text = f:read("a")
  f:close()
  return text
end

local function render_to(name)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", OUT, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", name, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "evaw", true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
end

local function envelope_points(track, fx)
  local env = reaper.GetFXEnvelope(track, fx, MACRO_1, false)
  return env and reaper.CountEnvelopePoints(env) or 0
end

-- The shared fingerprint vectors (xtask/reaper/fingerprint-vectors.json, which the CLI's unit test reads too): the
-- library must give every case's normalised text and fingerprint.
local function vector_checks()
  local text = slurp(os.getenv("ENTH_LUA_DIR") .. "/fingerprint-vectors.json")
  local cases = X.json_member(text, 1, "cases")
  local n, bad = 0, {}
  while true do
    local es = X.json_element(text, cases, n)
    if not es then break end
    local function str(key)
      local vs, ve = X.json_member(text, es, key)
      return X.json_unescape(text:sub(vs + 1, ve - 2))
    end
    local driven, ds = {}, X.json_member(text, es, "driven")
    while true do
      local vs, ve = X.json_element(text, ds, #driven)
      if not vs then break end
      driven[#driven + 1] = math.tointeger(tonumber(text:sub(vs, ve - 1)))
    end
    local patch = str("patch")
    local got = X.fingerprint(patch, driven)
    if X.host_normalised(patch, driven) ~= str("normalised") or got ~= str("fingerprint") then
      bad[#bad + 1] = str("what") .. " gave " .. got
    end
    n = n + 1
  end
  check("fingerprint-vectors", n == 6 and #bad == 0, n .. " cases, the same as the CLI's; " .. table.concat(bad, "; "))
end

-- The library's pure parts, against the CLI's numbers (crates/enth-cli/src/rpp.rs).
local function pure_checks()
  check("fnv-vectors", X.fnv1a64("") == "fnv1a64:cbf29ce484222325" and X.fnv1a64("a") == "fnv1a64:af63dc4c8601ec8c"
    and X.fnv1a64("foobar") == "fnv1a64:85944171f73967e8", X.fnv1a64("foobar"))
  vector_checks()
  check("scheme-names", X.fingerprint_scheme("fp2:85944171f73967e8") == 2 and X.fingerprint_scheme("fnv1a64:85944171f73967e8") == 1
    and X.fingerprint_scheme("fp2:85944171") == nil and X.fingerprint_scheme(nil) == nil, "fp2: is 2, fnv1a64: is 1")
  local ok = true
  for len = 0, 40 do
    local s = {}
    for i = 1, len do s[i] = string.char((i * 37 + 11) % 256) end
    s = table.concat(s)
    ok = ok and X.b64_decode(X.b64_encode(s)) == s
  end
  check("base64-round-trip", ok, "lengths 0 to 40")
  local text = 'a "quoted" \\ line\nwith\ttabs, \1 a control and caf\195\169'
  check("json-escape-round-trip", X.json_unescape(X.json_escape(text)) == text and X.json_unescape("\\u00e9\\ud83d\\ude00") == "\195\169\240\159\152\128",
    X.json_escape(text))
end

-- One of the shipped entry scripts, run as REAPER runs an action: its folder from `get_action_context`, its messages
-- (console in REAPER) kept in `said`, which the apply script's deferred poll keeps filling.
local function run_entry(name)
  local scripts = os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper"
  local said = {}
  local real_ctx = reaper.get_action_context
  reaper.get_action_context = function() return false, scripts .. "/" .. name, 0, 0, 0, 0, 0 end
  reaper.ShowConsoleMsg = function(m) said[#said + 1] = m end
  local chunk, err = loadfile(scripts .. "/" .. name)
  check("compiles-" .. name, chunk ~= nil, err or name)
  if chunk then
    local ok, e = pcall(chunk)
    if not ok then said[#said + 1] = "error: " .. tostring(e) end
  end
  reaper.get_action_context = real_ctx
  return said
end

-- Lane EXC: the edit cursor over automated parameters. REAPER puts each active envelope's value at the edit cursor
-- into the instance and the plugin saves it into the patch, so the patch text moves with the cursor (what scheme 1's
-- fingerprint counted, lane CAP's finding); the fingerprint must not. Saves exchange-<tag>-cursor0.rpp and -cursor3.rpp
-- for the CLI's half (xtask/src/reaper/exchange.rs).
local SLOT_2 = 9 -- the host parameter of slot 2 (osc1's pulse width in A and B, which a sine ignores)
-- Macro 1's value and osc1's pulse width as the patch text holds them.
local function host_values(patch)
  return patch:match('"macros":%[{"value":([^,}]*)'), patch:match('"pw":([^,}]*)')
end
-- The instance holds the envelopes' values at `t` (0 or 3 s): macro 1 0 then 1 (0 until 2 s, 1 from 2.5 s), slot 2
-- 0.25 then 0.75 (osc1.pw 27.5 then 72.5 %). The plugin folds a host value into the text it saves a little after
-- REAPER sets it, so the phase waits for these, not for the first change.
local function holds(track, fx, t)
  local m1, pw = host_values(X.read(track, fx).patch)
  if t == 0 then return m1 == "0.0" and pw == "27.5" end
  return m1 == "1.0" and pw == "72.5"
end
local function cursor_phase(track, fx, dir, a_text, done_fn)
  reaper.SetEditCurPos(0, false, false)
  wait_until(function() local s = X.read(track, fx); return s and s.patch == a_text end, 4, 0.1, function(at_a)
    local st_a = X.read(track, fx)
    check("cursor-0-holds-a", at_a and table.concat(st_a.driven, ",") == "0",
      "driven " .. table.concat(st_a.driven, ",") .. ", " .. st_a.fingerprint)
    -- A new envelope (slot 2: 0.25 at 0 s, 0.75 at 3 s) makes a parameter host-driven: that is an edit.
    local env = reaper.GetFXEnvelope(track, fx, SLOT_2, true)
    reaper.InsertEnvelopePoint(env, 0, 0.25, 0, 0, false, true)
    reaper.InsertEnvelopePoint(env, 3, 0.75, 0, 0, false, true)
    reaper.Envelope_SortPoints(env)
    wait_until(function() return X.read(track, fx).fingerprint ~= st_a.fingerprint and holds(track, fx, 0) end, 4, 0.1,
      function(edited)
      local st0 = X.read(track, fx)
      check("new-envelope-is-an-edit", edited and table.concat(st0.driven, ",") == "0,9",
        st_a.fingerprint .. " -> " .. st0.fingerprint .. ", driven " .. table.concat(st0.driven, ",")
          .. string.format(", at 0 s macro 1 %s and osc1.pw %s", host_values(st0.patch)))
      data("cursor0-fingerprint", st0.fingerprint)
      data("cursor0-scheme1", X.fnv1a64(st0.patch))
      reaper.Main_SaveProjectEx(0, OUT .. "/exchange-" .. tag .. "-cursor0.rpp", 0)
      local t0 = reaper.time_precise()
      reaper.SetEditCurPos(3.0, false, false)
      wait_until(function() return holds(track, fx, 3) end, 4, 0.1, function(moved)
        local st3 = X.read(track, fx)
        data("cursor-push-s", string.format("%.2f", reaper.time_precise() - t0))
        local m1, pw = host_values(st3.patch)
        check("cursor-moves-the-patch-text", moved and X.fnv1a64(st3.patch) ~= X.fnv1a64(st0.patch),
          string.format("at 3 s macro 1 is %s and osc1.pw %s; scheme 1 %s -> %s", tostring(m1), tostring(pw),
            X.fnv1a64(st0.patch), X.fnv1a64(st3.patch)))
        check("cursor-keeps-the-fingerprint", st3.fingerprint == st0.fingerprint, st0.fingerprint .. " / " .. st3.fingerprint)
        data("cursor3-scheme1", X.fnv1a64(st3.patch))
        reaper.Main_SaveProjectEx(0, OUT .. "/exchange-" .. tag .. "-cursor3.rpp", 0)
        -- Moving an automated macro by hand is not counted (documented: the envelope sets it again when it plays).
        reaper.TrackFX_SetParamNormalized(track, fx, MACRO_1, 0.3)
        wait(0.5, function()
          local st_m = X.read(track, fx)
          check("automated-move-not-counted", st_m.fingerprint == st0.fingerprint,
            "macro 1 set to 0.3 by hand: " .. st_m.fingerprint)
          -- An export by an older enth (scheme 1) is refused as another scheme, and nothing is written.
          local rec = dir .. "/" .. X.id(track, fx) .. ".exchange.json"
          assert(io.open(rec, "wb")):write('{"schema":"enth.exchange/1","fingerprint":"' .. X.fnv1a64(st_m.patch) .. '"}\n'):close()
          local undo_before = reaper.Undo_CanUndo2(0)
          local applied, why = X.apply_from(dir, track, fx, false)
          check("old-scheme-refused", applied == nil and why and why:find("scheme 1", 1, true) ~= nil
            and reaper.Undo_CanUndo2(0) == undo_before, tostring(why))
          done_fn()
        end)
      end)
    end)
  end)
end

-- Lane FXA (review F1): after a live apply, a change the musician makes in REAPER must stop the next apply. The
-- apply action leaves a watch running that rewrites the record when the project changes; the next apply must still
-- see that the instance is no longer what the agent's candidate was built on. Then the way on: export again, and the
-- candidate built on that export goes in. Ends with the instance holding A, macro 2 at 0.
local function f1_phase(track, fx, dir, a_text, b_text, done_fn)
  local id = X.id(track, fx)
  local rec_path, patch_path = dir .. "/" .. id .. ".exchange.json", dir .. "/" .. id .. ".patch.json"
  local applied_fp = X.read(track, fx).fingerprint
  -- The musician moves macro 2 (no envelope drives it) after the apply; REAPER records it as an undo point.
  reaper.TrackFX_SetParamNormalized(track, fx, MACRO_2, 0.7)
  reaper.Undo_OnStateChange("enth test: macro 2 moved")
  wait(2.5, function()
    local moved = X.read(track, fx)
    local rec = slurp(rec_path)
    data("f1-record-after-change", rec:gsub("\n", ""))
    check("f1-watch-follows-the-change", moved.fingerprint ~= applied_fp
      and rec:find('"event":"changed"', 1, true) ~= nil
      and rec:find('"fingerprint":"' .. moved.fingerprint .. '"', 1, true) ~= nil,
      applied_fp .. " -> " .. moved.fingerprint .. "; " .. rec:gsub("\n", ""))
    -- The agent's next candidate (built on the applied patch, A) is dropped in, and apply runs.
    assert(io.open(patch_path, "wb")):write(b_text):close()
    local undo_before = reaper.Undo_CanUndo2(0)
    local applied, why = X.apply_from(dir, track, fx, false)
    check("f1-change-after-apply-refused", applied == nil and why ~= nil and why:find("stale", 1, true) ~= nil
      and reaper.Undo_CanUndo2(0) == undo_before,
      applied and ("APPLIED over the musician's move: " .. applied.before .. " -> " .. applied.wrote) or tostring(why))
    data("f1-refusal", tostring(why))
    local function then_on(fn)
      if not applied then return fn() end
      -- The unchanged code wrote B over the move: take it back, so the scenario goes on from where it would.
      wait_until(function() return X.finish_apply(track, fx, applied) end, 4, 0.1, function()
        reaper.Undo_DoUndo2(0)
        wait_until(function() return X.read(track, fx).fingerprint == moved.fingerprint end, 4, 0.1, function() fn() end)
      end)
    end
    then_on(function()
      -- The way on: export again (a new base), the candidate rebuilt on that export, apply.
      local exported = X.export_to(dir, track, fx)
      local base_text = slurp(exported.patch_file)
      local rebuilt = base_text:gsub('"semi":0%.0', '"semi":7.0', 1)
      assert(io.open(patch_path, "wb")):write(rebuilt):close()
      local again, why2 = X.apply_from(dir, track, fx, false)
      check("f1-apply-after-export-accepted", again ~= nil, tostring(why2))
      wait_until(function() return again ~= nil and X.finish_apply(track, fx, again) end, 4, 0.1, function(took)
        local now = X.read(track, fx)
        -- The rebuilt candidate came from the export after the move, so the move is in it.
        check("f1-rebuilt-candidate-keeps-the-change", took and now.patch == rebuilt and rebuilt ~= base_text
          and base_text ~= a_text, string.format("%s: took %s, holds the rebuilt text %s, the export after the move "
            .. "differs from A %s; export %s, moved %s", now.fingerprint, tostring(took), tostring(now.patch == rebuilt),
            tostring(base_text ~= a_text), exported.fingerprint, moved.fingerprint))
        reaper.Undo_DoUndo2(0)
        wait_until(function() return X.read(track, fx).fingerprint == moved.fingerprint end, 4, 0.1, function()
          reaper.TrackFX_SetParamNormalized(track, fx, MACRO_2, 0.0)
          wait_until(function() return X.read(track, fx).patch == a_text end, 4, 0.1, function(back)
            check("f1-back-to-a", back, X.read(track, fx).fingerprint)
            done_fn()
          end)
        end)
      end)
    end)
  end)
end

-- Lane FXA (review F2): a candidate this plugin build cannot load (A with osc1's kind unknown to it, as a kind added in
-- a newer enth looks to an older plugin). The apply action must not say it applied: the plugin plays its init patch.
-- Its saved state says so; one Edit > Undo brings A back.
local function f2_phase(track, fx, dir, a_text, done_fn)
  local bad = a_text:gsub('"kind":"osc"', '"kind":"nope"', 1)
  X.export_to(dir, track, fx)
  local file = dir .. "/" .. X.id(track, fx) .. ".patch.json"
  assert(io.open(file, "wb")):write(bad):close()
  local said = run_entry("enth_apply_patch.lua")
  local function words() return (table.concat(said):gsub("\n", " | ")) end
  wait_until(function()
    local t = words()
    return t:find("enth: applied", 1, true) ~= nil or t:find("not applied", 1, true) ~= nil
      or t:find("did not take", 1, true) ~= nil
  end, 6, 0.1, function()
    local st = X.read(track, fx)
    data("f2-said", words())
    data("f2-enth-field", st.enth)
    check("f2-unloadable-not-reported-applied", words():find("enth: applied", 1, true) == nil
      and words():find("could not load", 1, true) ~= nil and words():find("Edit > Undo", 1, true) ~= nil, words())
    check("f2-state-says-not-loaded", st.enth:find('"patch_unloaded"', 1, true) ~= nil
      and st.enth:find("unknown_kind", 1, true) ~= nil, st.enth)
    local rec = slurp(dir .. "/" .. X.id(track, fx) .. ".exchange.json")
    check("f2-record-says-not-loaded", rec:find('"event":"not_loaded"', 1, true) ~= nil
      and rec:find('"not_loaded":{', 1, true) ~= nil, (rec:gsub("\n", "")))
    reaper.Undo_DoUndo2(0)
    wait_until(function() return X.read(track, fx).patch == a_text end, 4, 0.1, function(back)
      local now = X.read(track, fx)
      check("f2-undo-restores", back and now.enth:find("patch_unloaded", 1, true) == nil, now.fingerprint .. " " .. now.enth)
      done_fn()
    end)
  end)
end

local function build()
  pure_checks()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(track, fx)
  local a_text = slurp(os.getenv("ENTH_EXCHANGE_A"))
  local b_text = slurp(os.getenv("ENTH_EXCHANGE_B"))
  local env = reaper.GetFXEnvelope(track, fx, MACRO_1, true)
  for _, p in ipairs({ { 0, 0 }, { 2, 0 }, { 2.5, 1 } }) do reaper.InsertEnvelopePoint(env, p[1], p[2], 0, 0, false, true) end
  reaper.Envelope_SortPoints(env)
  local item = reaper.CreateNewMIDIItemInProj(track, 0, 4.1, false)
  local take = reaper.GetActiveTake(item)
  local function ppq(s) return reaper.MIDI_GetPPQPosFromProjTime(take, s) end
  for i = 0, NOTES - 1 do
    reaper.MIDI_InsertNote(take, false, false, ppq(i * 0.125), ppq(i * 0.125 + 0.11), 0, 57, 100, true)
  end
  reaper.MIDI_Sort(take)
  check("identified", X.format_of(track, fx) == (tag == "clap" and "CLAP" or "VST3"), tostring(X.format_of(track, fx)))
  reaper.SetOnlyTrackSelected(track)
  local st, sf = X.selected()
  check("selected", st == track and sf == fx, "the selected track's enth instance")

  local dir = OUT .. "/exchange-" .. tag
  reaper.RecursiveCreateDirectory(dir, 0)
  wait_until(function() local s = X.read(track, fx); return s and s.patch == a_text end, 4, 0.1, function(loaded)
    check("a-loaded", loaded, "the plugin holds A")
    render_to("render-exchange-" .. tag .. "-a")
    reaper.Main_SaveProjectEx(0, OUT .. "/exchange-" .. tag .. "-a.rpp", 0)
    local done, why = X.export_to(dir, track, fx)
    local exported = done and slurp(done.patch_file) or ""
    check("export-equals-injected", exported == a_text, done and done.patch_file or why)
    -- Scheme 2: macro 1's envelope makes it host-driven, so its value is left out.
    check("export-fingerprint", done and done.fingerprint == X.fingerprint(a_text, { MACRO_1 }), done and done.fingerprint or why)
    data("live-fingerprint-a", done and done.fingerprint or "")
    -- The owner moves macro 2 in REAPER: the saved patch changes, so the export is stale.
    reaper.TrackFX_SetParamNormalized(track, fx, MACRO_2, 0.7)
    wait_until(function() local s = X.read(track, fx); return s and s.fingerprint ~= done.fingerprint end, 4, 0.1, function(moved)
      check("host-move-changes-fingerprint", moved, X.read(track, fx).fingerprint)
      -- The agent's candidate replaces the exported file.
      assert(io.open(done.patch_file, "wb")):write(b_text):close()
      local before = X.read(track, fx).fingerprint
      local undo_before = reaper.Undo_CanUndo2(0)
      local applied, refusal = X.apply_from(dir, track, fx, false)
      check("stale-refused", applied == nil and refusal and refusal:find("stale fingerprint", 1, true) ~= nil
        and X.read(track, fx).fingerprint == before and reaper.Undo_CanUndo2(0) == undo_before, tostring(refusal))
      reaper.TrackFX_SetParamNormalized(track, fx, MACRO_2, 0.0)
      wait_until(function() return X.read(track, fx).fingerprint == done.fingerprint end, 4, 0.1, function(back)
        check("fingerprint-is-the-content", back, "macro 2 back at 0 gives A's fingerprint again")
        local result, why2 = X.apply_from(dir, track, fx, false)
        check("apply-accepted", result ~= nil, tostring(why2))
        if not result then return finish() end
        check("one-undo-point", reaper.Undo_CanUndo2(0) == X.UNDO_NAME, tostring(reaper.Undo_CanUndo2(0)))
        wait_until(function() return X.finish_apply(track, fx, result) end, 4, 0.1, function(took)
          local now = X.read(track, fx)
          check("apply-takes-patch", took and now.patch == b_text, now.fingerprint)
          local rec = slurp(result.base .. ".exchange.json")
          -- Lane EXC: the record says what was applied (enth.exchange/3 since lane ENV), so `enth rpp check --exchange` can use it.
          check("record-updated", rec:find('"fingerprint":"' .. now.fingerprint .. '"', 1, true) ~= nil
            and rec:find('"schema":"enth.exchange/3"', 1, true) ~= nil and rec:find('"event":"apply"', 1, true) ~= nil
            and rec:find('"applied":{"wrote":"' .. result.wrote .. '","before":"' .. result.before .. '","exact":true,"forced":false}', 1, true) ~= nil
            and rec:find('"host_params":[0]', 1, true) ~= nil, rec)
          data("live-fingerprint-b", now.fingerprint)
          check("envelope-kept-live", envelope_points(track, fx) == 3, envelope_points(track, fx) .. " points")
          render_to("render-exchange-" .. tag .. "-live")
          reaper.Main_SaveProjectEx(0, OUT .. "/exchange-" .. tag .. "-live.rpp", 0)
          reaper.Undo_DoUndo2(0)
          wait_until(function() return X.read(track, fx).patch == a_text end, 4, 0.1, function(undone)
            local now2 = X.read(track, fx)
            check("undo-restores", undone, now2.fingerprint .. " " .. (now2.patch:match('"name"%s*:%s*"([^"]*)"') or "?"))
            check("undo-checkpoint-below", reaper.Undo_CanUndo2(0) == X.UNDO_CHECKPOINT and reaper.Undo_CanRedo2(0) == X.UNDO_NAME,
              tostring(reaper.Undo_CanUndo2(0)) .. " / redo " .. tostring(reaper.Undo_CanRedo2(0)))
            reaper.Undo_DoRedo2(0)
            wait_until(function() return X.read(track, fx).patch == b_text end, 4, 0.1, function(redone)
              check("redo-applies", redone, X.read(track, fx).fingerprint)
              -- The two actions the owner runs: export (B, the instance's patch now), then apply A from the edited file.
              reaper.SetExtState("enth", "exchange_dir", dir, false)
              local said = run_entry("enth_export_patch.lua")
              local file = dir .. "/" .. X.id(track, fx) .. ".patch.json"
              local text = (table.concat(said):gsub("\n", " "))
              check("action-export", slurp(file) == b_text and text:find("enth: exported", 1, true) ~= nil, text)
              assert(io.open(file, "wb")):write(a_text):close()
              local said2 = run_entry("enth_apply_patch.lua")
              wait_until(function()
                return X.read(track, fx).patch == a_text and table.concat(said2):find("enth: applied", 1, true) ~= nil
              end, 4, 0.1, function(applied)
                check("action-apply", applied and reaper.Undo_CanUndo2(0) == X.UNDO_NAME,
                  (table.concat(said2):gsub("\n", " ")) .. " / undo " .. tostring(reaper.Undo_CanUndo2(0)))
                f1_phase(track, fx, dir, a_text, b_text, function()
                  f2_phase(track, fx, dir, a_text, function() cursor_phase(track, fx, dir, a_text, finish) end)
                end)
              end)
            end)
          end)
        end)
      end)
    end)
  end)
end

local function reopen()
  local b_text = slurp(os.getenv("ENTH_EXCHANGE_B"))
  for _, which in ipairs({ "live", "cli" }) do
    local path = OUT .. "/exchange-" .. tag .. "-" .. which .. ".rpp"
    if not reaper.file_exists(path) then
      check(which .. "-project", false, path .. " is missing")
    else
      reaper.Main_openProject("noprompt:" .. path)
      local track = reaper.GetTrack(0, 0)
      local st = track and X.read(track, 0)
      check(which .. "-reopen-holds-b", st ~= nil and st.patch == b_text, st and st.fingerprint or "no instance")
      check(which .. "-reopen-envelope", track ~= nil and envelope_points(track, 0) == 3,
        (track and envelope_points(track, 0) or 0) .. " points on macro 1")
      local item = track and reaper.GetMediaItem(0, 0)
      local _, notes = 0, 0
      if item then _, notes = reaper.MIDI_CountEvts(reaper.GetActiveTake(item)) end
      check(which .. "-reopen-midi", notes == NOTES, notes .. " notes")
    end
  end
  finish()
end

-- Lane FXA (review F6): "enth: write automation" and the plans `enth rpp automate --live` wrote. The xtask copied the
-- build phase's project into a folder of its own (ENTH_AUTO_PROJECT) and wrote plan 1 (perf-1) into the folder the
-- ExtState names (ENTH_AUTO_EXT: the sandbox guide's setting), then plan 2 (perf-2) without --exchange-dir, beside the
-- project. The action reads the ExtState folder. It must say which plan it used, how old it is and the performance it
-- came from; a plan it wrote is used up (a second run says so); a plan made for another patch is refused.
local MACRO_3 = 2
local function automate()
  local project, ext = os.getenv("ENTH_AUTO_PROJECT"), os.getenv("ENTH_AUTO_EXT")
  reaper.SetExtState("enth", "exchange_dir", ext, false)
  reaper.Main_openProject("noprompt:" .. project)
  local track = reaper.GetTrack(0, 0)
  if not track then
    check("f6-project", false, project)
    return finish()
  end
  reaper.SetOnlyTrackSelected(track)
  wait_until(function() return X.read(track, 0) ~= nil end, 6, 0.1, function()
    local id = X.id(track, 0)
    local plan1 = ext .. "/" .. id .. ".automation.json"
    local kept = slurp(plan1)
    local before = X.read(track, 0)
    local function run(label)
      local w = (table.concat(run_entry("enth_write_automation.lua")):gsub("\n", " | "))
      data("f6-said-" .. label, w)
      return w
    end
    local w1 = run("1")
    check("f6-names-the-plan", w1:find("written", 1, true) ~= nil and w1:find(plan1, 1, true) ~= nil
      and w1:find("perf-1.json", 1, true) ~= nil and w1:find(" ago", 1, true) ~= nil, w1)
    check("f6-names-the-other-plan", w1:find("perf-2.json", 1, true) ~= nil
      or w1:find(project:match("^(.*)[/\\]") .. "/enth-exchange", 1, true) ~= nil, w1)
    local w2 = run("2")
    check("f6-plan-used-once", w2:find("written:", 1, true) == nil and w2:find("refused", 1, true) ~= nil, w2)
    -- Undo the write; then the same plan again (an older copy of it) over a patch the musician changed since.
    reaper.Undo_DoUndo2(0)
    assert(io.open(plan1, "wb")):write(kept):close()
    reaper.TrackFX_SetParamNormalized(track, 0, MACRO_3, 0.5)
    reaper.Undo_OnStateChange("enth test: macro 3 moved")
    wait_until(function() return X.read(track, 0).fingerprint ~= before.fingerprint end, 4, 0.1, function(changed)
      local w3 = run("3")
      check("f6-stale-plan-refused", changed and w3:find("written:", 1, true) == nil
        and w3:find("refused", 1, true) ~= nil and w3:find("changed", 1, true) ~= nil, w3)
      finish()
    end)
  end)
end

-- Lane FXA (review F12): what the apply action's watch costs REAPER's UI thread. The instance holds the largest patch
-- the plugin takes (ENTH_STATE_CHUNK_FILE: A with an `attack` module playing 131,072 frames of stored sound, the
-- asset cap; ENTH_WATCH_PATCH its text), macro 1 automated as in `build`. After an apply (export, apply, then the
-- watch the action starts; the candidate is the big patch a fifth up), 20 edits, 2.3 s apart: each a hand move of macro 3 with an undo point. Every deferred call
-- of the watch is timed (`reaper.defer` wrapped); the phase's own waits use the real one, so only the watch is timed.
local EDITS, EDIT_GAP = 20, 2.3
local function watch()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(track, fx)
  local big = slurp(os.getenv("ENTH_WATCH_PATCH"))
  local env = reaper.GetFXEnvelope(track, fx, MACRO_1, true)
  for _, p in ipairs({ { 0, 0 }, { 2, 0 }, { 2.5, 1 } }) do reaper.InsertEnvelopePoint(env, p[1], p[2], 0, 0, false, true) end
  reaper.Envelope_SortPoints(env)
  local dir = OUT .. "/watch-" .. tag
  reaper.RecursiveCreateDirectory(dir, 0)
  local real_defer = reaper.defer
  local now = reaper.time_precise
  -- After `sec` seconds, fn (polled with the real defer: never timed).
  local function after(sec, fn)
    local t0 = now()
    local function p() if now() - t0 < sec then real_defer(p) else safe(fn)() end end
    real_defer(p)
  end
  local function until_true(pred, timeout, fn)
    local t0 = now()
    local function p()
      local ok, yes = pcall(pred)
      if ok and yes then return safe(fn)(true) end
      if now() - t0 >= timeout then return safe(fn)(false) end
      real_defer(p)
    end
    real_defer(p)
  end
  until_true(function() local s = X.read(track, fx); return s and s.patch == big end, 10, function(loaded)
    check("watch-big-patch-loaded", loaded, #big .. " bytes of patch text")
    if not loaded then return finish() end
    data("watch-patch-bytes", #big)
    data("watch-state-b64-bytes", #state_chunk(track, fx))
    local t0 = now()
    for _ = 1, 5 do X.read(track, fx) end
    data("watch-read-ms", string.format("%.1f", (now() - t0) * 1000 / 5))
    -- Of which REAPER and the plugin handing the state out (no decode): what a read costs when nothing changed.
    t0 = now()
    for _ = 1, 5 do X.chunk(track, fx) end
    data("watch-chunk-ms", string.format("%.1f", (now() - t0) * 1000 / 5))
    -- The decode's stages, 5 times each (ms per run): base64, the whole decode, the fingerprint of the patch text.
    local format, key, b64 = X.chunk(track, fx)
    local driven = X.driven(track, fx)
    local st = X.decode(format, key, b64, driven)
    local function ms(f)
      local t = now()
      for _ = 1, 5 do f() end
      return (now() - t) * 1000 / 5
    end
    data("watch-stages-ms", string.format("b64 %.1f decode %.1f fingerprint %.1f unescape %.1f",
      ms(function() X.b64_decode(b64) end), ms(function() X.decode(format, key, b64, driven) end),
      ms(function() X.fingerprint(st.patch, driven) end),
      ms(function() X.json_unescape(st.json:sub(st.ps + 1, st.pe - 2)) end)))
    local exported = X.export_to(dir, track, fx)
    -- The agent's candidate: the big patch a fifth up.
    assert(io.open(exported.patch_file, "wb")):write((big:gsub('"semi":0%.0', '"semi":7.0', 1))):close()
    local applied, why = X.apply_from(dir, track, fx, false)
    check("watch-applied", applied ~= nil, "the big patch a fifth up, applied as the action does: " .. tostring(why))
    if not applied then return finish() end
    until_true(function() return X.finish_apply(track, fx, applied) end, 6, function()
      -- Per edit: the time in the watch's deferred calls, the longest call, the calls; of that time, REAPER and the
      -- plugin handing the state out (`clap_chunk` / `vst_chunk`, timed by wrapping the API) and how often; the rest
      -- is the watch's own Lua work, with its longest stretch in one call.
      local spent, longest, calls, host, fetches, lua_longest = 0, 0, 0, 0, 0, 0
      local in_call = 0
      local real_get = reaper.TrackFX_GetNamedConfigParm
      reaper.TrackFX_GetNamedConfigParm = function(tr, f, key, ...)
        if key ~= "clap_chunk" and key ~= "vst_chunk" then return real_get(tr, f, key, ...) end
        local t = now()
        local a, b = real_get(tr, f, key, ...)
        local dt = now() - t
        host, fetches, in_call = host + dt, fetches + 1, in_call + dt
        return a, b
      end
      reaper.defer = function(f)
        return real_defer(function()
          in_call = 0
          local t = now()
          f()
          local dt = now() - t
          spent, calls = spent + dt, calls + 1
          if dt > longest then longest = dt end
          if dt - in_call > lua_longest then lua_longest = dt - in_call end
        end)
      end
      local function reset() spent, longest, calls, host, fetches, lua_longest = 0, 0, 0, 0, 0, 0 end
      local function measured()
        return string.format("%.2f %.2f %d %.2f %d %.2f %.2f", spent * 1000, longest * 1000, calls, host * 1000, fetches,
          (spent - host) * 1000, lua_longest * 1000)
      end
      X.watch(track, fx, applied)
      local k = 0
      local function edit()
        k = k + 1
        reset()
        reaper.TrackFX_SetParamNormalized(track, fx, MACRO_3, k % 2 == 1 and 0.6 or 0.3)
        reaper.Undo_OnStateChange("enth test: macro 3 move " .. k)
        after(EDIT_GAP, function()
          data("watch-edit-" .. k, measured())
          if k < EDITS then return edit() end
          -- Between edits: one more quiet gap with no change.
          reset()
          after(EDIT_GAP, function()
            data("watch-quiet", measured())
            reaper.TrackFX_GetNamedConfigParm = real_get
            local rec = slurp(dir .. "/" .. X.id(track, fx) .. ".exchange.json")
            data("watch-record", (rec:gsub("\n", "")))
            check("watch-record-follows", rec:find('"fingerprint":"' .. X.read(track, fx).fingerprint .. '"', 1, true) ~= nil,
              "the record holds the instance's fingerprint after the last edit")
            reaper.defer = real_defer
            reaper.SetExtState("enth", "watch:" .. X.id(track, fx), "", false)
            finish()
          end)
        end)
      end
      edit()
    end)
  end)
end

-- Lane FXA (for lane FXB, review F3): what REAPER 7.82 saves for an enth inside an FX container. Patch A loaded at
-- the top level, a container added after it and enth moved into it (REAPER's own move: the instance keeps its state
-- and GUID), enth's macro 2 mapped onto the container (its parameter 0) with an envelope there, and an envelope on
-- enth's macro 1 inside; one MIDI item. Saved as container-<tag>.rpp; the xtask copies nothing into the source tree
-- (the CLI's fixture `crates/enth-cli/tests/data/reaper-7.82-container-<fmt>.rpp` is one such save, by hand).
local function container()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(track, fx)
  local guid = reaper.TrackFX_GetFXGUID(track, fx)
  local c = reaper.TrackFX_AddByName(track, "Container", false, -1)
  check("container-added", c == 1, tostring(c))
  if c ~= 1 then return finish() end
  -- REAPER 7's container addressing: child i (from 0) of the top-level FX at index k (from 0) in a chain of n FX is
  -- 0x2000000 + (k + 1) + (i + 1) * (n + 1). Moving enth (index 0) into the container (index 1 of 2) as its child 0.
  reaper.TrackFX_CopyToTrack(track, 0, track, 0x2000000 + 2 + 1 * 3, true)
  local n = reaper.TrackFX_GetCount(track)
  local _, kids = reaper.TrackFX_GetNamedConfigParm(track, 0, "container_count")
  local inner = 0x2000000 + 1 + 1 * (n + 1)
  local inner_guid = reaper.TrackFX_GetFXGUID(track, inner)
  check("enth-inside", n == 1 and kids == "1" and inner_guid == guid,
    string.format("top-level FX %d, container children %s, inner GUID %s (enth's %s)", n, tostring(kids),
      tostring(inner_guid), tostring(guid)))
  if inner_guid ~= guid then return finish() end
  data("container-guid", reaper.TrackFX_GetFXGUID(track, 0))
  data("enth-guid", guid)
  -- Enth's macro 2 as the container's parameter, with an envelope on the container.
  local okm, mapped = reaper.TrackFX_GetNamedConfigParm(track, 0, "container_map.add.0.1")
  local cp = okm and tonumber(mapped) or nil
  data("container-param", tostring(mapped))
  local outer = cp and reaper.GetFXEnvelope(track, 0, cp, true)
  check("container-envelope", outer ~= nil, "container parameter " .. tostring(mapped))
  if outer then
    for _, p in ipairs({ { 0, 0.25 }, { 1, 0.75 } }) do reaper.InsertEnvelopePoint(outer, p[1], p[2], 0, 0, false, true) end
    reaper.Envelope_SortPoints(outer)
  end
  -- Enth's macro 1, inside.
  local env = reaper.GetFXEnvelope(track, inner, MACRO_1, true)
  check("inner-envelope", env ~= nil, "enth's macro 1 inside the container")
  if env then
    for _, p in ipairs({ { 0, 0 }, { 2, 0 }, { 2.5, 1 } }) do reaper.InsertEnvelopePoint(env, p[1], p[2], 0, 0, false, true) end
    reaper.Envelope_SortPoints(env)
  end
  local item = reaper.CreateNewMIDIItemInProj(track, 0, 1, false)
  local take = reaper.GetActiveTake(item)
  reaper.MIDI_InsertNote(take, false, false, reaper.MIDI_GetPPQPosFromProjTime(take, 0),
    reaper.MIDI_GetPPQPosFromProjTime(take, 0.5), 0, 57, 100, false)
  -- What the live library makes of the inner instance (the actions pick top-level FX only).
  local st, why = X.read(track, inner)
  data("container-live-read", st and (st.format .. " " .. st.fingerprint .. " driven " .. table.concat(st.driven, ","))
    or tostring(why))
  local path = OUT .. "/container-" .. tag .. ".rpp"
  reaper.Main_SaveProjectEx(0, path, 0)
  check("container-saved", reaper.file_exists(path), path)
  finish()
end

-- Lane HRN (FXC's follow-up): an apply that a Recreate round open in the instance refuses. The instance starts from a
-- saved round (ENTH_ROUND_CHUNK_FILE, the duel scenario's: its round is playing), the agent's patch is a starter with
-- experimental modules (ENTH_HIDDEN_PATCH), and the shipped apply action runs. The plugin keeps the round and its
-- patch, and (review 8, F1) saves that patch with the flag `experimental_refused` naming the refused text; the
-- action must say that the round's patch plays on, not the init patch. The project saved then reopens with the round
-- and its patch (before review 8 the save held the refused text, and the reopened round played the init patch). One
-- Edit > Undo takes the flag back; the round is still there.
local function refused()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  inject_state(track, fx, "ENTH_ROUND_CHUNK_FILE")
  wait_until(function() return X.read(track, fx).enth:find('"round"', 1, true) ~= nil end, 5, 0.1, function(live)
    local before = X.read(track, fx)
    check("refused-round-live", live, before.enth:sub(1, 200))
    local dir = OUT .. "/exchange-" .. tag .. "-refused"
    reaper.RecursiveCreateDirectory(dir, 0)
    reaper.SetExtState("enth", "exchange_dir", dir, false)
    reaper.SetOnlyTrackSelected(track)
    run_entry("enth_export_patch.lua")
    local file = dir .. "/" .. X.id(track, fx) .. ".patch.json"
    local hidden = slurp(os.getenv("ENTH_HIDDEN_PATCH"))
    assert(io.open(file, "wb")):write(hidden):close()
    local said = run_entry("enth_apply_patch.lua")
    local function words() return (table.concat(said):gsub("\n", " | ")) end
    wait_until(function()
      local t = words()
      return t:find("enth: applied", 1, true) ~= nil or t:find("not applied", 1, true) ~= nil
        or t:find("did not take", 1, true) ~= nil
    end, 6, 0.1, function()
      local st = X.read(track, fx)
      data("refused-said", words())
      data("refused-enth-field", st.enth)
      check("refused-flag-says-experimental", st.enth:find('"code":"experimental_refused"', 1, true) ~= nil, st.enth)
      check("refused-round-kept", st.enth:find('"round"', 1, true) ~= nil, st.enth:sub(1, 300))
      -- Review 8, F1: the state keeps the round's patch, and the flag names the text the action wrote (it trims the
      -- file's text); the patch file keeps the agent's patch.
      check("refused-round-patch-saved", st.patch == before.patch, st.fingerprint .. " (round " .. before.fingerprint .. ")")
      local written = hidden:gsub("^%s+", ""):gsub("%s+$", "")
      check("refused-flag-names-text", st.unloaded ~= nil and st.unloaded.refused == X.fnv1a64(written),
        st.unloaded and tostring(st.unloaded.refused) or "no flag")
      check("refused-file-keeps-agents-patch", slurp(file) == hidden)
      check("refused-said-round-patch-plays", words():find("the round's or the lesson's own patch plays on", 1, true) ~= nil
        and words():find("init patch", 1, true) == nil and words():find("enth: applied", 1, true) == nil, words())
      local rec = slurp(dir .. "/" .. X.id(track, fx) .. ".exchange.json")
      check("refused-record-not-loaded", rec:find('"event":"not_loaded"', 1, true) ~= nil
        and rec:find('"code":"experimental_refused"', 1, true) ~= nil, (rec:gsub("\n", "")))
      -- The project saved now (the CLI half reads it: `refused_checks`), then reopened below.
      local saved = OUT .. "/exchange-" .. tag .. "-refused.rpp"
      reaper.Main_SaveProjectEx(0, saved, 0)
      data("refused-round-fingerprint", before.fingerprint)
      reaper.Undo_DoUndo2(0)
      wait_until(function() return X.read(track, fx).enth:find("patch_unloaded", 1, true) == nil end, 4, 0.1,
        function(back)
          local now = X.read(track, fx)
          check("refused-undo-restores", back and now.patch == before.patch and now.enth:find('"round"', 1, true) ~= nil,
            now.fingerprint .. " " .. now.enth:sub(1, 200))
          -- Review 8, F1: the project saved after the refusal reopens with the round and the round's patch.
          reaper.Main_openProject("noprompt:" .. saved)
          local function reopened()
            local t = reaper.GetTrack(0, 0)
            return t and X.read(t, 0)
          end
          wait_until(function()
            local r = reopened()
            return r ~= nil and r.enth:find('"round"', 1, true) ~= nil
          end, 6, 0.1, function(open)
            local r = reopened()
            check("refused-reopen-round-and-its-patch", open and r ~= nil and r.patch == before.patch
              and r.enth:find('"round"', 1, true) ~= nil and r.unloaded == nil,
              r and (r.fingerprint .. " " .. r.enth:sub(1, 200)) or "no instance")
            finish()
          end)
        end)
    end)
  end)
end

local phases = { build = build, reopen = reopen, automate = automate, watch = watch, container = container,
  refused = refused }
safe(phases[phase])()
