-- A stand-in for the parts of REAPER's ReaScript API that `scripts/reaper/*.lua` call, for their Lua tests (lane HRN,
-- 2026-12-19). It models a project of tracks with enth instances (an instance's state is nice-plug's JSON, as REAPER
-- hands it out through `clap_chunk` / `vst_chunk`), automation envelopes (their state chunks, points read from them),
-- MIDI items, ExtState, the console, undo points and deferred calls (`reaper.defer` queues; `stub:run()` drains the
-- queue with the clock moving on). Test-only.
--
-- The instance stands in for the plugin too: a state written into it is "loaded" by `fx.loads(patch)`, which returns
-- nil (the patch loads) or the plugin's `patch_unloaded` object ({code, error, hint, engine, kinds}); then the instance
-- saves the host's text with the flag in its `enth` field, as enth-session did before review 8. An object with
-- `keeps = true` is a round's or a lesson's refusal by a build since review 8 (F1): the instance keeps the patch it
-- had, and the flag names the refused text (`refused`: `fnv1a64:` of its bytes). `opts.lag` makes the plugin take a
-- written state one deferred call later, as a plugin that loads on its own main-thread turn does.

local T = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/testing.lua")

local S = {}
S.__index = S

S.CLAP_IDENT = "/plugins/enth-plugin.clap<dev.enth.synth"
S.VST3_IDENT = "/plugins/enth-plugin.vst3<55555EADAA77C9FAF878DDDDB0B9D9BD"
S.ENGINE = "0.4.0"
S.KINDS = 31

-- FNV-1a 64 of `text`'s bytes as the plugin names a refused text: `fnv1a64:` and 16 hex digits (an implementation of
-- the stub's own, not the scripts').
function S.fnv1a64(text)
  local h = 0xcbf29ce484222325
  for i = 1, #text do h = (h ~ text:byte(i)) * 0x100000001b3 end
  return string.format("fnv1a64:%016x", h)
end

-- The `enth` field of an instance: the settings object, plus the flag when given.
function S.enth_field(unloaded, extra)
  local parts = { '"schema":"enth.plugin-state/1"', '"ui":{"layout":"lanes","scale_percent":100,"advanced":false}' }
  if extra then parts[#parts + 1] = extra end
  if unloaded then
    parts[#parts + 1] = '"patch_unloaded":' .. T.encode(T.obj("code", unloaded.code, "error", unloaded.error,
      "hint", unloaded.hint, "engine", unloaded.engine or S.ENGINE, "kinds", unloaded.kinds or S.KINDS,
      "refused", unloaded.refused))
  end
  return "{" .. table.concat(parts, ",") .. "}"
end

