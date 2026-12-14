-- enth patch exchange with a live REAPER instance (lane PRF, 2026-12-14). The library behind
-- `enth_export_patch.lua` and `enth_apply_patch.lua`; MIT, like the rest of enth (https://github.com/utof/enth).
--
-- An enth instance saves its patch inside its plugin state: base64 of nice-plug's JSON, whose `fields.patch` is the
-- patch file's text (`Patch::to_json()`). REAPER hands that state out and takes it through
-- `TrackFX_Get/SetNamedConfigParm(track, fx, "clap_chunk" | "vst_chunk")` (REAPER 6.71 or later):
--   CLAP: a u64 length (little-endian), then the JSON.
--   VST3: a u32 length, a u32 1, the JSON, 8 zero bytes.
-- Only the `patch` string inside the JSON is replaced; the host parameter values and every other field stay (the patch
-- wins when the plugin loads it).
--
-- The fingerprint of an instance is FNV-1a 64 of its `patch` text, `fnv1a64:` and 16 hex digits: the same as
-- `enth rpp export` and `enth rpp apply --fingerprint` compute from a saved project, so a patch exported live can be
-- written back from a project file and the other way round.
--
-- The exchange folder (ExtState "enth"/"exchange_dir" if set, else `enth-exchange` beside the project, else in
-- REAPER's resource folder) holds, per instance, named after its FX GUID:
--   <guid>.patch.json      the patch: exported here, edited or replaced by the agent, applied from here
--   <guid>.exchange.json   {"schema":"enth.exchange/1","fingerprint":…,"fx_guid":…,"format":…,"track":…,"fx_index":…}
-- Apply refuses when the instance's fingerprint is no longer the one in the record (the sound was changed in REAPER
-- since the export), writes the patch inside one undo block ("enth: apply patch", after a checkpoint "enth: state
-- before apply" that holds the instance as it was, so one undo restores it exactly), and the caller verifies with
-- `finish_apply` once the plugin has taken it.
--
-- With a time selection the export also captures the passage (lane CAP, `enth_capture.lua`), adding
--   <guid>.capture.json   REAPER's account of what the instance plays there (enth.reaper-capture/1)
--   <guid>.perf.json      the performance `enth perf from-reaper` builds from it (enth.perf/1)
--   <guid>.receipt.json   where it came from and what it cannot carry (enth.perf-from-reaper/1)
--
-- Loading the actions: Actions > Show action list > New action > Load ReaScript, once for `enth_export_patch.lua` and
-- once for `enth_apply_patch.lua`, with this file and `enth_capture.lua` in the same folder (REAPER 6.71 or later).

local M = {}

M.CLAP_ID = "dev.enth.synth"
M.VST3_CLASS = "55555EADAA77C9FAF878DDDDB0B9D9BD"
-- reaper_plugin.h: UNDO_STATE_FX = 2 (track/master FX; implies FX envelopes).
M.UNDO_STATE_FX = 2
M.UNDO_NAME = "enth: apply patch"
M.UNDO_CHECKPOINT = "enth: state before apply"

-- ---- base64 --------------------------------------------------------------------------------------------------------

local B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
local B64_INDEX = {}
for i = 1, #B64 do B64_INDEX[B64:byte(i)] = i - 1 end

function M.b64_decode(text)
  local out, bits, count = {}, 0, 0
  for i = 1, #text do
    local v = B64_INDEX[text:byte(i)]
    if v then
      bits = (bits << 6) | v
      count = count + 6
      if count >= 8 then
        count = count - 8
        out[#out + 1] = string.char((bits >> count) & 255)
        bits = bits & ((1 << count) - 1)
      end
    end
  end
  return table.concat(out)
end

function M.b64_encode(bytes)
  local out = {}
  for i = 1, #bytes, 3 do
    local a, b, c = bytes:byte(i, i + 2)
    local n = (a << 16) | ((b or 0) << 8) | (c or 0)
    local s1, s2 = (n >> 18) & 63, (n >> 12) & 63
    local s3, s4 = (n >> 6) & 63, n & 63
    out[#out + 1] = B64:sub(s1 + 1, s1 + 1) .. B64:sub(s2 + 1, s2 + 1)
      .. (b and B64:sub(s3 + 1, s3 + 1) or "=") .. (c and B64:sub(s4 + 1, s4 + 1) or "=")
  end
  return table.concat(out)
end

-- ---- the fingerprint -----------------------------------------------------------------------------------------------

-- FNV-1a 64 of the text's bytes (Lua 5.4 integers wrap, as the hash wants).
function M.fingerprint(text)
  local h = 0xcbf29ce484222325
  for i = 1, #text do
    h = h ~ text:byte(i)
    h = h * 0x100000001b3
  end
  return string.format("fnv1a64:%016x", h)
end

-- ---- JSON: just enough to find and replace one string ----------------------------------------------------------------

local function ws(s, i)
  while true do
    local c = s:byte(i)
    if c == 32 or c == 9 or c == 10 or c == 13 then i = i + 1 else return i end
  end
end

-- The index just past the string that starts at i.
local function skip_string(s, i)
  i = i + 1
  while true do
    local c = s:byte(i)
    if c == nil then error("bad JSON: an open string") end
    if c == 92 then i = i + 2 elseif c == 34 then return i + 1 else i = i + 1 end
  end
end

-- The value at i: its first index and the index just past it.
local function skip_value(s, i)
  i = ws(s, i)
  local c = s:byte(i)
  if c == 34 then return i, skip_string(s, i) end
  if c == 123 or c == 91 then
    local depth, j = 0, i
    while true do
      local d = s:byte(j)
      if d == nil then error("bad JSON: an open object") end
      if d == 34 then
        j = skip_string(s, j)
      else
        if d == 123 or d == 91 then
          depth = depth + 1
        elseif d == 125 or d == 93 then
          depth = depth - 1
          if depth == 0 then return i, j + 1 end
        end
        j = j + 1
      end
    end
  end
  local j = i
  while true do
    local d = s:byte(j)
    if d == nil or d == 44 or d == 125 or d == 93 or d == 32 or d == 9 or d == 10 or d == 13 then return i, j end
    j = j + 1
  end
end

function M.json_unescape(s)
  local out, i = {}, 1
  while i <= #s do
    local c = s:sub(i, i)
    if c ~= "\\" then
      local j = s:find("\\", i, true) or (#s + 1)
      out[#out + 1] = s:sub(i, j - 1)
      i = j
    else
      local e = s:sub(i + 1, i + 1)
      local simple = ({ ['"'] = '"', ["\\"] = "\\", ["/"] = "/", b = "\b", f = "\f", n = "\n", r = "\r", t = "\t" })[e]
      if simple then
        out[#out + 1] = simple
        i = i + 2
      elseif e == "u" then
        local cp = tonumber(s:sub(i + 2, i + 5), 16)
        i = i + 6
        if cp >= 0xD800 and cp <= 0xDBFF and s:sub(i, i + 1) == "\\u" then
          local lo = tonumber(s:sub(i + 2, i + 5), 16)
          cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00)
          i = i + 6
        end
        out[#out + 1] = utf8.char(cp)
      else
        error("bad JSON escape \\" .. e)
      end
    end
  end
  return table.concat(out)
end

function M.json_escape(s)
  return (s:gsub('[%c"\\]', function(c)
    local short = ({ ['"'] = '\\"', ["\\"] = "\\\\", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t", ["\b"] = "\\b", ["\f"] = "\\f" })[c]
    return short or string.format("\\u%04x", c:byte())
  end))
end

-- In the object at i, the member named `key`: its value's first index and the index just past it.
local function member(s, i, key)
  i = ws(s, i)
  if s:byte(i) ~= 123 then error("bad JSON: an object expected") end
  i = i + 1
  while true do
    i = ws(s, i)
    local c = s:byte(i)
    if c == 125 or c == nil then return nil end
    if c == 44 then
      i = i + 1
    else
      local ke = skip_string(s, i)
      local k = M.json_unescape(s:sub(i + 1, ke - 2))
      i = ws(s, ke)
      if s:byte(i) ~= 58 then error("bad JSON: ':' expected") end
      local vs, ve = skip_value(s, i + 1)
      if k == key then return vs, ve end
      i = ve
    end
  end
end

-- ---- the instance ----------------------------------------------------------------------------------------------------

-- "CLAP" or "VST3" when the FX is enth, else nil.
function M.format_of(track, fx)
  local _, ident = reaper.TrackFX_GetNamedConfigParm(track, fx, "fx_ident")
  local _, kind = reaper.TrackFX_GetNamedConfigParm(track, fx, "fx_type")
  ident = (ident or ""):upper()
  kind = (kind or ""):upper()
  if kind:find("CLAP", 1, true) and ident:find(M.CLAP_ID:upper(), 1, true) then return "CLAP" end
  if kind:find("VST3", 1, true) and ident:find(M.VST3_CLASS, 1, true) then return "VST3" end
  -- Older REAPERs: tell by the state.
  local ok, chunk = reaper.TrackFX_GetNamedConfigParm(track, fx, "clap_chunk")
  if ok and chunk ~= "" and ident:find(M.CLAP_ID:upper(), 1, true) then return "CLAP" end
  return nil
end

-- The instance's state, read: its format, the chunk's parts, the patch text and its fingerprint. nil and why if not.
function M.read(track, fx)
  local format = M.format_of(track, fx)
  if not format then return nil, "not an enth instance" end
  local key = format == "CLAP" and "clap_chunk" or "vst_chunk"
  local ok, b64 = reaper.TrackFX_GetNamedConfigParm(track, fx, key)
  if not ok or b64 == "" then return nil, "REAPER gave no " .. key .. " (REAPER 6.71 or later is needed)" end
  local bytes = M.b64_decode(b64)
  local len
  if format == "CLAP" then len = string.unpack("<i8", bytes, 1) else len = string.unpack("<I4", bytes, 1) end
  local json = bytes:sub(9, 8 + len)
  if #json ~= len or json:sub(1, 1) ~= "{" then return nil, "the state is not the layout this script knows" end
  local okf, fs = pcall(member, json, 1, "fields")
  if not okf or not fs then return nil, "the state has no fields" end
  local ps, pe = member(json, fs, "patch")
  if not ps or json:byte(ps) ~= 34 then return nil, "the state has no patch" end
  local patch = M.json_unescape(json:sub(ps + 1, pe - 2))
  -- The `enth` field (the instance's own settings: its bend range is in its `midi` object), for the capture.
  local es, ee = member(json, fs, "enth")
  local enth = (es and json:byte(es) == 34) and M.json_unescape(json:sub(es + 1, ee - 2)) or ""
  return {
    format = format,
    key = key,
    prefix = bytes:sub(1, 8),
    json = json,
    rest = bytes:sub(9 + len),
    ps = ps,
    pe = pe,
    patch = patch,
    enth = enth,
    fingerprint = M.fingerprint(patch),
  }
end

-- The state with `patch` in place of the instance's, as base64 for `clap_chunk` / `vst_chunk`.
function M.state_with(st, patch)
  local json = st.json:sub(1, st.ps - 1) .. '"' .. M.json_escape(patch) .. '"' .. st.json:sub(st.pe)
  local prefix
  if st.format == "CLAP" then
    prefix = string.pack("<i8", #json)
  else
    prefix = string.pack("<I4", #json) .. st.prefix:sub(5, 8)
  end
  return M.b64_encode(prefix .. json .. st.rest)
end

-- The FX GUID without braces, lower case: the instance's name in the exchange folder.
function M.id(track, fx)
  local guid = reaper.TrackFX_GetFXGUID(track, fx) or ""
  return (guid:gsub("[{}]", ""):lower()), guid
end

-- The enth instance to work on: the focused FX window if it is enth, else the first enth instance on the first
-- selected track. nil and why if there is none.
function M.selected()
  local rv, tracknum, itemnum, fxnum = reaper.GetFocusedFX2()
  if rv and (rv & 1) == 1 and itemnum == -1 then
    local track = tracknum == 0 and reaper.GetMasterTrack(0) or reaper.GetTrack(0, tracknum - 1)
    if track and M.format_of(track, fxnum) then return track, fxnum end
  end
  local track = reaper.GetSelectedTrack(0, 0)
  if track then
    for fx = 0, reaper.TrackFX_GetCount(track) - 1 do
      if M.format_of(track, fx) then return track, fx end
    end
  end
  return nil, "select a track with enth on it (or click enth's window) and run the script again"
end

-- ---- the exchange folder ---------------------------------------------------------------------------------------------

function M.exchange_dir()
  local dir = reaper.GetExtState("enth", "exchange_dir")
  if dir == "" then
    local _, path = reaper.EnumProjects(-1)
    local base = path and path:match("^(.*)[/\\][^/\\]*$")
    dir = (base or reaper.GetResourcePath()) .. "/enth-exchange"
  end
  reaper.RecursiveCreateDirectory(dir, 0)
  return dir
end

local function write(path, text)
  local f, err = io.open(path, "wb")
  if not f then return nil, err end
  f:write(text)
  f:close()
  return true
end

local function slurp(path)
  local f = io.open(path, "rb")
  if not f then return nil end
  local text = f:read("a")
  f:close()
  return text
end

local function record(track, fx, st, fingerprint)
  local _, name = reaper.GetTrackName(track)
  local _, guid = M.id(track, fx)
  return string.format(
    '{"schema":"enth.exchange/1","fingerprint":"%s","fx_guid":"%s","format":"%s","track":"%s","fx_index":%d}\n',
    fingerprint, M.json_escape(guid), st.format, M.json_escape(name or ""), fx)
end

-- Writes <dir>/<guid>.patch.json (the patch as the plugin saved it) and <dir>/<guid>.exchange.json. Returns a table
-- {patch_file, record_file, fingerprint, format} or nil and why.
function M.export_to(dir, track, fx)
  local st, why = M.read(track, fx)
  if not st then return nil, why end
  local id = M.id(track, fx)
  local base = dir .. "/" .. id
  local ok, err = write(base .. ".patch.json", st.patch)
  if not ok then return nil, err end
  ok, err = write(base .. ".exchange.json", record(track, fx, st, st.fingerprint))
  if not ok then return nil, err end
  return { patch_file = base .. ".patch.json", record_file = base .. ".exchange.json", fingerprint = st.fingerprint,
    format = st.format }
end

-- Applies <dir>/<guid>.patch.json to the instance in one undo block, if its fingerprint is still the record's (or
-- `force`). Returns {before, wrote} or nil and why; then call `finish_apply` (the plugin may take a moment).
function M.apply_from(dir, track, fx, force)
  local st, why = M.read(track, fx)
  if not st then return nil, why end
  local base = dir .. "/" .. M.id(track, fx)
  local patch = slurp(base .. ".patch.json")
  if not patch then return nil, "no " .. base .. ".patch.json: export first" end
  patch = patch:gsub("^%s+", ""):gsub("%s+$", "")
  if patch:sub(1, 1) ~= "{" then return nil, base .. ".patch.json is not a patch" end
  local rec = slurp(base .. ".exchange.json") or ""
  local expected = rec:match('"fingerprint"%s*:%s*"(fnv1a64:%x+)"')
  if not force then
    if not expected then return nil, "no fingerprint in " .. base .. ".exchange.json: export first" end
    if expected ~= st.fingerprint then
      return nil, string.format("stale fingerprint: the instance has %s, the export had %s; its patch changed in REAPER since. "
        .. "Export again and merge, or force", st.fingerprint, expected)
    end
  end
  -- REAPER's undo keeps a snapshot of the project at each undo point, and an undo goes back to the snapshot of the
  -- point before. A change that made no undo point (a script's, or a plugin edit REAPER did not record) is not in any
  -- snapshot, so undoing the apply alone could go back past it. A checkpoint first, holding the instance as it is
  -- now: one undo of the apply gives back exactly this patch.
  reaper.Undo_BeginBlock2(0)
  reaper.Undo_EndBlock2(0, M.UNDO_CHECKPOINT, M.UNDO_STATE_FX)
  reaper.Undo_BeginBlock2(0)
  local ok = reaper.TrackFX_SetNamedConfigParm(track, fx, st.key, M.state_with(st, patch))
  reaper.Undo_EndBlock2(0, M.UNDO_NAME, M.UNDO_STATE_FX)
  if not ok then return nil, "REAPER refused the state" end
  return { before = st.fingerprint, wrote = M.fingerprint(patch), base = base }
end

-- After `apply_from`: true and the new fingerprint once the plugin holds a patch other than the one it had (or the
-- same one when the file was unchanged), with the record and the patch file brought up to date; false while not yet.
function M.finish_apply(track, fx, applied)
  local st = M.read(track, fx)
  if not st then return false end
  if st.fingerprint == applied.before and applied.wrote ~= applied.before then return false end
  write(applied.base .. ".patch.json", st.patch)
  write(applied.base .. ".exchange.json", record(track, fx, st, st.fingerprint))
  return true, st.fingerprint, st.fingerprint == applied.wrote
end

return M
