-- The shipped action "enth: write automation" (`scripts/reaper/enth_write_automation.lua`) on the stub REAPER: the
-- plans it takes and refuses (the plan's schema is the handshake between `enth rpp automate --live` and this action:
-- `enth.rpp-automation/2` only), the joins, one undo step, a plan used once; and a plan the CLI itself wrote for the
-- song project REAPER 7.82 saved (ENTH_SONG_DIR, from crates/enth-cli/tests/lua_scripts.rs), applied to an instance
-- holding that project's patch. Lane HRN, 2026-12-19.

local T = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/testing.lua")
local S = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/reaper_stub.lua")
local DIR = T.env("ENTH_INSTALLED")
local X = dofile(DIR .. "/enth_exchange.lua")

local PATCH = '{"schema":1,"engine":"0.4.0","meta":{"name":"Auto"},"macros":[{"value":0.0},{"value":0.0},'
  .. '{"value":0.3}],"generators":[{"id":"osc1","kind":"osc","params":{"semi":0.0}}]}'

local function plan_text(fields)
  return T.encode(T.obj(
    "schema", fields.schema or "enth.rpp-automation/2",
    "fx_guid", fields.fx_guid,
    "base", fields.base,
    "written_at", fields.written_at or os.date("!%Y-%m-%dT%H:%M:%SZ", os.time() - 180),
    "performance", "phrase.perf.json",
    "from_s", fields.from or 1.0,
    "to_s", fields.to or 3.0,
    "replace", fields.replace or false,
    "envelopes", { T.obj("param_index", 2, "control", "macro3", "points",
      fields.points or { { 1.0, 0.2, 0 }, { 2.0, 0.8, 0 } }) }))
end

-- A project with one enth instance (macro 1 automated, and macro 3 when `m3` gives its points) and a plan for it in
-- the exchange folder, made for the instance as it is.
local function setup(fields, m3)
  local st = S.new()
  local track = st:track("Lead")
  track.selected = true
  local fx = st:enth(track, { patch = PATCH })
  st:envelope(fx, 0, { { 0, 0, 0 }, { 4, 1, 0 } })
  if m3 then st:envelope(fx, 2, m3) end
  local dir = X.exchange_dir()
  local id = X.id(track, 0)
  fields = fields or {}
  fields.fx_guid = fields.fx_guid or fx.guid
  fields.base = fields.base or X.read(track, 0).fingerprint
  T.spit(dir .. "/" .. id .. ".automation.json", plan_text(fields))
  return st, track, fx, dir .. "/" .. id
end

local function act(st)
  st.console = {}
  st:run_action(DIR, "enth_write_automation.lua")
  T.eq(st.ext["enth/automation_result"] and ("enth: " .. st.ext["enth/automation_result"] .. "\n"), st:said(),
    "the ExtState holds what the console says")
  return st:said()
end

