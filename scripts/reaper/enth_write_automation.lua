-- enth: write automation (lane ENV, 2026-12-15). Writes a performance's macro moves into the selected enth instance's
-- automation envelopes in the running project, as one undo step ("enth: write automation"). The moves come from
-- <fx-guid>.automation.json in the exchange folder, which `enth rpp automate PROJECT.rpp PERF.json --performance
-- RECEIPT.json --live` writes (enth.rpp-automation/1: the range in project seconds and, per macro, the new points).
--
-- The same rules as `enth rpp automate` on a project file (crates/enth-cli/src/rpp_env.rs): inside the range
-- [from_s, to_s) the envelope's points are replaced by the plan's; the points outside stay as they are; at the range's
-- start a square point holds the old value when the new curve starts elsewhere, and at its end a point carries the
-- old curve on (its value there and the shape of its segment). An envelope with points is refused unless the plan says
-- `replace`; an edge inside a curved segment (shapes 2-5) or an envelope with automation items is refused; a macro with
-- no envelope gets one, holding the parameter's present value outside the range. The joins are computed here on the
-- live envelopes, so an edit made in REAPER since the project was saved is joined, not lost. Nothing is written
-- unless every envelope of the plan can be.
--
-- Undo: a checkpoint first ("enth: state before automation", as the apply action does: a change that made no undo
-- point stays), then every envelope in one block "enth: write automation"; one Edit > Undo takes it all back.
-- The result is in the console and in ExtState "enth"/"automation_result" ("written: …" or "refused: …").
--
-- Load: Actions > Show action list > New action > Load ReaScript, with enth_exchange.lua in the same folder (REAPER 6.71
-- or later).
-- Install the five scripts together with `enth rpp scripts --to DIR` (any folder REAPER can open; keep them in one folder).
local here = ({ reaper.get_action_context() })[2]:match("^(.*)[/\\]")
local X = dofile(here .. "/enth_exchange.lua")

local UNDO_NAME = "enth: write automation"
local UNDO_CHECKPOINT = "enth: state before automation"
local LINEAR, SQUARE = 0, 1

local function say(result)
  reaper.SetExtState("enth", "automation_result", result, false)
  reaper.ShowConsoleMsg("enth: " .. result .. "\n")
end

local function slurp(path)
  local f = io.open(path, "rb")
  if not f then return nil end
  local text = f:read("a")
  f:close()
  return text
end

-- JSON values by the library's scanners.
local function raw(s, i, key)
  local vs, ve = X.json_member(s, i, key)
  if not vs then return nil end
  return s:sub(vs, ve - 1), vs
end

local function str(s, i, key)
  local v = raw(s, i, key)
  return v and v:sub(1, 1) == '"' and X.json_unescape(v:sub(2, -2)) or nil
end

local function num(s, i, key)
  local v = raw(s, i, key)
  return v and tonumber(v) or nil
end

