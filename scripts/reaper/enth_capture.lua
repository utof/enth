-- enth capture (lane CAP, 2026-12-14): what an enth instance plays over REAPER's time selection, as REAPER itself
-- answers it. The library behind "enth: export patch" when a time selection exists; MIT, like the rest of enth
-- (https://github.com/utof/enth). Load the actions as `enth_exchange.lua` says; keep the four files in one folder.
--
-- It writes `<fx-guid>.capture.json` (`enth.reaper-capture/1`, `enth schema reaper-capture`) beside the exported patch
-- and runs `enth perf from-reaper` on it, which writes the performance `<fx-guid>.perf.json` (`enth.perf/1`) and the
-- receipt `<fx-guid>.receipt.json` (`enth.perf-from-reaper/1`). The enth CLI is the ExtState "enth"/"cli" (a path;
-- set it once in the console: reaper.SetExtState("enth", "cli", "/path/to/enth", true)), else `enth` on the PATH;
-- without one, the console prints the command to run.
--
-- The split: this script interprets nothing. It writes REAPER's facts in project seconds, and the CLI (the same code
-- as `enth perf from-midi`) turns them into a performance:
--   - every MIDI event of every item that can reach the instance (on its track, or on a track that sends MIDI to it,
--     followed through other tracks), timed by MIDI_GetProjTimeFromPPQPos (the tempo map, the item's position, the
--     take's offset and play rate), loops unrolled by the source's length; with REAPER's flags (muted, CC shape) and
--     a bezier's tension. Items are read from the earliest start of an item that sounds in the span or leads into it.
--   - the sends between those tracks (their raw MIDI flags, mode, mute), the instance track's other receives and its
--     own sends; each chain's FX by name; take FX.
--   - every automation envelope of the instance: its points with shapes, REAPER's own value every 5 ms over each
--     curved segment (Envelope_Evaluate), or over the whole range when it has automation items; the parameter's
--     name now and the lane's own name; parameters driven by REAPER's modulation, links or learn.
--   - the tempo markers, the instance's saved patch with its fingerprint and its `enth` field (the bend range).
-- Nothing in the project changes: no edit, no undo point, no selection, cursor or transport move.
-- Install the five scripts together with `enth rpp scripts --to DIR` (any folder REAPER can open; keep them in one folder).

local M = {}

M.SCHEMA = "enth.reaper-capture/1"
-- REAPER's own curve values are taken this often over a curved envelope segment (s).
M.SAMPLE_S = 0.005
-- At most this many MIDI events per item (a guard against a runaway loop).
M.MAX_EVENTS = 200000

-- ---- JSON out ------------------------------------------------------------------------------------------------------

local function num(x)
  if x ~= x or x == math.huge or x == -math.huge then return "null" end
  if math.type(x) == "integer" then return string.format("%d", x) end
  if x == math.floor(x) and math.abs(x) < 1e15 then return string.format("%d", math.floor(x)) end
  return string.format("%.17g", x)
end

-- An object whose keys keep the order given: obj("a", 1, "b", 2).
function M.obj(...)
  local t = { __keys = {} }
  local args = table.pack(...)
  for i = 1, args.n, 2 do
    t.__keys[#t.__keys + 1] = args[i]
    t[args[i]] = args[i + 1]
  end
  return t
end

-- An array (even when empty).
function M.arr(t)
  t = t or {}
  t.__array = true
  return t
end

function M.encode(v, esc, out)
  out = out or {}
  local ty = type(v)
  if v == nil then
    out[#out + 1] = "null"
  elseif ty == "boolean" then
    out[#out + 1] = v and "true" or "false"
  elseif ty == "number" then
    out[#out + 1] = num(v)
  elseif ty == "string" then
    out[#out + 1] = '"' .. esc(v) .. '"'
  elseif v.__keys then
    out[#out + 1] = "{"
    local first = true
    for _, k in ipairs(v.__keys) do
      if v[k] ~= nil then
        if not first then out[#out + 1] = "," end
        first = false
        out[#out + 1] = '"' .. esc(k) .. '":'
        M.encode(v[k], esc, out)
      end
    end
    out[#out + 1] = "}"
  else
    out[#out + 1] = "["
    for i, x in ipairs(v) do
      if i > 1 then out[#out + 1] = "," end
      M.encode(x, esc, out)
    end
    out[#out + 1] = "]"
  end
  return out
end

-- ---- REAPER facts --------------------------------------------------------------------------------------------------

local function track_number(track)
  return math.floor(reaper.GetMediaTrackInfo_Value(track, "IP_TRACKNUMBER") + 0.5)
end

local function track_name(track)
  local _, name = reaper.GetSetMediaTrackInfo_String(track, "P_NAME", "", false)
  return name or ""
end

local function fx_chain(track)
  local out = M.arr()
  for i = 0, reaper.TrackFX_GetCount(track) - 1 do
    local _, name = reaper.TrackFX_GetFXName(track, i, "")
    out[#out + 1] = M.obj("index", i, "name", name or "", "enabled", reaper.TrackFX_GetEnabled(track, i),
      "offline", reaper.TrackFX_GetOffline(track, i))
  end
  return out
end

-- A send's settings; `category` -1 for a receive of `track`, 0 for its send.
local function send_info(track, category, i)
  local function v(key) return reaper.GetTrackSendInfo_Value(track, category, i, key) end
  local other = reaper.GetTrackSendInfo_Value(track, category, i, category < 0 and "P_SRCTRACK" or "P_DESTTRACK")
  local from, to
  if category < 0 then from, to = other, track else from, to = track, other end
  return {
    from = from,
    to = to,
    obj = M.obj("from", track_number(from), "to", track_number(to), "midi_flags", math.floor(v("I_MIDIFLAGS")),
      "mode", math.floor(v("I_SENDMODE")), "muted", v("B_MUTE") ~= 0, "audio", v("I_SRCCHAN") >= 0,
      "src_bus", math.floor(v("I_MIDI_SRCBUS")), "dst_bus", math.floor(v("I_MIDI_DSTBUS"))),
    midi = (math.floor(v("I_MIDIFLAGS")) & 31) ~= 31 and v("B_MUTE") == 0,
  }
end

-- The take's MIDI events in project seconds, loops unrolled; REAPER's end-of-source marker and its notation and
-- bezier meta events are left out (a bezier's tension goes on the event before it).
local function take_events(take, item_start, item_end, looped)
  local ok, buf = reaper.MIDI_GetAllEvts(take, "")
  local events = {}
  if not ok then return events end
  local raw, pos, ppq = {}, 1, 0
  while pos + 8 <= #buf do
    local offset, flags, msg, nextpos = string.unpack("i4Bs4", buf, pos)
    ppq = ppq + offset
    raw[#raw + 1] = { ppq = ppq, f = flags, m = msg }
    pos = nextpos
  end
  -- The last event at the source's end: REAPER's all-notes-off marker.
  local last = raw[#raw]
  if last and #last.m == 3 and (last.m:byte(1) & 0xF0) == 0xB0 and last.m:byte(2) == 123 and last.m:byte(3) == 0 then
    raw[#raw] = nil
  end
  local period = 0
  if looped then
    local src = reaper.GetMediaItemTake_Source(take)
    local len, is_qn = reaper.GetMediaSourceLength(src)
    local rate = reaper.GetMediaItemTakeInfo_Value(take, "D_PLAYRATE")
    local q0 = reaper.MIDI_GetProjQNFromPPQPos(take, 0)
    local per_qn = reaper.MIDI_GetPPQPosFromProjQN(take, q0 + 1) - reaper.MIDI_GetPPQPosFromProjQN(take, q0)
    -- per_qn counts the take's ticks per project quarter note, which the play rate scales.
    if is_qn and len > 0 and rate > 0 then period = len * per_qn / rate end
  end
  local k = 0
  while true do
    local base = k * period
    local first_t = reaper.MIDI_GetProjTimeFromPPQPos(take, base)
    if k > 0 and first_t >= item_end then break end
    for _, e in ipairs(raw) do
      local m = e.m
      if m:sub(1, 7) == "\255\15CCBZ " then
        local prev = events[#events]
        if prev and #m >= 12 then prev.z = string.unpack("<f", m, 9) end
      elseif m:sub(1, 2) ~= "\255\15" then
        local t = reaper.MIDI_GetProjTimeFromPPQPos(take, e.ppq + base)
        if t < item_end then
          local bytes = M.arr({ m:byte(1, -1) })
          events[#events + 1] = { t = t, m = bytes, f = e.f, z = 0 }
        end
      end
      if #events > M.MAX_EVENTS then return events end
    end
    if period <= 0 then break end
    k = k + 1
  end
  local out = M.arr()
  for _, e in ipairs(events) do
    out[#out + 1] = M.obj("t", e.t, "m", e.m, "f", e.f ~= 0 and e.f or nil, "z", e.z ~= 0 and e.z or nil)
  end
  return out
end

-- The item's chase-before-offset and ignore-tempo settings (from its state chunk).
local function item_flags(item)
  local ok, chunk = reaper.GetItemStateChunk(item, "", false)
  if not ok then return true, false end
  return chunk:match("\n%s*CHASE_CC_TAKEOFFS (%d+)") ~= "0", chunk:match("\n%s*IGNTEMPO (%d+)") == "1"
end

-- The track's items overlapping [from, to], with their events.
local function items_of(track, from, to)
  local out = M.arr()
  for i = 0, reaper.CountTrackMediaItems(track) - 1 do
    local item = reaper.GetTrackMediaItem(track, i)
    local pos = reaper.GetMediaItemInfo_Value(item, "D_POSITION")
    local len = reaper.GetMediaItemInfo_Value(item, "D_LENGTH")
    if pos < to and pos + len > from then
      local take = reaper.GetActiveTake(item)
      local midi = take ~= nil and reaper.TakeIsMIDI(take)
      local looped = reaper.GetMediaItemInfo_Value(item, "B_LOOPSRC") ~= 0
      local take_fx = M.arr()
      local events = M.arr()
      local name, rate, chase, ignores = "", 1, true, false
      if take then
        name = reaper.GetTakeName(take) or ""
        rate = reaper.GetMediaItemTakeInfo_Value(take, "D_PLAYRATE")
        for f = 0, reaper.TakeFX_GetCount(take) - 1 do
          local _, fxname = reaper.TakeFX_GetFXName(take, f, "")
          take_fx[#take_fx + 1] = fxname
        end
        if midi then
          events = take_events(take, pos, pos + len, looped)
          chase, ignores = item_flags(item)
        end
      end
      out[#out + 1] = M.obj("index", i + 1, "take", name, "start_s", pos, "end_s", pos + len,
        "muted", reaper.GetMediaItemInfo_Value(item, "B_MUTE") ~= 0, "midi", midi, "looped", looped,
        "playrate", rate, "chase", chase, "ignores_tempo", ignores, "take_fx", take_fx, "events", events)
    end
  end
  return out
end

-- The earliest start of an item on `tracks` that overlaps [from, to].
local function earliest_item(tracks, from, to)
  local earliest = from
  for _, track in ipairs(tracks) do
    for i = 0, reaper.CountTrackMediaItems(track) - 1 do
      local item = reaper.GetTrackMediaItem(track, i)
      local pos = reaper.GetMediaItemInfo_Value(item, "D_POSITION")
      local len = reaper.GetMediaItemInfo_Value(item, "D_LENGTH")
      if pos < to and pos + len > from and pos < earliest then earliest = pos end
    end
  end
  return earliest
end

local function envelope_active(env)
  local ok, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
  if not ok then return true end
  return chunk:match("\nACT (%d)") ~= "0"
end

local function evaluate(env, t)
  local _, value = reaper.Envelope_Evaluate(env, t, 48000, 0)
  return value
end

-- REAPER's value every SAMPLE_S from `a` to `b` (both excluded), clipped to [from, to].
local function sample_into(out, env, a, b, from, to)
  local t0 = math.max(a, from)
  local t1 = math.min(b, to)
  local n = math.floor((t1 - t0) / M.SAMPLE_S)
  -- A segment that began before the range gets a sample at the range's start too.
  for k = (t0 > a and 0 or 1), n do
    local t = t0 + k * M.SAMPLE_S
    if t > a and t < b and t < t1 then out[#out + 1] = M.arr({ t, evaluate(env, t) }) end
  end
end

local function envelopes_of(track, fx, from, to, span_start)
  local out = M.arr()
  for p = 0, reaper.TrackFX_GetNumParams(track, fx) - 1 do
    local env = reaper.GetFXEnvelope(track, fx, p, false)
    if env then
      local _, lane = reaper.GetEnvelopeName(env)
      local _, pname = reaper.TrackFX_GetParamName(track, fx, p, "")
      local ident = ""
      if reaper.TrackFX_GetParamIdent then
        local ok, id = reaper.TrackFX_GetParamIdent(track, fx, p)
        if ok then ident = id end
      end
      local _, lo, hi = reaper.TrackFX_GetParamEx(track, fx, p)
      local items = reaper.CountAutomationItems and reaper.CountAutomationItems(env) or 0
      local points, samples = M.arr(), M.arr()
      local n = reaper.CountEnvelopePoints(env)
      for i = 0, n - 1 do
        local _, t, v, shape, tension = reaper.GetEnvelopePoint(env, i)
        points[#points + 1] = M.obj("t", t, "v", v, "shape", shape, "tension", tension ~= 0 and tension or nil)
        if items == 0 and shape ~= 0 and shape ~= 1 and i + 1 < n then
          local _, t2 = reaper.GetEnvelopePoint(env, i + 1)
          if t2 > from and t < to then sample_into(samples, env, t, t2, from, to) end
        end
      end
      if items > 0 then sample_into(samples, env, from - M.SAMPLE_S, to + M.SAMPLE_S, from - M.SAMPLE_S, to + M.SAMPLE_S) end
      out[#out + 1] = M.obj("param_index", p, "ident", ident, "param_name", pname or "", "lane_name", lane or "",
        "active", envelope_active(env), "min", lo, "max", hi, "automation_items", items, "points", points,
        "samples", samples, "at_span_start", evaluate(env, span_start))
    end
  end
  return out
end

-- Parameters REAPER's parameter modulation, links or learn drive.
local function driven_of(track, fx)
  local out = M.arr()
  for p = 0, reaper.TrackFX_GetNumParams(track, fx) - 1 do
    -- REAPER answers these with a number ("0" or "0.000000" when off).
    local function on(key)
      local ok, v = reaper.TrackFX_GetNamedConfigParm(track, fx, "param." .. p .. "." .. key)
      local n = ok and tonumber(v)
      return n ~= nil and n ~= false and n > 0
    end
    -- mod.active is the parameter's modulation switch (REAPER answers 1 for an instance's macros with nothing
    -- configured), so a driver counts only when one of its sources is on too.
    local by = (on("mod.active") and (on("lfo.active") or on("acs.active")) and "modulation")
      or (on("plink.active") and "link") or (on("learn.midi1") and "learn") or nil
    if by then
      local _, pname = reaper.TrackFX_GetParamName(track, fx, p, "")
      out[#out + 1] = M.obj("param_index", p, "param_name", pname or "", "by", by)
    end
  end
  return out
end

local function tempo_map(span_start)
  local markers = M.arr()
  for i = 0, reaper.CountTempoTimeSigMarkers(0) - 1 do
    local _, t, _, _, bpm, _, _, linear = reaper.GetTempoTimeSigMarker(0, i)
    markers[#markers + 1] = M.obj("t", t, "bpm", bpm, "ramp", linear)
  end
  local bpm = reaper.GetProjectTimeSignature2(0)
  return M.obj("project_bpm", bpm, "bpm_at_span_start", reaper.TimeMap2_GetDividedBpmAtTime(0, span_start),
    "markers", markers)
end

-- The capture of `fx` on `track` over [span_start, span_end): a table for M.encode. `X` is enth_exchange.lua.
function M.capture(X, track, fx, span_start, span_end)
  local st, why = X.read(track, fx)
  if not st then return nil, why end
  -- The tracks MIDI reaches the instance from: its own, then every track with a MIDI send to one already found.
  local tracks, seen = { track }, { [track] = true }
  local sends, send_seen = M.arr(), {}
  local function add_send(info, key)
    if not send_seen[key] then
      send_seen[key] = true
      sends[#sends + 1] = info.obj
    end
  end
  local i = 1
  while i <= #tracks do
    local t = tracks[i]
    for r = 0, reaper.GetTrackNumSends(t, -1) - 1 do
      local info = send_info(t, -1, r)
      add_send(info, tostring(info.from) .. ">" .. tostring(t) .. "#" .. r)
      if info.midi and not seen[info.from] then
        seen[info.from] = true
        tracks[#tracks + 1] = info.from
      end
    end
    i = i + 1
  end
  for s = 0, reaper.GetTrackNumSends(track, 0) - 1 do
    local info = send_info(track, 0, s)
    add_send(info, "out#" .. s)
  end
  -- Items from the earliest start of an item that sounds in the span or leads into it.
  local lookback = span_start
  for _ = 1, 8 do
    local e = earliest_item(tracks, lookback, span_end)
    if e >= lookback then break end
    lookback = e
  end
  local tracks_out = M.arr()
  for _, t in ipairs(tracks) do
    tracks_out[#tracks_out + 1] = M.obj("index", track_number(t), "name", track_name(t),
      "muted", reaper.GetMediaTrackInfo_Value(t, "B_MUTE") ~= 0, "fx", fx_chain(t), "items", items_of(t, lookback, span_end))
  end
  local _, guid = X.id(track, fx)
  local _, fxname = reaper.TrackFX_GetFXName(track, fx, "")
  local wet
  if reaper.TrackFX_GetParamFromIdent then
    local w = reaper.TrackFX_GetParamFromIdent(track, fx, ":wet")
    if w and w >= 0 then wet = reaper.TrackFX_GetParam(track, fx, w) end
  end
  -- The project's own rate when it sets one, else the audio device's.
  local srate = 0
  if reaper.GetSetProjectInfo(0, "PROJECT_SRATE_USE", 0, false) ~= 0 then
    srate = reaper.GetSetProjectInfo(0, "PROJECT_SRATE", 0, false)
  end
  if not srate or srate <= 0 then srate = tonumber(({ reaper.GetAudioDeviceInfo("SRATE") })[2]) or 0 end
  local _, project = reaper.EnumProjects(-1)
  project = (project or ""):match("([^/\\]*)$") or ""
  return M.obj(
    "schema", M.SCHEMA,
    "reaper", reaper.GetAppVersion(),
    "project", project,
    "sample_rate", srate,
    "span", M.obj("start_s", span_start, "end_s", span_end),
    "lookback_s", lookback,
    "instance", M.obj("track_index", track_number(track), "fx_index", fx, "fx_guid", guid, "fx_name", fxname or "",
      "format", st.format, "enabled", reaper.TrackFX_GetEnabled(track, fx), "offline", reaper.TrackFX_GetOffline(track, fx),
      "wet", wet),
    "state", M.obj("patch", st.patch, "fingerprint", st.fingerprint, "enth", st.enth or ""),
    "tracks", tracks_out,
    "sends", sends,
    "envelopes", envelopes_of(track, fx, lookback, span_end, span_start),
    "driven", driven_of(track, fx),
    "tempo", tempo_map(span_start))
end

-- Writes <dir>/<guid>.capture.json. Returns its path, or nil and why.
function M.write(X, dir, track, fx, span_start, span_end)
  local cap, why = M.capture(X, track, fx, span_start, span_end)
  if not cap then return nil, why end
  local path = dir .. "/" .. X.id(track, fx) .. ".capture.json"
  local f, err = io.open(path, "wb")
  if not f then return nil, err end
  f:write(table.concat(M.encode(cap, X.json_escape)), "\n")
  f:close()
  return path
end

-- The enth CLI to run: the ExtState "enth"/"cli", else `enth` on the PATH.
function M.cli()
  local cli = reaper.GetExtState("enth", "cli")
  if cli == "" then cli = "enth" end
  return cli
end

local function quote(s) return '"' .. s:gsub('"', '\\"') .. '"' end

-- Runs `enth perf from-reaper` on the capture: writes <guid>.perf.json and <guid>.receipt.json. Returns true and the
-- paths, or false and the command to run by hand with why.
function M.build(capture_path)
  local base = capture_path:gsub("%.capture%.json$", "")
  local perf, receipt = base .. ".perf.json", base .. ".receipt.json"
  local args = { quote(M.cli()), "perf", "from-reaper", quote(capture_path), "--out", quote(perf), "--receipt", quote(receipt) }
  -- The last capture's receipt: a macro renamed or remapped since is flagged.
  if reaper.file_exists(receipt) then
    args[#args + 1] = "--previous"
    args[#args + 1] = quote(receipt)
  end
  local cmd = table.concat(args, " ")
  local result = reaper.ExecProcess(cmd, 60000)
  local code = result and tonumber(result:match("^(%-?%d+)"))
  if code == 0 and reaper.file_exists(perf) and reaper.file_exists(receipt) then
    return true, perf, receipt
  end
  local said = result and result:gsub("^%-?%d+\n", ""):sub(1, 400) or "it did not start"
  return false, cmd, said
end

return M
