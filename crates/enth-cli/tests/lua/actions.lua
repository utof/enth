-- The shipped actions "enth: export patch" and "enth: apply patch" (`scripts/reaper/enth_export_patch.lua`,
-- `enth_apply_patch.lua`), run as REAPER runs an action on the stub REAPER: from the folder `enth rpp scripts --to`
-- wrote (ENTH_INSTALLED), loading their helpers from it. What they say in the console for each outcome, the
-- `patch_unloaded` codes included (lane HRN, 2026-12-19: for `experimental_refused` a Recreate round or a lesson
-- refused the patch, and the round's or the lesson's own patch plays, not the init patch).

local T = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/testing.lua")
local S = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/reaper_stub.lua")
local DIR = T.env("ENTH_INSTALLED")
local X = dofile(DIR .. "/enth_exchange.lua")

local PATCH = '{"schema":1,"engine":"0.4.0","meta":{"name":"Start"},"macros":[{"value":0.0}],'
  .. '"generators":[{"id":"osc1","kind":"osc","params":{"semi":0.0}}]}'
-- A patch with a hidden kind (an experimental module): a Recreate round or a lesson refuses it.
local HIDDEN = '{"schema":1,"engine":"0.4.0","meta":{"name":"Pad"},"macros":[{"value":0.0}],'
  .. '"generators":[{"id":"pad1","kind":"pad","params":{}}]}'
local UNKNOWN = '{"schema":1,"engine":"0.4.0","meta":{"name":"Next"},"macros":[{"value":0.0}],'
  .. '"generators":[{"id":"osc1","kind":"nope","params":{}}]}'

-- The plugin's answers, in enth-session's words (crates/enth-session/src/frozen.rs, state.rs).
local REFUSED = {
  code = "experimental_refused",
  error = "experimental modules (pad) are refused while a Recreate round or a lesson is live",
  hint = "experimental modules (pad) stay out of Recreate rounds, duels and lessons: end the round or the lesson first",
}
local UNKNOWN_KIND = {
  code = "unknown_kind",
  error = 'generators[0].kind: unknown module kind "nope"',
  hint = "this patch needs a newer enth: update enth to open it",
}

-- The plugin in a round: it refuses hidden kinds; it cannot read an unknown kind in any mode.
local function plugin_in_round(round)
  return function(patch)
    if patch:find('"kind":"nope"', 1, true) then return UNKNOWN_KIND end
    if round and patch:find('"kind":"pad"', 1, true) then return REFUSED end
    return nil
  end
end

-- A project with one selected track holding enth with PATCH, exported by the shipped action.
local function project(round)
  local st = S.new()
  local track = st:track("Lead")
  track.selected = true
  local fx = st:enth(track, { patch = PATCH, loads = plugin_in_round(round),
    enth = S.enth_field(nil, round and '"game":{"round":{"phase":"playing"}}' or nil) })
  st:run_action(DIR, "enth_export_patch.lua")
  local file = X.exchange_dir() .. "/" .. X.id(track, 0) .. ".patch.json"
  return st, fx, file
end

local function apply(st, file, text)
  T.spit(file, text)
  st.console = {}
  st:run_action(DIR, "enth_apply_patch.lua")
  return st:said()
end

T.test("export says what it wrote and where", function()
  local st, fx, file = project(false)
  T.has(st:said(), "enth: exported " .. file .. " (CLAP)")
  T.has(st:said(), "fingerprint " .. X.fingerprint(PATCH, {}))
  T.lacks(st:said(), "note:", "a patch that loaded has no note")
  T.eq(T.slurp(file), fx.patch)
end)

T.test("apply of a patch that loads says applied, with the undo point's name, and watches", function()
  local st, fx, file = project(false)
  local new = PATCH:gsub('"semi":0.0', '"semi":5.0')
  local said = apply(st, file, new)
  T.has(said, "enth: applied (undo: 'enth: apply patch')")
  T.has(said, "watching the instance")
  T.eq(fx.patch, new)
  T.yes(st.ext["enth/watch:" .. X.id(st.tracks[1], 0)] ~= "", "the watch is armed")
end)