-- The plan: {fx_guid, from, to, replace, envelopes = {{param, control, points = {{t, v, shape}, …}}, …}}.
local function read_plan(path)
  local s = slurp(path)
  if not s then return nil, "no " .. path .. ": run `enth rpp automate … --live` first" end
  local ok, plan = pcall(function()
    if str(s, 1, "schema") ~= "enth.rpp-automation/1" then error("not an enth.rpp-automation/1 plan") end
    local p = {
      fx_guid = str(s, 1, "fx_guid") or "",
      from = num(s, 1, "from_s"),
      to = num(s, 1, "to_s"),
      replace = raw(s, 1, "replace") == "true",
      envelopes = {},
    }
    local _, es = raw(s, 1, "envelopes")
    local k = 0
    while true do
      local vs = X.json_element(s, es, k)
      if not vs then break end
      local e = { param = num(s, vs, "param_index"), control = str(s, vs, "control") or "?", points = {} }
      local _, ps = raw(s, vs, "points")
      local j = 0
      while true do
        local qs = X.json_element(s, ps, j)
        if not qs then break end
        local q = {}
        for m = 0, 2 do
          local a, b = X.json_element(s, qs, m)
          q[m + 1] = tonumber(s:sub(a, b - 1))
        end
        e.points[#e.points + 1] = { t = q[1], v = q[2], shape = math.floor(q[3]) }
        j = j + 1
      end
      p.envelopes[#p.envelopes + 1] = e
      k = k + 1
    end
    if not p.from or not p.to or p.to <= p.from then error("no range") end
    return p
  end)
  if not ok then return nil, path .. ": " .. tostring(plan) end
  return plan
end

-- The value before t (from the left) and from t on (with the shape a point at t needs), as REAPER plays `pts`
-- (0-1); `rest` with no points. nil and the curve's ends when t falls inside a curved segment.
local function value_before(pts, t, rest)
  local a
  for i = #pts, 1, -1 do if pts[i].t < t then a = i break end end
  if not a then return pts[1] and pts[1].v or rest end
  local p, n = pts[a], pts[a + 1]
  if not n or p.shape == SQUARE then return p.v end
  if p.shape == LINEAR then return p.v + (n.v - p.v) * ((t - p.t) / (n.t - p.t)) end
  if n.t == t then return n.v end
  return nil, p.t, n.t
end

local function value_after(pts, t, rest)
  local c
  for i = #pts, 1, -1 do if pts[i].t <= t then c = i break end end
  if not c then return (pts[1] and pts[1].v or rest), SQUARE end
  local p, n = pts[c], pts[c + 1]
  if not n or p.shape == SQUARE then return p.v, SQUARE end
  if p.shape == LINEAR then
    if n.t <= p.t then return n.v, LINEAR end
    return p.v + (n.v - p.v) * ((t - p.t) / (n.t - p.t)), LINEAR
  end
  if p.t == t then return p.v, p.shape end
  return nil, p.t, n.t
end

-- The shortest decimal that reads back the same.
local function fmt(x)
  if x == 0 then return "0" end
  for digits = 15, 17 do
    local s = string.format("%." .. digits .. "g", x)
    if tonumber(s) == x then return s end
  end
  return string.format("%.17g", x)
end

-- An envelope's chunk as lines, its points (line index, t, v 0-1, shape), range and automation items.
local function parse_chunk(chunk)
  local lines = {}
  for line in (chunk .. (chunk:sub(-1) == "\n" and "" or "\n")):gmatch("([^\n]*)\n") do lines[#lines + 1] = line end
  local min, max = lines[1]:match("^%s*<PARMENV%s+%S+%s+(%S+)%s+(%S+)")
  min, max = tonumber(min) or 0, tonumber(max) or 1
  local span = max > min and max - min or 1
  local pts, items, depth = {}, 0, 0
  for n = 2, #lines do
    local line = lines[n]:match("^%s*(.-)%s*$")
    if line:sub(1, 1) == "<" then
      depth = depth + 1
    elseif line == ">" then
      depth = depth - 1
    elseif depth == 0 then
      local t, v, shape = line:match("^PT%s+(%S+)%s+(%S+)%s*(%S*)")
      if t and tonumber(t) and tonumber(v) then
        pts[#pts + 1] = { line = n, t = tonumber(t), v = (tonumber(v) - min) / span,
          shape = tonumber(shape) and math.floor(tonumber(shape)) or LINEAR }
      elseif line:match("^POOLEDENVINST") then
        items = items + 1
      end
    end
  end
  return { lines = lines, pts = pts, min = min, max = max, items = items }
end

-- One envelope of the plan, worked out on the live one: the new chunk, or nil and why.
local function plan_one(track, fx, plan, e)
  local env = reaper.GetFXEnvelope(track, fx, e.param, false)
  local rest = reaper.TrackFX_GetParamNormalized(track, fx, e.param)
  local old = { lines = nil, pts = {}, min = 0, max = 1, items = 0 }
  if env then
    local ok, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
    if not ok then return nil, e.control .. ": REAPER gave no envelope chunk" end
    old = parse_chunk(chunk)
  end
  if old.items > 0 then
    return nil, string.format("%s's envelope holds %d automation item(s): glue or delete them first", e.control, old.items)
  end
  if #old.pts > 0 and not plan.replace then
    return nil, string.format("%s already has an envelope with %d point(s): run enth rpp automate with --replace",
      e.control, #old.pts)
  end
  local from, to = plan.from, plan.to
  local left, c1, c2 = value_before(old.pts, from, rest)
  if not left then
    return nil, string.format("the start of the range falls inside a curved segment of %s's envelope (%s to %s s)",
      e.control, fmt(c1), fmt(c2))
  end
  local kept_at_to = false
  for _, q in ipairs(old.pts) do if q.t == to then kept_at_to = true end end
  local right, rshape
  if not kept_at_to then
    local r, s, s2 = value_after(old.pts, to, rest)
    if not r then
      return nil, string.format("the end of the range falls inside a curved segment of %s's envelope (%s to %s s)",
        e.control, fmt(s), fmt(s2))
    end
    right, rshape = r, s
  end
  local before_holds = false
  for i = #old.pts, 1, -1 do
    if old.pts[i].t < from then before_holds = old.pts[i].shape == SQUARE break end
  end
  local first = e.points[1] and e.points[1].v or left
  local new = {}
  if left ~= first and not before_holds then new[#new + 1] = { t = from, v = left, shape = SQUARE } end
  for _, q in ipairs(e.points) do new[#new + 1] = q end
  if right then new[#new + 1] = { t = to, v = right, shape = rshape } end
  return { env = env, old = old, new = new, param = e.param, control = e.control }
end

-- The value range's span of a parsed envelope.
local function span_of(old)
  return old.max > old.min and old.max - old.min or 1
end

-- The chunk with the range's points replaced (every point, with `clear`): kept lines as they were, the new points
-- where the old ones were, in the envelope's value range.
local function rebuild(w, from, to, clear)
  local lines = w.old.lines
  local inside, after = {}, {}
  for _, q in ipairs(w.old.pts) do
    if clear or (q.t >= from and q.t < to) then inside[q.line] = true elseif q.t >= to then after[q.line] = true end
  end
  local out, emitted = {}, false
  for n, line in ipairs(lines) do
    if not emitted and (inside[n] or after[n] or n == #lines) then
      for _, q in ipairs(w.new) do
        out[#out + 1] = string.format("PT %s %s %d", fmt(q.t), fmt(w.old.min + q.v * span_of(w.old)), q.shape)
      end
      emitted = true
    end
    if not inside[n] then out[#out + 1] = line end
  end
  return table.concat(out, "\n") .. "\n"
end

local track, fx = X.selected()
if not track then
  say("refused: " .. fx)
  return
end
local id, guid = X.id(track, fx)
local path = X.exchange_dir() .. "/" .. id .. ".automation.json"
local plan, why = read_plan(path)
if not plan then
  say("refused: " .. why)
  return
end
if plan.fx_guid:gsub("[{}]", ""):lower() ~= id then
  say(string.format("refused: %s is the plan of instance %s, not of %s", path, plan.fx_guid, guid))
  return
end
local before = X.read(track, fx)
local work = {}
for _, e in ipairs(plan.envelopes) do
  local w, err = plan_one(track, fx, plan, e)
  if not w then
    say("refused: " .. err .. " (nothing was written)")
    return
  end
  work[#work + 1] = w
end

reaper.Undo_BeginBlock2(0)
reaper.Undo_EndBlock2(0, UNDO_CHECKPOINT, X.UNDO_STATE_FX)
reaper.PreventUIRefresh(1)
reaper.Undo_BeginBlock2(0)
local failed
for _, w in ipairs(work) do
  local env = w.env
  if not env then
    env = reaper.GetFXEnvelope(track, fx, w.param, true)
    if not env then failed = w.control .. ": REAPER made no envelope" break end
    local ok, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
    if not ok then failed = w.control .. ": REAPER gave no chunk for the new envelope" break end
    -- A new envelope: whatever points REAPER put in go; the plan's come, joined to the value the parameter had.
    w.old = parse_chunk(chunk)
    w.created = true
  end
  local text = rebuild(w, plan.from, plan.to, w.created)
  if not reaper.SetEnvelopeStateChunk(env, text, false) then failed = w.control .. ": REAPER refused the chunk" break end
end
reaper.Undo_EndBlock2(0, UNDO_NAME, X.UNDO_STATE_FX)
reaper.PreventUIRefresh(-1)
reaper.UpdateArrange()
if failed then
  say("failed: " .. failed .. "; Edit > Undo restores the envelopes")
  return
end

-- Read back: every envelope holds the planned points inside the range.
local report = {}
for _, w in ipairs(work) do
  local env = reaper.GetFXEnvelope(track, fx, w.param, false)
  local got = {}
  for i = 0, reaper.CountEnvelopePoints(env) - 1 do
    local _, t, v, shape = reaper.GetEnvelopePoint(env, i)
    if t >= plan.from and t <= plan.to then got[#got + 1] = { t = t, v = v, shape = shape } end
  end
  local same = true
  local span = span_of(w.old)
  local want = {}
  for _, q in ipairs(w.new) do want[#want + 1] = q end
  if not w.created then
    for _, q in ipairs(w.old.pts) do
      if q.t == plan.to then want[#want + 1] = q end
    end
  end
  if #got ~= #want then same = false end
  for i = 1, math.min(#got, #want) do
    local g, q = got[i], want[i]
    if math.abs(g.t - q.t) > 1e-9 or math.abs(g.v - (w.old.min + q.v * span)) > 1e-9 or g.shape ~= q.shape then
      same = false
    end
  end
  report[#report + 1] = string.format("%s %d point(s)%s", w.control, #w.new, same and "" or " (READ BACK DIFFERS)")
end
local after = X.read(track, fx)
local note = ""
if before and after and before.fingerprint ~= after.fingerprint then
  note = string.format("; the instance's fingerprint is %s now (a macro gained an envelope): export again before the "
    .. "next apply", after.fingerprint)
end
say(string.format("written: %s over %s-%s s (undo: '%s')%s", table.concat(report, ", "), fmt(plan.from),
  fmt(plan.to), UNDO_NAME, note))
