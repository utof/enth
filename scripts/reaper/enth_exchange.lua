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
-- The fingerprint of an instance (scheme 2, lane EXC, 2026-12-15) is `fp2:` and 16 hex digits: FNV-1a 64 of its
-- `patch` text with the value of every host-driven parameter replaced by `null`. A host parameter (0-7 the macros,
-- 8-71 the slots) is host-driven when an active automation envelope drives it: REAPER puts the envelope's value at
-- the edit cursor into the instance and the plugin saves it into the patch, so that value tells where the cursor
-- stood, not what the owner edited. For a macro it is `macros[N].value`; for a slot, the value of the parameter the
-- slot points at. `enth rpp export` and `enth rpp apply --fingerprint` compute the same from a saved project
-- (crates/enth-cli/src/rpp.rs; xtask/reaper/fingerprint-vectors.json holds cases both must give), so a patch exported
-- live can be written back from a project file and the other way round. Scheme 1 (`fnv1a64:` of the whole text) is
-- refused as another scheme: export again.
--
-- The exchange folder (ExtState "enth"/"exchange_dir" if set, else `enth-exchange` beside the project, else in
-- REAPER's resource folder) holds, per instance, named after its FX GUID:
--   <guid>.patch.json      the patch: exported here, edited or replaced by the agent, applied from here
--   <guid>.exchange.json   {"schema":"enth.exchange/3","fingerprint":…,"base":…,"fx_guid":…,"format":…,"track":…,
--                           "fx_index":…,"host_params":[…],"event":"export"|"apply"|"undone"|"changed"|"not_loaded",
--                           "at":"…Z","applied":null|{…},"not_loaded":null|{…}}
--     `fingerprint` is the instance's after the event; `host_params` the parameters (0-71) automation drives, which the
--     fingerprint leaves out; `applied` (after an apply) {"wrote": the applied patch's fingerprint, "before": the
--     instance's before it, "exact": the plugin kept the file's text, "forced": written over a changed instance}.
--     `enth rpp check AUDITION --exchange <guid>.exchange.json` says from it which clips of an audition are stale
--     (lane EXC; /1 had none of the last four and a scheme-1 fingerprint). /3 (lane ENV, 2026-12-15): after an apply
--     the action watches the instance while the project stays open (`M.watch`), and rewrites the record when REAPER's
--     project state changes and the instance's fingerprint with it: `undone` (back to the patch from before the
--     apply: an Edit > Undo), `changed` (another patch: an edit since), `apply` again (a redo); `applied` keeps the
--     apply's facts. /2 records are the same without the last two events.
--     `base` (lane FXA, 2026-12-15; additive within /3): the fingerprint the agent's next patch must be made from, the
--     one apply checks. It is the instance's at the last export, or after the last apply (after one the plugin could
--     not load: the instance's before it, which Edit > Undo gives back). The watch never changes it, so after an edit
--     or an undo in REAPER `fingerprint` moves away from `base` and the next apply is refused until an export. A record
--     without `base` (an older action's) counts its `fingerprint` as the base after `export` or `apply`; after
--     `undone` or `changed` it says no base, and apply refuses it: export again.
--     `not_loaded` (lane FXA; event `not_loaded` after an apply or a watch): the instance holds a patch its plugin
--     could not load and plays its init patch instead, or (code `experimental_refused`, lane FXC) a Recreate round or
--     a lesson open in it refused the patch written, and the round's or the lesson's own patch plays. The plugin's
--     saved state says so (its `enth` field's
--     `patch_unloaded`: {"code","error","hint","engine","kinds"}, the plugin build's engine version and how many module
--     kinds it knows), and the record carries that object. `null` when the patch loaded. A refusal by a plugin built
--     since review 8 (F1, 2026-12-20) keeps the round's or the lesson's patch in the state (`fingerprint` is its) and
--     names the refused text in the object (`refused`: `fnv1a64:` of its bytes); an older build kept the refused text
--     there instead. Either way the patch file keeps the agent's patch.
-- Apply refuses when the instance's fingerprint is not the record's `base` (the sound was changed in REAPER since the
-- export or apply the agent's patch was made from: export again, and have the agent rebuild its patch from that
-- export), writes the patch inside one undo block ("enth: apply patch", after a checkpoint "enth: state before apply"
-- that holds the instance as it was, so one undo restores it exactly), and the caller verifies with `finish_apply`
-- once the plugin has taken it (or says the plugin could not load it).
--
-- With a time selection the export also captures the passage (lane CAP, `enth_capture.lua`), adding
--   <guid>.capture.json   REAPER's account of what the instance plays there (enth.reaper-capture/1)
--   <guid>.perf.json      the performance `enth perf from-reaper` builds from it (enth.perf/1)
--   <guid>.receipt.json   where it came from and what it cannot carry (enth.perf-from-reaper/1)
--
-- Loading the actions: Actions > Show action list > New action > Load ReaScript, once for `enth_export_patch.lua` and
-- once for `enth_apply_patch.lua`, with this file and `enth_capture.lua` in the same folder (REAPER 6.71 or later).
-- Install the five scripts together with `enth rpp scripts --to DIR` (any folder REAPER can open; keep them in one folder).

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

-- Lane FXA (review F12): four characters at a time into a byte buffer that becomes a string every few thousand
-- bytes; the state of a patch with a stored sound is half a megabyte of base64, which a byte-at-a-time decode took
-- a quarter of a second for. Only the alphabet counts: padding and anything else is skipped.
-- `pause` (optional) is called every few thousand bytes: the watch's decode spreads over several deferred calls.
function M.b64_decode(text, pause)
  if text:find("[^%w%+/]") then text = text:gsub("[^%w%+/]", "") end
  local V, byte, char, unpack = B64_INDEX, string.byte, string.char, table.unpack
  local n = #text
  local full = n - n % 4
  local out, buf, k = {}, {}, 0
  for i = 1, full, 4 do
    local a, b, c, d = byte(text, i, i + 3)
    local x = (V[a] << 18) | (V[b] << 12) | (V[c] << 6) | V[d]
    buf[k + 1], buf[k + 2], buf[k + 3] = x >> 16, (x >> 8) & 255, x & 255
    k = k + 3
    if k >= 3000 then
      out[#out + 1] = char(unpack(buf, 1, k))
      k = 0
      if pause then pause() end
    end
  end
  local r = n - full
  if r >= 2 then
    local a, b, c = byte(text, full + 1, full + 3)
    local x = (V[a] << 18) | (V[b] << 12) | ((c and V[c] or 0) << 6)
    buf[k + 1] = x >> 16
    k = k + 1
    if r == 3 then
      buf[k + 1] = (x >> 8) & 255
      k = k + 1
    end
  end
  if k > 0 then out[#out + 1] = char(unpack(buf, 1, k)) end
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

-- ---- the hash ------------------------------------------------------------------------------------------------------

M.FP2 = "fp2:"
M.HOST_PARAMS = 72
M.MACROS = 8

local function fnv(text, pause)
  local h, P, byte = 0xcbf29ce484222325, 0x100000001b3, string.byte
  local n = #text
  local i = 1
  -- Eight bytes per call into C (lane FXA, review F12): the same hash, a third of the time.
  while i + 7 <= n do
    if pause and i & 16383 == 1 then pause() end
    local a, b, c, d, e, f, g, k = byte(text, i, i + 7)
    h = (h ~ a) * P
    h = (h ~ b) * P
    h = (h ~ c) * P
    h = (h ~ d) * P
    h = (h ~ e) * P
    h = (h ~ f) * P
    h = (h ~ g) * P
    h = (h ~ k) * P
    i = i + 8
  end
  while i <= n do
    h = (h ~ byte(text, i)) * P
    i = i + 1
  end
  return h
end

-- FNV-1a 64 of the text's bytes (Lua 5.4 integers wrap, as the hash wants): `fnv1a64:` and 16 hex digits (scheme 1's
-- patch fingerprint).
function M.fnv1a64(text)
  return string.format("fnv1a64:%016x", fnv(text))
end

-- ---- JSON: just enough to find and replace one value -----------------------------------------------------------------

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
    -- To the next quote or backslash in one call (lane FXA, review F12: a stored sound is one long string).
    local j = s:find('["\\]', i)
    if not j then error("bad JSON: an open string") end
    if s:byte(j) == 92 then i = j + 2 else return j + 1 end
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

local SIMPLE_ESCAPES = { ['"'] = '"', ["\\"] = "\\", ["/"] = "/", b = "\b", f = "\f", n = "\n", r = "\r", t = "\t" }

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
      local simple = SIMPLE_ESCAPES[e]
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

-- In the array at i, element k (from 0): its first index and the index just past it.
local function element(s, i, k)
  i = ws(s, i)
  if s:byte(i) ~= 91 then error("bad JSON: an array expected") end
  i = i + 1
  local n = 0
  while true do
    i = ws(s, i)
    local c = s:byte(i)
    if c == 93 or c == nil then return nil end
    if c == 44 then
      i = i + 1
    else
      local vs, ve = skip_value(s, i)
      if n == k then return vs, ve end
      n = n + 1
      i = ve
    end
  end
end

-- The scanners, for the REAPER scenario's checks (xtask/reaper/exchange.lua reads the shared fingerprint vectors).
M.json_member = member
M.json_element = element

-- ---- the fingerprint -----------------------------------------------------------------------------------------------

-- Slot `slot`'s address (from 1) in the patch text, or nil.
local function slot_address(s, slot)
  local ss = member(s, 1, "slots")
  if not ss then return nil end
  local vs, ve = member(s, ss, tostring(slot))
  if not vs or s:byte(vs) ~= 34 then return nil end
  return M.json_unescape(s:sub(vs + 1, ve - 2))
end

-- Where host parameter p's value is in the patch text (from 0: 0-7 the macros, 8-71 the slots), or nil.
local function host_value_span(s, p)
  if p < M.MACROS then
    local ms = member(s, 1, "macros")
    if not ms then return nil end
    local es = element(s, ms, p)
    if not es then return nil end
    return member(s, es, "value")
  end
  if p >= M.HOST_PARAMS then return nil end
  local addr = slot_address(s, p - M.MACROS + 1)
  if not addr then return nil end
  local target, param = addr:match("^([^.]*)%.(.*)$")
  if not target then return nil end
  if target == "voice" or target == "master" then
    local ts = member(s, 1, target)
    if not ts then return nil end
    return member(s, ts, param)
  end
  for _, section in ipairs({ "generators", "voice_fx", "fx", "modulators" }) do
    local ss = member(s, 1, section)
    if ss then
      local k = 0
      while true do
        local es = element(s, ss, k)
        if not es then break end
        local is, ie = member(s, es, "id")
        if is and s:byte(is) == 34 and M.json_unescape(s:sub(is + 1, ie - 2)) == target then
          local ps = member(s, es, "params")
          if not ps then return nil end
          return member(s, ps, param)
        end
        k = k + 1
      end
    end
  end
  return nil
end

-- The patch text with the value of each host parameter in `driven` (0-71) replaced by `null`: what the fingerprint is
-- taken over. A value the text does not hold changes nothing.
function M.host_normalised(patch, driven)
  local spans = {}
  for _, p in ipairs(driven or {}) do
    local ok, vs, ve = pcall(host_value_span, patch, p)
    if ok and vs then spans[#spans + 1] = { vs, ve } end
  end
  table.sort(spans, function(a, b)
    if a[1] ~= b[1] then return a[1] < b[1] end
    return a[2] < b[2]
  end)
  local out, at = {}, 1
  for _, sp in ipairs(spans) do
    if sp[1] >= at then
      out[#out + 1] = patch:sub(at, sp[1] - 1)
      out[#out + 1] = "null"
      at = sp[2]
    end
  end
  out[#out + 1] = patch:sub(at)
  return table.concat(out)
end

-- The patch fingerprint, scheme 2: `fp2:` and FNV-1a 64 of the normalised text, 16 hex digits.
function M.fingerprint(patch, driven, pause)
  local text = M.host_normalised(patch, driven)
  if pause then pause() end
  return string.format("%s%016x", M.FP2, fnv(text, pause))
end

-- 2 for `fp2:` and 16 hex digits, 1 for `fnv1a64:` and 16, else nil.
function M.fingerprint_scheme(text)
  if not text then return nil end
  if text:match("^fp2:%x+$") and #text == 20 then return 2 end
  if text:match("^fnv1a64:%x+$") and #text == 24 then return 1 end
  return nil
end

-- ---- the instance ----------------------------------------------------------------------------------------------------

local function envelope_active(env)
  local ok, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
  if not ok then return true end
  return chunk:match("\nACT (%d)") ~= "0"
end

-- The host parameters (0-71) an active automation envelope drives, sorted.
function M.driven(track, fx)
  local out = {}
  local n = math.min(M.HOST_PARAMS, reaper.TrackFX_GetNumParams(track, fx))
  for p = 0, n - 1 do
    local env = reaper.GetFXEnvelope(track, fx, p, false)
    if env and envelope_active(env) then out[#out + 1] = p end
  end
  return out
end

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

-- The instance's state as REAPER hands it out: its format, the config key and the base64 text. nil and why if not.
-- `format` (from an earlier read) saves asking for it again.
function M.chunk(track, fx, format)
  format = format or M.format_of(track, fx)
  if not format then return nil, "not an enth instance" end
  local key = format == "CLAP" and "clap_chunk" or "vst_chunk"
  local ok, b64 = reaper.TrackFX_GetNamedConfigParm(track, fx, key)
  if not ok or b64 == "" then return nil, "REAPER gave no " .. key .. " (REAPER 6.71 or later is needed)" end
  return format, key, b64
end

-- The `patch_unloaded` object of the instance's `enth` field (lane FXA, review F2): the plugin could not load the
-- patch it holds and plays its init patch, or a round or a lesson refused a patch (`M.refused_in_round`). A table
-- {code, error, hint, engine, kinds, refused, json} or nil; `refused` (review 8, F1) names the text a round or a lesson
-- refused (`fnv1a64:` of its bytes), and its presence says the state's patch is the one that plays (`M.kept_own`).
local function unloaded_of(enth)
  if enth == "" then return nil end
  local ok, vs, ve = pcall(member, enth, 1, "patch_unloaded")
  if not ok or not vs or enth:byte(vs) ~= 123 then return nil end
  local obj = enth:sub(vs, ve - 1)
  local function text(key)
    local a, b = member(obj, 1, key)
    return a and obj:byte(a) == 34 and M.json_unescape(obj:sub(a + 1, b - 2)) or nil
  end
  local ok2, u = pcall(function()
    local ka, kb = member(obj, 1, "kinds")
    return { code = text("code") or "?", error = text("error") or "?", hint = text("hint") or "",
      engine = text("engine") or "?", kinds = ka and tonumber(obj:sub(ka, kb - 1)) or nil, refused = text("refused"),
      json = obj }
  end)
  return ok2 and u or { code = "?", error = "?", hint = "", engine = "?", json = obj }
end

-- Whether `unloaded` (a `patch_unloaded` table) is a host load a Recreate round or a lesson open in the instance
-- refused (lane FXC's `experimental_refused`: the patch holds an experimental module): then the round's or the lesson's
-- own patch plays, not the init patch (`enth rpp` says the same of a saved project, crates/enth-cli/src/rpp.rs).
function M.refused_in_round(unloaded)
  return unloaded ~= nil and unloaded.code == "experimental_refused"
end

-- Whether a round's or a lesson's refusal kept the instance's own patch in its state (a plugin built since review 8,
-- F1: the flag names the refused text): the state's patch is then the round's or the lesson's, the one that plays.
-- An older build's refusal kept the refused text there instead.
function M.kept_own(unloaded)
  return M.refused_in_round(unloaded) and unloaded.refused ~= nil
end

-- The state REAPER handed out (`M.chunk`), decoded: the chunk's parts, the patch text and its fingerprint over
-- `driven` (`M.driven`). nil and why if it is not a state this script knows. `pause` as for `M.b64_decode`.
function M.decode(format, key, b64, driven, pause)
  pause = pause or function() end
  local bytes = M.b64_decode(b64, pause)
  pause()
  local len
  if format == "CLAP" then len = string.unpack("<i8", bytes, 1) else len = string.unpack("<I4", bytes, 1) end
  local json = bytes:sub(9, 8 + len)
  if #json ~= len or json:sub(1, 1) ~= "{" then return nil, "the state is not the layout this script knows" end
  local okf, fs = pcall(member, json, 1, "fields")
  if not okf or not fs then return nil, "the state has no fields" end
  local ps, pe = member(json, fs, "patch")
  if not ps or json:byte(ps) ~= 34 then return nil, "the state has no patch" end
  pause()
  local patch = M.json_unescape(json:sub(ps + 1, pe - 2))
  pause()
  -- The `enth` field (the instance's own settings: its bend range is in its `midi` object), for the capture.
  local es, ee = member(json, fs, "enth")
  local enth = (es and json:byte(es) == 34) and M.json_unescape(json:sub(es + 1, ee - 2)) or ""
  return {
    format = format,
    key = key,
    b64 = b64,
    prefix = bytes:sub(1, 8),
    json = json,
    rest = bytes:sub(9 + len),
    ps = ps,
    pe = pe,
    patch = patch,
    enth = enth,
    unloaded = unloaded_of(enth),
    driven = driven,
    fingerprint = M.fingerprint(patch, driven, pause),
  }
end

-- The instance's state, read: its format, the chunk's parts, the patch text and its fingerprint, and whether its
-- plugin could not load that patch (`unloaded`). nil and why if not.
function M.read(track, fx)
  local format, key, b64 = M.chunk(track, fx)
  if not format then return nil, key end
  return M.decode(format, key, b64, M.driven(track, fx))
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

-- The exchange record (enth.exchange/3) after `event` ("export", "apply", "undone", "changed" or "not_loaded"),
-- `applied` the apply's facts or nil, `base` the fingerprint the agent's next patch must be made from.
local function record(track, fx, st, event, applied, base)
  local _, name = reaper.GetTrackName(track)
  local _, guid = M.id(track, fx)
  local ap = "null"
  if applied then
    ap = string.format('{"wrote":"%s","before":"%s","exact":%s,"forced":%s}', applied.wrote, applied.before,
      tostring(applied.exact), tostring(applied.forced))
  end
  return string.format(
    '{"schema":"enth.exchange/3","fingerprint":"%s","base":"%s","fx_guid":"%s","format":"%s","track":"%s",'
      .. '"fx_index":%d,"host_params":[%s],"event":"%s","at":"%s","applied":%s,"not_loaded":%s}\n',
    st.fingerprint, base, M.json_escape(guid), st.format, M.json_escape(name or ""), fx,
    table.concat(st.driven or {}, ","), event, os.date("!%Y-%m-%dT%H:%M:%SZ"), ap,
    st.unloaded and st.unloaded.json or "null")
end

-- Writes <dir>/<guid>.patch.json (the patch as the plugin saved it) and <dir>/<guid>.exchange.json. Returns a table
-- {patch_file, record_file, fingerprint, format, unloaded} or nil and why.
function M.export_to(dir, track, fx)
  local st, why = M.read(track, fx)
  if not st then return nil, why end
  local id = M.id(track, fx)
  -- A newer record: a watcher of an earlier apply stops (`M.watch`).
  reaper.SetExtState("enth", "watch:" .. id, "", false)
  local base = dir .. "/" .. id
  local ok, err = write(base .. ".patch.json", st.patch)
  if not ok then return nil, err end
  ok, err = write(base .. ".exchange.json", record(track, fx, st, "export", nil, st.fingerprint))
  if not ok then return nil, err end
  return { patch_file = base .. ".patch.json", record_file = base .. ".exchange.json", fingerprint = st.fingerprint,
    format = st.format, unloaded = st.unloaded }
end

-- The fingerprint the agent's patch was made from, by the record (lane FXA, review F1): its `base`; for a record an
-- older action wrote (no `base`), its `fingerprint` after an export or an apply (/1 and /2 records name no other
-- event). nil and the event when the record cannot say: an older watch rewrote `fingerprint` after an undo or an
-- edit, so it is the instance's later state, not what the patch was made from.
local function made_from(rec)
  local base = rec:match('"base"%s*:%s*"([^"]*)"')
  if base then return base end
  local event = rec:match('"event"%s*:%s*"([^"]*)"')
  if event == nil or event == "export" or event == "apply" then
    return rec:match('"fingerprint"%s*:%s*"([^"]*)"')
  end
  return nil, event
end

M.MAX_PATCH_BYTES = 1 << 20 -- the plugin's cap on its `patch` field (crates/enth-session/src/state.rs)

local AGAIN = 'Run "enth: export patch" again, have the agent rebuild its patch from that export, then apply'

-- Applies <dir>/<guid>.patch.json to the instance in one undo block, if the instance is still at the record's `base`
-- (or `force`). Returns {before, wrote, base (the folder and GUID), from, forced, format}, or nil, why and, when the
-- file holds the instance's patch already, true (nothing to apply); then call `finish_apply` (the plugin may take a
-- moment).
function M.apply_from(dir, track, fx, force)
  local st, why = M.read(track, fx)
  if not st then return nil, why end
  local base = dir .. "/" .. M.id(track, fx)
  local file = base .. ".patch.json"
  local patch = slurp(file)
  if not patch then return nil, "no " .. file .. ": export first" end
  patch = patch:gsub("^%s+", ""):gsub("%s+$", "")
  if patch:sub(1, 1) ~= "{" then return nil, file .. " is not a patch" end
  if #patch > M.MAX_PATCH_BYTES then
    return nil, string.format("%s holds %d bytes, more than the plugin takes (%d): nothing was written", file, #patch,
      M.MAX_PATCH_BYTES)
  end
  local wrote = M.fingerprint(patch, st.driven)
  if wrote == st.fingerprint then
    return nil, string.format("%s holds the instance's patch (%s)", file, wrote), true
  end
  local rec = slurp(base .. ".exchange.json") or ""
  local from, event = made_from(rec)
  if not force then
    if not from then
      if event then
        return nil, string.format('%s.exchange.json was written by an older enth action after the instance changed in '
          .. 'REAPER (event "%s"), so it does not say which patch the agent\'s patch was made from. Nothing was '
          .. "written. %s", base, event, AGAIN)
      end
      return nil, "no fingerprint in " .. base .. ".exchange.json: export first"
    end
    local scheme = M.fingerprint_scheme(from)
    if scheme ~= 2 then
      return nil, string.format("the export's fingerprint %s is %s: export again with this script and apply the "
        .. "agent's patch to that export (nothing was written)", from,
        scheme == 1 and "of scheme 1 (an older enth), which counted automated values" or "not one enth gives")
    end
    if from ~= st.fingerprint then
      return nil, string.format("stale fingerprint: the instance's patch changed in REAPER (an edit, an undo or "
        .. "another apply) since the export or apply the agent's patch was made from: the instance has %s, the "
        .. "patch was made from %s. Nothing was written. %s (or set the ExtState enth/apply_force to 1 to write over "
        .. "the change)", st.fingerprint, from, AGAIN)
    end
  end
  -- REAPER's undo keeps a snapshot of the project at each undo point, and an undo goes back to the snapshot of the
  -- point before. A change that made no undo point (a script's, or a plugin edit REAPER did not record) is not in any
  -- snapshot, so undoing the apply alone could go back past it. A checkpoint first, holding the instance as it is
  -- now: one undo of the apply gives back exactly this patch. A watcher of an earlier apply stops first (`M.watch`).
  reaper.SetExtState("enth", "watch:" .. M.id(track, fx), "", false)
  reaper.Undo_BeginBlock2(0)
  reaper.Undo_EndBlock2(0, M.UNDO_CHECKPOINT, M.UNDO_STATE_FX)
  reaper.Undo_BeginBlock2(0)
  local ok = reaper.TrackFX_SetNamedConfigParm(track, fx, st.key, M.state_with(st, patch))
  reaper.Undo_EndBlock2(0, M.UNDO_NAME, M.UNDO_STATE_FX)
  if not ok then return nil, "REAPER refused the state" end
  return { before = st.fingerprint, wrote = wrote, base = base, from = from, forced = from ~= st.fingerprint,
    format = st.format, text = patch }
end

-- After `apply_from`: true, the new fingerprint, whether the plugin kept the file's text, and (lane FXA, review F2)
-- the plugin's `patch_unloaded` object when it did not load the patch (it plays its init patch, or a round's or a
-- lesson's own patch with `experimental_refused`: Edit > Undo), once the plugin holds a patch other than the one it
-- had, or (review 8, F1) still holds that patch with a flag naming the text written as refused (a round or a lesson
-- open in it keeps its own patch); the record, and the patch file unless a round or a lesson refused it (the agent's
-- patch stays there), are brought up to date. false while not yet.
function M.finish_apply(track, fx, applied)
  local st = M.read(track, fx)
  if not st then return false end
  -- A flag from an earlier refusal names another text: this one is not taken yet. (The text is hashed only then: an
  -- apply of a large patch spends no time on it otherwise.)
  local refused = false
  if M.kept_own(st.unloaded) then
    applied.text_fnv = applied.text_fnv or M.fnv1a64(applied.text)
    refused = st.unloaded.refused == applied.text_fnv
  end
  if not refused and st.fingerprint == applied.before and applied.wrote ~= applied.before then return false end
  if not M.refused_in_round(st.unloaded) then write(applied.base .. ".patch.json", st.patch) end
  applied.facts = { wrote = applied.wrote, before = applied.before, exact = st.fingerprint == applied.wrote,
    forced = applied.forced }
  applied.after = st.fingerprint
  applied.unloaded = st.unloaded
  -- The base the agent's next patch is made from: the applied patch; when it did not load, the patch from before it
  -- (what Edit > Undo gives back, and what the agent's patch was made from).
  applied.made = st.unloaded and applied.before or st.fingerprint
  applied.last = { b64 = st.b64, driven = table.concat(st.driven, ","), event = st.unloaded and "not_loaded" or "apply" }
  write(applied.base .. ".exchange.json", record(track, fx, st, applied.last.event, applied.facts, applied.made))
  return true, st.fingerprint, st.fingerprint == applied.wrote, st.unloaded
end

-- The watch's schedule (lane FXA, review F12). After a project change the instance is read `WATCH_READS[1]` seconds
-- later and, only when that read found the instance as it was (the plugin takes an undo's state a moment after
-- REAPER counts it), again at `WATCH_READS[2]`; while changes keep coming, at most once per `WATCH_EVERY` seconds. A
-- read asks REAPER for the state and compares it with the last one; only a state that differs is decoded, and the
-- decode is spread over deferred calls of at most about `WATCH_SLICE` seconds of work each.
M.WATCH_READS = { 0.3, 2.0 }
M.WATCH_EVERY = 2.0
M.WATCH_SLICE = 0.008

-- A `pause` for `M.decode` inside a coroutine: it yields once `slice` seconds of work have passed since the last
-- resume.
local function pacer(slice)
  local t = reaper.time_precise()
  return function()
    if reaper.time_precise() - t >= slice then
      coroutine.yield()
      t = reaper.time_precise()
    end
  end
end

-- The record's event for a state the watch read. `before` first: a round's or a lesson's refusal by a plugin built
-- since review 8 (F1) leaves the instance's fingerprint where it was (`after` is `before`), so once its flag goes (an
-- undo, the round's end) the instance holds the patch from before the apply.
local function event_of(st, applied)
  if st.unloaded then return "not_loaded" end
  if st.fingerprint == applied.before then return "undone" end
  if st.fingerprint == applied.after then return "apply" end
  return "changed"
end

-- After `finish_apply` (lane ENV, 2026-12-15): keeps the record true while the project stays open. After each change
-- of REAPER's project state (an undo, a redo, an edit: `GetProjectStateChangeCount`), the instance (found again by
-- its GUID) is read on the schedule above; when its fingerprint (or whether its plugin loaded the patch) is no longer
-- what the record has, the record is rewritten: `undone` when it is the fingerprint from before the apply, `apply`
-- when it is the applied one again, `not_loaded` when the plugin holds a patch it could not load, else `changed`.
-- `base` stays the apply's. It stops when the project or the instance is gone, or a newer export or apply of the
-- instance takes over (ExtState "enth"/"watch:<guid>"; running "enth: apply patch" again stops it, see that script).
-- An edit REAPER makes no state change for (a change inside the plugin's own window that the plugin does not report)
-- is seen at the next state change, not before.
function M.watch(track, fx, applied)
  local id, guid = M.id(track, fx)
  local token = string.format("%.6f", reaper.time_precise())
  reaper.SetExtState("enth", "watch:" .. id, token, false)
  local proj = reaper.EnumProjects(-1)
  local count = reaper.GetProjectStateChangeCount(proj)
  local last = applied.last or {}
  last.fingerprint = applied.after
  local at = fx
  local due, waiting, last_read = {}, nil, 0
  local job -- the decode in progress (a coroutine)
  -- One read: false when the instance is gone; "same" when REAPER hands out the state it did last time.
  local function read()
    if reaper.TrackFX_GetFXGUID(track, at) ~= guid then
      at = nil
      for i = 0, reaper.TrackFX_GetCount(track) - 1 do
        if reaper.TrackFX_GetFXGUID(track, i) == guid then
          at = i
          break
        end
      end
      if not at then return false end
    end
    local format, key, b64 = M.chunk(track, at, applied.format)
    if not format then return true end
    local driven = M.driven(track, at)
    local dk = table.concat(driven, ",")
    -- The cheap check: the same state and the same automation is the same record.
    if b64 == last.b64 and dk == last.driven then return "same" end
    last.b64, last.driven = b64, dk
    local where = at
    job = coroutine.create(function()
      local st = M.decode(format, key, b64, driven, pacer(M.WATCH_SLICE))
      if not st then return end
      local event = event_of(st, applied)
      if st.fingerprint ~= last.fingerprint or event ~= last.event then
        last.fingerprint, last.event = st.fingerprint, event
        write(applied.base .. ".exchange.json", record(track, where, st, event, applied.facts, applied.made))
      end
    end)
    return true
  end
  local function tick()
    if reaper.GetExtState("enth", "watch:" .. id) ~= token then return end
    if not reaper.ValidatePtr(proj, "ReaProject*") or not reaper.ValidatePtr2(proj, track, "MediaTrack*") then return end
    if job then
      -- The decode goes on: one slice per deferred call.
      local ok = coroutine.resume(job)
      if not ok or coroutine.status(job) == "dead" then job = nil end
      reaper.defer(tick)
      return
    end
    local now = reaper.time_precise()
    local c = reaper.GetProjectStateChangeCount(proj)
    if c ~= count then
      count = c
      due = { now + M.WATCH_READS[1], now + M.WATCH_READS[2] }
      waiting = waiting or now
    end
    local go = false
    if due[1] and now >= due[1] then
      table.remove(due, 1)
      go = true
    end
    -- A stream of changes keeps moving the reads on: one read per WATCH_EVERY all the same.
    if waiting and now - waiting >= M.WATCH_EVERY and now - last_read >= M.WATCH_EVERY then go = true end
    if go then
      waiting, last_read = nil, now
      local seen = read()
      if not seen then return end
      -- A read that found a new state needs no second one.
      if seen ~= "same" then due = {} end
    end
    reaper.defer(tick)
  end
  reaper.defer(tick)
end

return M