T.test("apply of a patch the plugin cannot read says not applied, the init patch plays, and how to undo", function()
  local st, _, file = project(false)
  local said = apply(st, file, UNKNOWN)
  T.has(said, "enth: not applied: the plugin could not load the patch in ")
  T.has(said, "unknown_kind: " .. UNKNOWN_KIND.error)
  T.has(said, "it plays its init patch now")
  T.has(said, "Edit > Undo ('enth: apply patch') brings the old patch back")
  T.has(said, UNKNOWN_KIND.hint)
  T.has(said, "plugin engine 0.4.0, 31 module kinds")
  T.lacks(said, "enth: applied")
end)

T.test("apply refused by a Recreate round or a lesson says the round's or the lesson's patch plays, not init", function()
  local st, fx, file = project(true)
  local said = apply(st, file, HIDDEN)
  T.eq(fx.patch, HIDDEN, "the plugin keeps the host's text")
  T.has(fx.enth, '"code":"experimental_refused"')
  T.has(said, "enth: not applied: ")
  T.has(said, "experimental_refused: " .. REFUSED.error)
  T.has(said, "a Recreate round or a lesson open in the instance refused it")
  T.has(said, "the round's or the lesson's own patch plays on")
  T.has(said, REFUSED.hint .. ", then export and apply again")
  T.has(said, "Edit > Undo ('enth: apply patch') takes the text back")
  T.lacks(said, "init patch", "the init patch does not play in a round")
  T.lacks(said, "enth: applied")
  -- The record says not_loaded with the plugin's flag.
  local rec = T.decode(T.slurp(file:gsub("%.patch%.json$", ".exchange.json")))
  T.eq(rec.event, "not_loaded")
  T.eq(rec.not_loaded.code, "experimental_refused")
end)

T.test("export of an instance whose patch was refused says so in the round's words", function()
  local st, _, file = project(true)
  apply(st, file, HIDDEN)
  st.console = {}
  st:run_action(DIR, "enth_export_patch.lua")
  local said = st:said()
  T.has(said, "enth: note: ")
  T.has(said, "a Recreate round or a lesson open in the instance refused this patch")
  T.has(said, "the round's or the lesson's own patch plays")
  T.lacks(said, "init patch")
  -- And for a patch the plugin cannot read, the init patch.
  local st2, _, file2 = project(false)
  apply(st2, file2, UNKNOWN)
  st2.console = {}
  st2:run_action(DIR, "enth_export_patch.lua")
  T.has(st2:said(), "enth: note: the plugin could not load this patch (unknown_kind: ")
  T.has(st2:said(), "plays its init patch")
end)

T.test("apply with nothing new stops the watch; a stale base is refused in the console", function()
  local st, fx, file = project(false)
  local said = apply(st, file, PATCH)
  T.has(said, "enth: nothing to apply: ")
  T.has(said, "stopped watching the instance")
  -- The musician changes the patch in REAPER after the export.
  fx.patch = PATCH:gsub('"value":0.0', '"value":0.4')
  said = apply(st, file, PATCH:gsub('"semi":0.0', '"semi":2.0'))
  T.has(said, "enth: not applied: stale fingerprint")
end)

T.test("no enth instance selected: the actions say what to do", function()
  local st = S.new()
  st:track("Empty")
  st:run_action(DIR, "enth_apply_patch.lua")
  T.has(st:said(), "enth: select a track with enth on it")
  st.console = {}
  st:run_action(DIR, "enth_export_patch.lua")
  T.has(st:said(), "enth: select a track with enth on it")
end)

T.test("the plugin never takes the patch: apply gives up after three seconds", function()
  local st, fx, file = project(false)
  -- A plugin that ignores the state written into it.
  local new = PATCH:gsub('"semi":0.0', '"semi":3.0')
  T.spit(file, new)
  st.console = {}
  st.script = DIR .. "/enth_apply_patch.lua"
  local real = reaper.TrackFX_SetNamedConfigParm
  reaper.TrackFX_SetNamedConfigParm = function() return true end
  local chunk = assert(loadfile(st.script))
  chunk()
  st:run(1000, 0.05)
  reaper.TrackFX_SetNamedConfigParm = real
  T.has(st:said(), "enth: the plugin did not take the patch")
  T.eq(fx.patch, PATCH)
end)

T.done()
