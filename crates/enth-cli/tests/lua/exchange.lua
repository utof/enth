-- `scripts/reaper/enth_exchange.lua`, the library behind "enth: export patch" and "enth: apply patch": its pure parts
-- against the CLI's numbers, the state layouts, and the apply rules (which record lets an apply in, what it refuses),
-- on the stub REAPER. Lane HRN, 2026-12-19 (review rv7's F2: the scripts had no test that ran them).

local T = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/testing.lua")
local S = dofile(os.getenv("ENTH_LUA_TESTS") .. "/lib/reaper_stub.lua")
local SCRIPTS = T.env("ENTH_SCRIPTS")
local X = dofile(SCRIPTS .. "/enth_exchange.lua")

-- A patch with macros and slots, as the plugin saves it (the part the fingerprint reads).
local PATCH = '{"schema":1,"engine":"0.4.0","meta":{"name":"T"},"macros":[{"name":"Bright","value":0.25},'
  .. '{"value":0.5}],"slots":{"1":"filter1.cutoff","2":"voice.glide"},"voice":{"glide":10.0},'
  .. '"generators":[{"id":"osc1","kind":"osc","params":{"semi":0.0}}],'
  .. '"voice_fx":[{"id":"filter1","kind":"svf","params":{"cutoff":1200.0}}]}'

T.test("fnv1a64 gives the CLI's values", function()
  T.eq(X.fnv1a64(""), "fnv1a64:cbf29ce484222325")
  T.eq(X.fnv1a64("a"), "fnv1a64:af63dc4c8601ec8c")
  T.eq(X.fnv1a64("foobar"), "fnv1a64:85944171f73967e8")
  -- Longer than the eight-byte loop, with a tail.
  local long = string.rep("enth", 9) .. "!"
  local h, P = 0xcbf29ce484222325, 0x100000001b3
  for i = 1, #long do h = (h ~ long:byte(i)) * P end
  T.eq(X.fnv1a64(long), string.format("fnv1a64:%016x", h))
end)

T.test("the shared fingerprint vectors hold (the cases enth-cli's unit test reads)", function()
  local vectors = T.decode(T.slurp(T.env("ENTH_VECTORS")))
  local n = 0
  for _, case in ipairs(vectors.cases) do
    local driven = {}
    for _, p in ipairs(case.driven) do driven[#driven + 1] = p end
    T.eq(X.host_normalised(case.patch, driven), case.normalised, case.what .. ": normalised")
    T.eq(X.fingerprint(case.patch, driven), case.fingerprint, case.what .. ": fingerprint")
    n = n + 1
  end
  T.yes(n >= 6, "at least six cases, got " .. n)
end)

T.test("fingerprint schemes are told apart", function()
  T.eq(X.fingerprint_scheme("fp2:85944171f73967e8"), 2)
  T.eq(X.fingerprint_scheme("fnv1a64:85944171f73967e8"), 1)
  T.eq(X.fingerprint_scheme("fp2:85944171"), nil)
  T.eq(X.fingerprint_scheme("FP2:85944171f73967e8"), nil)
  T.eq(X.fingerprint_scheme(nil), nil)
end)

T.test("host-driven values are left out: macros and slots, and only those", function()
  local text = X.host_normalised(PATCH, { 0, 8, 9, 40 })
  T.has(text, '{"name":"Bright","value":null}')
  T.has(text, '{"value":0.5}', "macro 2 is not driven")
  T.has(text, '"cutoff":null', "slot 1 points at filter1.cutoff")
  T.has(text, '"glide":null', "slot 2 points at voice.glide")
  T.has(text, '"semi":0.0', "nothing else changes")
  -- A slot with no address (slot 33, p 40) and a driven set that is empty change nothing.
  T.eq(X.host_normalised(PATCH, {}), PATCH)
  T.eq(X.host_normalised(PATCH, { 40, 71, 72 }), PATCH)
  T.yes(X.fingerprint(PATCH, { 0 }) ~= X.fingerprint(PATCH, {}), "a driven macro changes the fingerprint")
  -- The driven value itself does not count.
  local moved = PATCH:gsub('"value":0.25', '"value":0.75')
  T.eq(X.fingerprint(moved, { 0 }), X.fingerprint(PATCH, { 0 }))
  T.yes(X.fingerprint(moved, {}) ~= X.fingerprint(PATCH, {}), "an undriven macro move counts")
end)

T.test("base64 decodes and encodes RFC 4648's vectors and round-trips any bytes", function()
  local vectors = { [""] = "", f = "Zg==", fo = "Zm8=", foo = "Zm9v", foob = "Zm9vYg==", fooba = "Zm9vYmE=",
    foobar = "Zm9vYmFy" }
  for plain, coded in pairs(vectors) do
    T.eq(X.b64_encode(plain), coded, "encode " .. plain)
    T.eq(X.b64_decode(coded), plain, "decode " .. coded)
  end
  -- REAPER's chunks may carry line breaks; the decoder skips anything outside the alphabet.
  T.eq(X.b64_decode("Zm9v\nYmFy\r\n"), "foobar")
  for len = 0, 5000, 97 do
    local s = {}
    for i = 1, len do s[i] = string.char((i * 37 + 11) % 256) end
    s = table.concat(s)
    T.eq(X.b64_decode(X.b64_encode(s)), s, "length " .. len)
    T.eq(X.b64_encode(s), T.b64(s), "the test's own encoder agrees at length " .. len)
  end
end)

T.test("JSON escaping round-trips control characters, quotes and UTF-8", function()
  local text = 'a "quoted" \\ line\nwith\ttabs, \1 a control and caf\195\169 \240\159\152\128'
  T.eq(X.json_unescape(X.json_escape(text)), text)
  T.eq(X.json_unescape("\\u00e9\\ud83d\\ude00\\/"), "\195\169\240\159\152\128/")
  T.eq(T.decode(T.quote(text)), text, "the test's own reader agrees")
  T.eq(T.decode('"' .. X.json_escape(text) .. '"'), text, "the script's escaping is JSON")
end)

T.test("a CLAP state and a VST3 state decode to the patch, the enth field and the flag", function()
  for _, format in ipairs({ "CLAP", "VST3" }) do
    local flag = { code = "unknown_kind", error = 'generators[0].kind: unknown module kind "nope"',
      hint = "a newer patch needs a newer enth", engine = "0.4.0", kinds = 31 }
    local b64 = S.chunk(format, PATCH, S.enth_field(flag))
    local st = X.decode(format, format == "CLAP" and "clap_chunk" or "vst_chunk", b64, { 0 })
    T.eq(st.patch, PATCH, format .. " patch")
    T.eq(st.fingerprint, X.fingerprint(PATCH, { 0 }), format .. " fingerprint")
    T.eq(st.unloaded.code, "unknown_kind", format .. " code")
    T.eq(st.unloaded.error, flag.error, format .. " error")
    T.eq(st.unloaded.kinds, 31, format .. " kinds")
    T.eq(st.unloaded.engine, "0.4.0", format .. " engine")
    T.eq(T.decode(st.unloaded.json).hint, flag.hint, format .. " the flag's own JSON")
    local plain = X.decode(format, "x", S.chunk(format, PATCH, S.enth_field()), {})
    T.eq(plain.unloaded, nil, format .. ": no flag, no unloaded")
    -- A state with the patch replaced keeps the rest byte for byte.
    local other = PATCH:gsub('"semi":0.0', '"semi":7.0')
    local back = S.read_chunk(format, X.state_with(st, other))
    T.eq(back.patch, other, format .. " the new patch")
    T.eq(back.enth, S.enth_field(flag), format .. " the enth field is kept")
    T.eq(back.tail, format == "CLAP" and "" or string.rep("\0", 8), format .. " what follows the JSON")
    if format == "VST3" then
      T.eq(string.unpack("<I4", T.unb64(X.state_with(st, other)), 5), 1, "VST3's second word")
    end
  end
  T.eq(select(2, X.decode("CLAP", "clap_chunk", T.b64(string.pack("<i8", 3) .. "abc"), {})),
    "the state is not the layout this script knows")
end)

-- ---- apply, on the stub ----------------------------------------------------------------------------------------------

-- A project with one enth instance holding PATCH (macro 1 automated), exported; returns the stub, track, fx and dir.
local function exported(format)
  local st = S.new()
  local track = st:track("Bass")
  track.selected = true
  local fx = st:enth(track, { format = format or "CLAP", patch = PATCH })
  st:envelope(fx, 0, { { 0, 0 }, { 2, 1 } })
  local dir = X.exchange_dir()
  local done = assert(X.export_to(dir, track, 0))
  return st, track, fx, dir, done
end

T.test("export writes the patch and an exchange/3 record whose base is its fingerprint", function()
  local st, _, fx, dir, done = exported()
  T.eq(dir, st.dir .. "/enth-exchange", "the folder beside the project")
  T.eq(T.slurp(done.patch_file), PATCH)
  local rec = T.decode(T.slurp(done.record_file))
  T.eq(rec.schema, "enth.exchange/3")
  T.eq(rec.event, "export")
  T.eq(rec.fingerprint, X.fingerprint(PATCH, { 0 }))
  T.eq(rec.base, rec.fingerprint)
  T.eq(rec.fx_guid, fx.guid)
  T.eq(rec.format, "CLAP")
  T.eq(rec.track, "Bass")
  T.eq(#rec.host_params, 1)
  T.eq(rec.host_params[1], 0)
  T.eq(rec.not_loaded, T.null)
  -- The ExtState folder wins over the project's.
  local other = T.fresh_dir("exchange-elsewhere")
  reaper.SetExtState("enth", "exchange_dir", other)
  T.eq(X.exchange_dir(), other)
end)

T.test("apply writes the file in one undo point above a checkpoint, then finish_apply records it", function()
  local st, track, fx, dir = exported("VST3")
  local file = dir .. "/" .. X.id(track, 0) .. ".patch.json"
  local new = PATCH:gsub('"semi":0.0', '"semi":7.0')
  T.spit(file, "\n" .. new .. "\n")
  local applied = assert(X.apply_from(dir, track, 0, false))
  T.eq(applied.forced, false)
  T.eq(st.undo[#st.undo - 1], "enth: state before apply")
  T.eq(st.undo[#st.undo], "enth: apply patch")
  T.eq(st.undo_blocks, 0, "every undo block closed")
  T.eq(fx.patch, new, "the instance holds the file's patch (surrounding blank lines trimmed)")
  local ok, fp, exact, unloaded = X.finish_apply(track, 0, applied)
  T.yes(ok, "finished")
  T.eq(fp, X.fingerprint(new, { 0 }))
  T.eq(exact, true)
  T.eq(unloaded, nil)
  local rec = T.decode(T.slurp(dir .. "/" .. X.id(track, 0) .. ".exchange.json"))
  T.eq(rec.event, "apply")
  T.eq(rec.base, fp, "the next patch is made from the applied one")
  T.eq(rec.applied.before, X.fingerprint(PATCH, { 0 }))
  T.eq(rec.applied.exact, true)
end)

T.test("apply refuses a changed instance, an older record, scheme 1 and a file that is not a patch", function()
  local st, track, fx, dir = exported()
  local id = X.id(track, 0)
  local file, recfile = dir .. "/" .. id .. ".patch.json", dir .. "/" .. id .. ".exchange.json"
  local new = PATCH:gsub('"semi":0.0', '"semi":7.0')
  T.spit(file, new)
  -- The musician moved macro 2 (not automated) after the export.
  fx.patch = PATCH:gsub('"value":0.5', '"value":0.7')
  local writes = fx.writes
  local applied, why = X.apply_from(dir, track, 0, false)
  T.eq(applied, nil)
  T.has(why, "stale fingerprint")
  T.has(why, 'Run "enth: export patch" again')
  T.eq(fx.writes, writes, "nothing was written")
  T.eq(#st.undo, 0, "no undo point")
  -- Forced, it writes, and says so.
  local forced = assert(X.apply_from(dir, track, 0, true))
  T.eq(forced.forced, true)
  -- An older action's record written after an undo has no base: refused with the event named.
  fx.patch = PATCH
  T.spit(file, new)
  T.spit(recfile, '{"schema":"enth.exchange/2","fingerprint":"' .. X.fingerprint(PATCH, { 0 }) .. '","event":"undone"}')
  applied, why = X.apply_from(dir, track, 0, false)
  T.eq(applied, nil)
  T.has(why, 'event "undone"')
  -- An older record after an export: its fingerprint is the base.
  T.spit(recfile, '{"schema":"enth.exchange/2","fingerprint":"' .. X.fingerprint(PATCH, { 0 }) .. '","event":"export"}')
  T.yes(X.apply_from(dir, track, 0, false), "a /2 export record still lets the apply in")
  -- Scheme 1.
  fx.patch = PATCH
  T.spit(recfile, '{"schema":"enth.exchange/1","fingerprint":"' .. X.fnv1a64(PATCH) .. '","event":"export"}')
  applied, why = X.apply_from(dir, track, 0, false)
  T.eq(applied, nil)
  T.has(why, "of scheme 1")
  -- No record, a file that is not a patch, one too large, one that is the instance's patch already.
  os.remove(recfile)
  applied, why = X.apply_from(dir, track, 0, false)
  T.has(why, "export first")
  T.spit(file, "not json")
  T.has(select(2, X.apply_from(dir, track, 0, false)), "is not a patch")
  T.spit(file, '{"x":"' .. string.rep("a", X.MAX_PATCH_BYTES) .. '"}')
  T.has(select(2, X.apply_from(dir, track, 0, false)), "more than the plugin takes")
  T.spit(file, PATCH)
  local none, said, same = X.apply_from(dir, track, 0, false)
  T.eq(none, nil)
  T.eq(same, true, "nothing to apply")
  T.has(said, "holds the instance's patch")
end)

T.test("a patch the plugin does not load: the record says not_loaded and keeps the base from before", function()
  local _, track, fx, dir = exported()
  fx.loads = function(p)
    if p:find('"kind":"nope"', 1, true) then
      return { code = "unknown_kind", error = "generators[0].kind: unknown", hint = "update enth" }
    end
  end
  local bad = PATCH:gsub('"kind":"osc"', '"kind":"nope"')
  T.spit(dir .. "/" .. X.id(track, 0) .. ".patch.json", bad)
  local applied = assert(X.apply_from(dir, track, 0, false))
  local ok, _, _, unloaded = X.finish_apply(track, 0, applied)
  T.yes(ok)
  T.eq(unloaded.code, "unknown_kind")
  local rec = T.decode(T.slurp(dir .. "/" .. X.id(track, 0) .. ".exchange.json"))
  T.eq(rec.event, "not_loaded")
  T.eq(rec.not_loaded.code, "unknown_kind")
  T.eq(rec.base, X.fingerprint(PATCH, { 0 }), "the base is the patch from before (what Edit > Undo gives back)")
end)

T.test("the watch rewrites the record after an undo, a redo and an edit, and stops when told", function()
  local st, track, fx, dir = exported()
  local id = X.id(track, 0)
  local new = PATCH:gsub('"semi":0.0', '"semi":7.0')
  T.spit(dir .. "/" .. id .. ".patch.json", new)
  local applied = assert(X.apply_from(dir, track, 0, false))
  assert(X.finish_apply(track, 0, applied))
  X.watch(track, 0, applied)
  local function event_after(change)
    change()
    st.changes = st.changes + 1
    st:run(200)
    return T.decode(T.slurp(dir .. "/" .. id .. ".exchange.json"))
  end
  -- The stub's queue is drained in run(); the watch re-arms itself, so run() stops at its cap.
  local rec = event_after(function() fx.patch = PATCH end)
  T.eq(rec.event, "undone")
  T.eq(rec.fingerprint, X.fingerprint(PATCH, { 0 }))
  rec = event_after(function() fx.patch = new end)
  T.eq(rec.event, "apply")
  rec = event_after(function() fx.patch = new:gsub('"value":0.5', '"value":0.9') end)
  T.eq(rec.event, "changed")
  T.eq(rec.base, X.fingerprint(new, { 0 }), "the watch never moves the base")
  -- A newer export stops it: the next change is not written.
  X.export_to(dir, track, 0)
  local before = T.slurp(dir .. "/" .. id .. ".exchange.json")
  st:run(50)
  T.eq(#st.queue, 0, "the watch ended")
  fx.patch = PATCH
  st.changes = st.changes + 1
  st:run(50)
  T.eq(T.slurp(dir .. "/" .. id .. ".exchange.json"), before)
end)

T.test("selected: the first enth instance on the first selected track, else why not", function()
  local st = S.new()
  local t1 = st:track("Drums")
  local _ = t1
  local t2 = st:track("Bass")
  table.insert(t2.fx, { kind = "other", guid = "{OTHER}", name = "CLAP: other" })
  st:enth(t2, {})
  local track, fx = X.selected()
  T.eq(track, nil)
  T.has(fx, "select a track with enth on it")
  t2.selected = true
  track, fx = X.selected()
  T.eq(track, t2)
  T.eq(fx, 1, "the plugin before it is skipped")
end)

T.done()