T.test("a plan for the instance is written in one undo step, joined, read back and used once", function()
  local st, _, fx, base = setup()
  local before = X.fingerprint(PATCH, { 0 })
  local said = act(st)
  T.has(said, "enth: written: macro3 4 point(s) over 1-3 s from plan " .. base .. ".automation.json (made 3 min ago "
    .. "from phrase.perf.json) (undo: 'enth: write automation')")
  T.lacks(said, "READ BACK DIFFERS")
  T.eq(st.undo[1], "enth: state before automation")
  T.eq(st.undo[2], "enth: write automation")
  T.eq(st.undo_blocks, 0)
  -- A new envelope: a square point holds the value before the range, the plan's points, the value after it.
  local pts = {}
  for line in fx.envelopes[2].chunk:gmatch("PT ([^\n]+)") do pts[#pts + 1] = line end
  T.eq(table.concat(pts, " | "), "1 0 1 | 1 0.2 0 | 2 0.8 0 | 3 0 1")
  -- Its fingerprint moved (macro 3 is now driven): the action says to export again.
  T.has(said, "the instance's fingerprint is " .. X.fingerprint(PATCH, { 0, 2 }) .. " now")
  T.yes(before ~= X.fingerprint(PATCH, { 0, 2 }))
  T.has(said, "the plan is used up (now " .. base .. ".automation.done.json)")
  T.eq(T.slurp(base .. ".automation.json"), nil)
  said = act(st)
  T.has(said, "enth: refused: no plan " .. base .. ".automation.json: the last one was written already (now "
    .. base .. ".automation.done.json")
end)

T.test("plans are refused before anything is written: version 1, another schema, another instance, another patch",
  function()
    local cases = {
      { { schema = "enth.rpp-automation/1" }, "an older plan (enth.rpp-automation/1)" },
      { { schema = "enth.rpp-automation/3" }, "not an enth.rpp-automation/2 plan" },
      { { fx_guid = "{00000000-0000-0000-0000-000000000000}" }, "is the plan of instance {00000000" },
      { { base = "fp2:0000000000000000" }, "was made for the instance's patch fp2:0000000000000000" },
      { { from = 3.0, to = 1.0 }, "no range" },
    }
    for _, c in ipairs(cases) do
      local st, _, fx = setup(c[1])
      local said = act(st)
      T.has(said, "enth: refused: ", c[2])
      T.has(said, c[2])
      T.eq(#st.undo, 0, c[2] .. ": no undo point")
      T.eq(fx.envelopes[2], nil, c[2] .. ": no envelope made")
    end
  end)

T.test("an envelope with points needs replace; a curved edge and automation items are refused", function()
  local line = { { 0, 0.1, 0 }, { 5, 0.9, 0 } }
  local st = setup({}, line)
  local said = act(st)
  T.has(said, "enth: refused: macro3 already has an envelope with 2 point(s): run enth rpp automate with --replace")
  -- With replace: the points inside the range go; the line outside is joined at both ends.
  local fx
  st, _, fx = setup({ replace = true }, line)
  said = act(st)
  T.has(said, "enth: written: macro3")
  T.lacks(said, "READ BACK DIFFERS")
  local pts = {}
  for p in fx.envelopes[2].chunk:gmatch("PT ([^\n]+)") do pts[#pts + 1] = p end
  T.eq(table.concat(pts, " | "), "0 0.1 0 | 1 0.26 1 | 1 0.2 0 | 2 0.8 0 | 3 0.58 0 | 5 0.9 0")
  -- A bezier segment (shape 5) across the range's start.
  st = setup({ replace = true }, { { 0, 0.1, 5 }, { 5, 0.9, 0 } })
  said = act(st)
  T.has(said, "the start of the range falls inside a curved segment of macro3's envelope (0 to 5 s)")
  st, _, fx = setup({ replace = true }, { { 0, 0.1, 0 } })
  fx.envelopes[2].chunk = fx.envelopes[2].chunk:gsub(">\n$", "POOLEDENVINST 1 0 1 1 0 0 0\n>\n")
  said = act(st)
  T.has(said, "macro3's envelope holds 1 automation item(s)")
end)

T.test("a plan waiting in another folder is named and not used", function()
  local st, track, fx = setup()
  local id = X.id(track, 0)
  local other = st.resource .. "/enth-exchange"
  os.execute("mkdir -p '" .. other .. "'")
  T.spit(other .. "/" .. id .. ".automation.json", plan_text({ fx_guid = fx.guid, base = "fp2:1111111111111111" }))
  local said = act(st)
  T.has(said, "enth: written: ")
  T.has(said, "note: another plan for this instance waits in " .. other .. "/" .. id .. ".automation.json")
end)

T.test("the CLI's plan for the song project is the action's: same fingerprint, written as planned", function()
  local song = T.env("ENTH_SONG_DIR")
  local guid = T.env("ENTH_PLAN_GUID")
  local st = S.new({ dir = song })
  local track = st:track("Bass")
  track.selected = true
  local fx = st:enth(track, { patch = T.slurp(T.env("ENTH_PLAN_PATCH")), guid = guid })
  -- The project's macro 1 and 2 envelopes (their points do not matter here: the fingerprint leaves their values out).
  for p in T.env("ENTH_PLAN_DRIVEN"):gmatch("%d+") do
    st:envelope(fx, tonumber(p), { { 0, 0.5, 0 }, { 8, 0.5, 0 } })
  end
  T.eq(X.read(track, 0).fingerprint, T.env("ENTH_PLAN_FINGERPRINT"), "the live fingerprint is the CLI's")
  local plan = T.decode(T.slurp(X.exchange_dir() .. "/" .. X.id(track, 0) .. ".automation.json"))
  T.eq(plan.schema, "enth.rpp-automation/2")
  local said = act(st)
  T.has(said, "enth: written: macro3 ")
  T.lacks(said, "READ BACK DIFFERS")
  T.has(said, "from plan " .. X.exchange_dir() .. "/" .. X.id(track, 0) .. ".automation.json")
  -- Every planned point is in the new envelope, at its time and value.
  local env = fx.envelopes[plan.envelopes[1].param_index]
  for _, p in ipairs(plan.envelopes[1].points) do
    T.has(env.chunk, string.format("PT %s ", tostring(p[1]):gsub("%.0$", "")), "a point at " .. p[1])
  end
end)

T.done()