-- The state's bytes as REAPER hands them out, base64: CLAP a u64 length then the JSON; VST3 a u32 length, a u32 1,
-- the JSON and 8 zero bytes.
function S.chunk(format, patch, enth)
  local json = '{"version":"0.0.0","params":{"825615486":{"f32":0.25}},"fields":{"patch":' .. T.quote(patch)
    .. ',"enth":' .. T.quote(enth) .. "}}"
  local bytes
  if format == "CLAP" then
    bytes = string.pack("<i8", #json) .. json
  else
    bytes = string.pack("<I4", #json) .. string.pack("<I4", 1) .. json .. string.rep("\0", 8)
  end
  return T.b64(bytes)
end

-- The JSON inside a chunk, decoded with the test's own reader: {patch, enth, json}.
function S.read_chunk(format, b64)
  local bytes = T.unb64(b64)
  local len = format == "CLAP" and string.unpack("<i8", bytes) or string.unpack("<I4", bytes)
  local json = bytes:sub(9, 8 + len)
  local v = T.decode(json)
  return { patch = v.fields.patch, enth = v.fields.enth, json = json, tail = bytes:sub(9 + len) }
end

-- ---- envelopes -----------------------------------------------------------------------------------------------------

-- An envelope's state chunk with `points` ({t, v, shape}, values in 0-1) and REAPER's usual header lines.
function S.env_chunk(param, points, active)
  local lines = { string.format("<PARMENV %d 0 1 0.5", param), "ACT " .. (active == false and "0" or "1") .. " -1",
    "VIS 1 1 1", "LANEHEIGHT 0 0", "ARM 0", "DEFSHAPE 0 -1 -1" }
  for _, p in ipairs(points or {}) do
    lines[#lines + 1] = string.format("PT %s %s %d", tostring(p[1]), tostring(p[2]), p[3] or 0)
  end
  lines[#lines + 1] = ">"
  return table.concat(lines, "\n") .. "\n"
end

local function points_of(chunk)
  local pts = {}
  local depth = 0
  for line in chunk:gmatch("[^\n]+") do
    local l = line:match("^%s*(.-)%s*$")
    if l:sub(1, 1) == "<" then
      depth = depth + 1
    elseif l == ">" then
      depth = depth - 1
    elseif depth == 1 then
      local t, v, shape = l:match("^PT%s+(%S+)%s+(%S+)%s*(%S*)")
      if t then pts[#pts + 1] = { t = tonumber(t), v = tonumber(v), shape = tonumber(shape) or 0 } end
    end
  end
  return pts
end

-- ---- the project -------------------------------------------------------------------------------------------------

-- A new stub, installed as the global `reaper`. `opts`: `dir` (the project's folder; the exchange folder is
-- `<dir>/enth-exchange`), `resource` (REAPER's resource folder).
function S.new(opts)
  opts = opts or {}
  local st = setmetatable({
    clock = 1000.0,
    queue = {},
    console = {},
    ext = {},
    undo = {},
    undo_blocks = 0,
    changes = 0,
    tracks = {},
    dir = opts.dir or T.fresh_dir("project"),
    resource = opts.resource or T.fresh_dir("resource"),
    script = nil,
    executed = {},
    exec_result = opts.exec_result,
    srate = 48000,
    tempo = 120,
  }, S)
  st.project = st.dir .. "/song.rpp"
  _G.reaper = st:api()
  return st
end

-- A track (appended): {name, fx = {}, items = {}, receives = {}, sends = {}}.
function S:track(name)
  local tr = { name = name or ("Track " .. (#self.tracks + 1)), fx = {}, items = {}, receives = {}, sends = {},
    mute = false, selected = false }
  self.tracks[#self.tracks + 1] = tr
  tr.number = #self.tracks
  return tr
end

-- An enth instance on `track`: `opts.format` ("CLAP" or "VST3"), `opts.patch` (text), `opts.enth` (the field's text),
-- `opts.guid`, `opts.loads` (the plugin's answer to a written patch; default: every patch loads).
function S:enth(track, opts)
  opts = opts or {}
  local fx = {
    format = opts.format or "CLAP",
    name = (opts.format == "VST3" and "VST3i: enth (enth)") or "CLAPi: enth (enth)",
    guid = opts.guid or string.format("{0A1B2C3D-0000-4000-8000-%012d}", #track.fx + 1),
    patch = opts.patch or '{"schema":1,"engine":"0.4.0","meta":{"name":"Init"}}',
    enth = opts.enth or S.enth_field(),
    loads = opts.loads or function() return nil end,
    lag = opts.lag,
    envelopes = {},
    params = {},
    enabled = true,
    offline = false,
    writes = 0,
  }
  track.fx[#track.fx + 1] = fx
  return fx
end

-- An automation envelope on host parameter `param` of `fx`.
function S:envelope(fx, param, points, active)
  local env = { chunk = S.env_chunk(param, points, active), param = param }
  fx.envelopes[param] = env
  return env
end

function S:chunk_of(fx)
  return S.chunk(fx.format, fx.patch, fx.enth)
end

-- What the instance holds now: {patch, enth}.
function S:state_of(fx)
  return { patch = fx.patch, enth = fx.enth }
end

-- Writes a state into the instance as REAPER does with `TrackFX_SetNamedConfigParm`: the plugin loads its patch, or
-- keeps the text and flags it (or, `keeps`, keeps its own patch and names the text). With `fx.lag` the plugin takes
-- it at the next deferred call.
function S:set_state(fx, b64)
  local st = S.read_chunk(fx.format, b64)
  local function take()
    local unloaded = fx.loads(st.patch)
    local refused = unloaded and unloaded.keeps and S.fnv1a64(st.patch) or nil
    if not refused then fx.patch = st.patch end
    -- The settings the host wrote, without an old flag; the plugin adds its own.
    local enth = st.enth:gsub(',"patch_unloaded":%b{}', "")
    if unloaded then enth = enth:gsub("}$", ',"patch_unloaded":' .. T.encode(T.obj("code", unloaded.code, "error",
      unloaded.error, "hint", unloaded.hint, "engine", unloaded.engine or S.ENGINE, "kinds", unloaded.kinds or S.KINDS,
      "refused", refused)) .. "}") end
    fx.enth = enth
    fx.writes = fx.writes + 1
    self.changes = self.changes + 1
  end
  if fx.lag then table.insert(self.queue, take) else take() end
end

-- Drains the deferred calls, the clock moving `step` seconds per call, at most `max` calls.
function S:run(max, step)
  max, step = max or 10000, step or 0.05
  local n = 0
  while #self.queue > 0 and n < max do
    local fn = table.remove(self.queue, 1)
    self.clock = self.clock + step
    fn()
    n = n + 1
  end
  return n
end

function S:said()
  return table.concat(self.console)
end

-- Runs one of the shipped action scripts as REAPER runs an action: its path from `get_action_context`, in `dir`.
function S:run_action(dir, name)
  self.script = dir .. "/" .. name
  local chunk, err = loadfile(self.script)
  if not chunk then error(err) end
  chunk()
  self:run()
end

-- ---- the API -------------------------------------------------------------------------------------------------------

local function index_of(list, item)
  for i, v in ipairs(list) do if v == item then return i end end
  return nil
end

function S:api()
  local st = self
  local R = {}
  local function track_of(t) return t end
  R.time_precise = function() return st.clock end
  R.defer = function(fn) st.queue[#st.queue + 1] = fn end
  R.ShowConsoleMsg = function(m) st.console[#st.console + 1] = m end
  R.get_action_context = function() return false, st.script or "", 0, 0, 0, 0, 0 end
  R.set_action_options = function() end
  R.GetExtState = function(sec, key) return st.ext[sec .. "/" .. key] or "" end
  R.SetExtState = function(sec, key, v) st.ext[sec .. "/" .. key] = v end
  R.HasExtState = function(sec, key) return st.ext[sec .. "/" .. key] ~= nil end
  R.EnumProjects = function() return "proj", st.project end
  R.GetResourcePath = function() return st.resource end
  R.RecursiveCreateDirectory = function(dir) os.execute("mkdir -p '" .. dir .. "'") return 1 end
  R.GetAppVersion = function() return "7.82/linux-x86_64" end
  R.ValidatePtr = function() return true end
  R.ValidatePtr2 = function() return true end
  R.GetProjectStateChangeCount = function() return st.changes end
  R.Undo_BeginBlock2 = function() st.undo_blocks = st.undo_blocks + 1 end
  R.Undo_EndBlock2 = function(_, name)
    st.undo_blocks = st.undo_blocks - 1
    st.undo[#st.undo + 1] = name
  end
  R.Undo_OnStateChange = function(name) st.undo[#st.undo + 1] = name end
  R.PreventUIRefresh = function() end
  R.UpdateArrange = function() end
  R.file_exists = function(path)
    local f = io.open(path, "rb")
    if f then f:close() end
    return f ~= nil
  end
  R.ExecProcess = function(cmd)
    st.executed[#st.executed + 1] = cmd
    if st.exec_result then return st.exec_result(cmd) end
    return nil
  end

  -- Tracks.
  R.GetTrack = function(_, i) return st.tracks[i + 1] end
  R.CountTracks = function() return #st.tracks end
  R.GetMasterTrack = function() return st.master end
  R.GetSelectedTrack = function()
    for _, t in ipairs(st.tracks) do if t.selected then return t end end
    return nil
  end
  R.GetFocusedFX2 = function() return 0, 0, 0, 0 end
  R.GetTrackName = function(t) return true, t.name end
  R.GetSetMediaTrackInfo_String = function(t, key) if key == "P_NAME" then return true, t.name end return false, "" end
  R.GetMediaTrackInfo_Value = function(t, key)
    if key == "IP_TRACKNUMBER" then return index_of(st.tracks, t) or 0 end
    if key == "B_MUTE" then return t.mute and 1 or 0 end
    return 0
  end

  -- FX.
  R.TrackFX_GetCount = function(t) return #t.fx end
  R.TrackFX_GetFXGUID = function(t, i) return t.fx[i + 1] and t.fx[i + 1].guid or nil end
  R.TrackFX_GetFXName = function(t, i) return true, t.fx[i + 1].name end
  R.TrackFX_GetEnabled = function(t, i) return t.fx[i + 1].enabled end
  R.TrackFX_GetOffline = function(t, i) return t.fx[i + 1].offline end
  R.TrackFX_GetNumParams = function(t, i) return t.fx[i + 1].kind == "other" and 2 or 75 end
  R.TrackFX_GetNamedConfigParm = function(t, i, key)
    local fx = t.fx[i + 1]
    if not fx then return false, "" end
    if fx.kind == "other" then
      if key == "fx_ident" then return true, "/plugins/other.so<other" end
      if key == "fx_type" then return true, "CLAP" end
      return false, ""
    end
    if key == "fx_ident" then return true, fx.format == "CLAP" and S.CLAP_IDENT or S.VST3_IDENT end
    if key == "fx_type" then return true, fx.format == "CLAP" and "CLAPi" or "VST3i" end
    if key == "clap_chunk" and fx.format == "CLAP" then return true, st:chunk_of(fx) end
    if key == "vst_chunk" and fx.format == "VST3" then return true, st:chunk_of(fx) end
    local p = key:match("^param%.(%d+)%.")
    if p then return true, "0" end
    return false, ""
  end
  R.TrackFX_SetNamedConfigParm = function(t, i, key, value)
    local fx = t.fx[i + 1]
    if (key == "clap_chunk" and fx.format == "CLAP") or (key == "vst_chunk" and fx.format == "VST3") then
      st:set_state(fx, value)
      return true
    end
    return false
  end
  R.TrackFX_GetParamNormalized = function(t, i, p) return t.fx[i + 1].params[p] or 0 end
  R.TrackFX_SetParamNormalized = function(t, i, p, v)
    t.fx[i + 1].params[p] = v
    st.changes = st.changes + 1
    return true
  end
  R.TrackFX_GetParam = function(t, i, p) return t.fx[i + 1].params[p] or 1, 0, 1 end
  R.TrackFX_GetParamEx = function(t, i, p) return t.fx[i + 1].params[p] or 0, 0, 1, 0.5 end
  R.TrackFX_GetParamName = function(_, _, p)
    if p < 8 then return true, "Macro " .. (p + 1) end
    return true, "Slot " .. (p - 7)
  end
  R.TrackFX_GetParamIdent = function(_, _, p)
    if p < 8 then return true, "macro_" .. (p + 1) end
    return true, "slot_" .. (p - 7)
  end
  R.TrackFX_GetParamFromIdent = function(_, _, ident) if ident == ":wet" then return 73 end return -1 end

  -- Envelopes.
  R.GetFXEnvelope = function(t, i, p, create)
    local fx = t.fx[i + 1]
    if not fx.envelopes[p] and create then
      fx.envelopes[p] = { chunk = S.env_chunk(p, {}), param = p }
      st.changes = st.changes + 1
    end
    return fx.envelopes[p]
  end
  R.GetEnvelopeStateChunk = function(env) return true, env.chunk end
  R.SetEnvelopeStateChunk = function(env, chunk)
    env.chunk = chunk
    st.changes = st.changes + 1
    return true
  end
  R.CountEnvelopePoints = function(env) return #points_of(env.chunk) end
  R.GetEnvelopePoint = function(env, i)
    local p = points_of(env.chunk)[i + 1]
    if not p then return false, 0, 0, 0, 0, false end
    return true, p.t, p.v, p.shape, 0, false
  end
  R.GetEnvelopeName = function(env) return true, "Macro " .. (env.param + 1) .. " / enth" end
  R.CountAutomationItems = function() return 0 end
  -- The envelope's value at t (linear and square points; enough for the tests' straight lines).
  R.Envelope_Evaluate = function(env, t)
    local pts = points_of(env.chunk)
    local v = pts[1] and pts[1].v or 0
    for k, p in ipairs(pts) do
      if p.t <= t then
        v = p.v
        local n = pts[k + 1]
        if n and p.shape == 0 and n.t > t then v = p.v + (n.v - p.v) * (t - p.t) / (n.t - p.t) end
      end
    end
    return 0, v, 0, 0, 0
  end

  -- Sends (none unless a test adds them).
  R.GetTrackNumSends = function(t, category)
    if category < 0 then return #t.receives end
    if category == 0 then return #t.sends end
    return 0
  end
  R.GetTrackSendInfo_Value = function(t, category, i, key)
    local s = (category < 0 and t.receives or t.sends)[i + 1]
    if key == "P_SRCTRACK" then return s.from end
    if key == "P_DESTTRACK" then return s.to end
    return s[key] or 0
  end

  -- Items, takes, MIDI. A test item: {pos, len, take = {name, notes = {{ppq, bytes}, ...} (raw events with
  -- absolute ppq), ppq_per_qn}, mute, loop}; time from ppq at the stub's tempo.
  R.CountTrackMediaItems = function(t) return #t.items end
  R.GetTrackMediaItem = function(t, i) return t.items[i + 1] end
  R.CountMediaItems = function()
    local n = 0
    for _, t in ipairs(st.tracks) do n = n + #t.items end
    return n
  end
  R.GetMediaItemInfo_Value = function(item, key)
    if key == "D_POSITION" then return item.pos end
    if key == "D_LENGTH" then return item.len end
    if key == "B_MUTE" then return item.mute and 1 or 0 end
    if key == "B_LOOPSRC" then return item.loop and 1 or 0 end
    return 0
  end
  R.GetActiveTake = function(item) return item.take end
  R.TakeIsMIDI = function(take) return take.events ~= nil end
  R.GetTakeName = function(take) return take.name or "" end
  R.GetMediaItemTakeInfo_Value = function(take, key) if key == "D_PLAYRATE" then return 1 end return 0 end
  R.TakeFX_GetCount = function() return 0 end
  R.GetItemStateChunk = function() return true, "<ITEM\nCHASE_CC_TAKEOFFS 1\n>" end
  R.MIDI_GetAllEvts = function(take)
    local out, last = {}, 0
    for _, e in ipairs(take.events) do
      out[#out + 1] = string.pack("i4Bs4", e[1] - last, 0, e[2])
      last = e[1]
    end
    -- REAPER's end-of-source marker: all notes off at the source's end.
    out[#out + 1] = string.pack("i4Bs4", take.ppq_len - last, 0, "\176\123\0")
    return true, table.concat(out)
  end
  R.MIDI_GetProjTimeFromPPQPos = function(take, ppq)
    return take.item.pos + ppq / (take.ppq_per_qn or 960) * 60 / st.tempo
  end
  R.MIDI_GetProjQNFromPPQPos = function(take, ppq) return (take.item.pos * st.tempo / 60) + ppq / (take.ppq_per_qn or 960) end
  R.MIDI_GetPPQPosFromProjQN = function(take, qn) return (qn - take.item.pos * st.tempo / 60) * (take.ppq_per_qn or 960) end
  R.GetMediaItemTake_Source = function(take) return take end
  R.GetMediaSourceLength = function(take) return take.ppq_len / (take.ppq_per_qn or 960), true end

  -- Tempo and the project.
  R.CountTempoTimeSigMarkers = function() return 0 end
  R.GetProjectTimeSignature2 = function() return st.tempo, 4 end
  R.TimeMap2_GetDividedBpmAtTime = function() return st.tempo end
  R.GetSetProjectInfo = function(_, key)
    if key == "PROJECT_SRATE_USE" then return 1 end
    if key == "PROJECT_SRATE" then return st.srate end
    return 0
  end
  R.GetAudioDeviceInfo = function() return true, tostring(st.srate) end
  R.GetSet_LoopTimeRange2 = function() return st.span and st.span[1] or 0, st.span and st.span[2] or 0 end
  return R
end

-- A MIDI item on `track` from `pos` for `len` seconds, its events {ppq, bytes} at 960 ticks per quarter note.
function S:midi_item(track, pos, len, events, name)
  local item = { pos = pos, len = len, mute = false, loop = false }
  item.take = { name = name or "notes", events = events, ppq_per_qn = 960, item = item,
    ppq_len = math.floor(len * 960 * self.tempo / 60 + 0.5) }
  track.items[#track.items + 1] = item
  return item
end

return S
