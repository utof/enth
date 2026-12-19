-- A small test runner for the REAPER scripts' Lua tests (crates/enth-cli/tests/lua_scripts.rs runs each test file
-- with a Lua 5.4 interpreter; lane HRN, 2026-12-19). Test-only code: a JSON reader and writer and base64 of its own,
-- written apart from the scripts under test, so a bug in theirs cannot hide in the fixtures.
--
-- Each test prints `ok<TAB>name` or `FAIL<TAB>name<TAB>why`; `T.done()` prints `summary<TAB>passed<TAB>failed` and
-- exits 0 only when nothing failed. Settings come from the environment (`T.env`), set by the Rust test.

local T = { passed = 0, failed = 0 }

function T.env(name)
  local v = os.getenv(name)
  if v == nil or v == "" then error("the test needs the environment variable " .. name, 2) end
  return v
end

local function show(v)
  if type(v) == "string" then return string.format("%q", v) end
  return tostring(v)
end

function T.test(name, fn)
  local ok, err = xpcall(fn, debug.traceback)
  if ok then
    T.passed = T.passed + 1
    print("ok\t" .. name)
  else
    T.failed = T.failed + 1
    print("FAIL\t" .. name .. "\t" .. (tostring(err):gsub("\n", "\n\t")))
  end
end

function T.eq(got, want, what)
  if got ~= want then
    error(string.format("%s: expected %s, got %s", what or "value", show(want), show(got)), 2)
  end
end

function T.yes(v, what)
  if not v then error((what or "expected a true value") .. " (got " .. show(v) .. ")", 2) end
  return v
end

function T.has(text, part, what)
  if type(text) ~= "string" or not text:find(part, 1, true) then
    error(string.format("%s: %s does not contain %s", what or "text", show(text), show(part)), 2)
  end
end

function T.lacks(text, part, what)
  if type(text) == "string" and text:find(part, 1, true) then
    error(string.format("%s: %s contains %s", what or "text", show(text), show(part)), 2)
  end
end

function T.done()
  print(string.format("summary\t%d\t%d", T.passed, T.failed))
  os.exit(T.failed == 0 and 0 or 1)
end

-- ---- files ---------------------------------------------------------------------------------------------------------

function T.slurp(path)
  local f = io.open(path, "rb")
  if not f then return nil end
  local text = f:read("a")
  f:close()
  return text
end

function T.spit(path, text)
  local f = assert(io.open(path, "wb"))
  f:write(text)
  f:close()
end

-- A fresh, empty folder under ENTH_LUA_TMP.
function T.fresh_dir(name)
  local dir = T.env("ENTH_LUA_TMP") .. "/" .. name
  os.execute("rm -rf '" .. dir .. "' && mkdir -p '" .. dir .. "'")
  return dir
end

-- ---- base64 --------------------------------------------------------------------------------------------------------

local ALPHA = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"

function T.b64(bytes)
  local out = {}
  for i = 1, #bytes, 3 do
    local a, b, c = bytes:byte(i, i + 2)
    local n = a * 65536 + (b or 0) * 256 + (c or 0)
    local d = { n // 262144 % 64, n // 4096 % 64, n // 64 % 64, n % 64 }
    out[#out + 1] = ALPHA:sub(d[1] + 1, d[1] + 1) .. ALPHA:sub(d[2] + 1, d[2] + 1)
      .. (b and ALPHA:sub(d[3] + 1, d[3] + 1) or "=") .. (c and ALPHA:sub(d[4] + 1, d[4] + 1) or "=")
  end
  return table.concat(out)
end

function T.unb64(text)
  local out, bits, n = {}, 0, 0
  for ch in text:gmatch("[%w%+/]") do
    bits = bits * 64 + (ALPHA:find(ch, 1, true) - 1)
    n = n + 6
    if n >= 8 then
      n = n - 8
      out[#out + 1] = string.char(bits // (1 << n) % 256)
      bits = bits % (1 << n)
    end
  end
  return table.concat(out)
end

-- ---- JSON ----------------------------------------------------------------------------------------------------------

T.null = setmetatable({}, { __tostring = function() return "null" end })

local ESC = { ['"'] = '\\"', ["\\"] = "\\\\", ["\n"] = "\\n", ["\r"] = "\\r", ["\t"] = "\\t", ["\b"] = "\\b",
  ["\f"] = "\\f" }

function T.quote(s)
  return '"' .. s:gsub('[%c"\\]', function(c) return ESC[c] or string.format("\\u%04x", c:byte()) end) .. '"'
end

-- Objects with `__order` keep their key order; tables with `n` or a [1] are arrays.
function T.encode(v)
  local ty = type(v)
  if v == nil or v == T.null then return "null" end
  if ty == "boolean" then return tostring(v) end
  if ty == "number" then
    if math.type(v) == "integer" then return string.format("%d", v) end
    return string.format("%.17g", v)
  end
  if ty == "string" then return T.quote(v) end
  if v.__order then
    local parts = {}
    for _, k in ipairs(v.__order) do
      if v[k] ~= nil then parts[#parts + 1] = T.quote(k) .. ":" .. T.encode(v[k]) end
    end
    return "{" .. table.concat(parts, ",") .. "}"
  end
  if v.__array or v[1] ~= nil then
    local parts = {}
    for i = 1, #v do parts[i] = T.encode(v[i]) end
    return "[" .. table.concat(parts, ",") .. "]"
  end
  local keys = {}
  for k in pairs(v) do keys[#keys + 1] = k end
  table.sort(keys)
  local parts = {}
  for _, k in ipairs(keys) do parts[#parts + 1] = T.quote(k) .. ":" .. T.encode(v[k]) end
  return "{" .. table.concat(parts, ",") .. "}"
end

-- An ordered object: T.obj("a", 1, "b", 2).
function T.obj(...)
  local t, args = { __order = {} }, table.pack(...)
  for i = 1, args.n, 2 do
    t.__order[#t.__order + 1] = args[i]
    t[args[i]] = args[i + 1]
  end
  return t
end

function T.decode(s)
  local i = 1
  local function ws()
    i = s:find("[^ \t\r\n]", i) or (#s + 1)
  end
  local value
  local function str()
    local out = {}
    i = i + 1
    while true do
      local c = s:sub(i, i)
      if c == "" then error("JSON: an open string") end
      if c == '"' then
        i = i + 1
        return table.concat(out)
      elseif c == "\\" then
        local e = s:sub(i + 1, i + 1)
        if e == "u" then
          local cp = tonumber(s:sub(i + 2, i + 5), 16)
          i = i + 6
          if cp >= 0xD800 and cp <= 0xDBFF and s:sub(i, i + 1) == "\\u" then
            cp = 0x10000 + ((cp - 0xD800) << 10) + (tonumber(s:sub(i + 2, i + 5), 16) - 0xDC00)
            i = i + 6
          end
          out[#out + 1] = utf8.char(cp)
        else
          out[#out + 1] = ({ b = "\b", f = "\f", n = "\n", r = "\r", t = "\t" })[e] or e
          i = i + 2
        end
      else
        local j = s:find('["\\]', i) or (#s + 1)
        out[#out + 1] = s:sub(i, j - 1)
        i = j
      end
    end
  end
  function value()
    ws()
    local c = s:sub(i, i)
    if c == "{" then
      local t = { __order = {} }
      i = i + 1
      ws()
      if s:sub(i, i) == "}" then
        i = i + 1
        return t
      end
      while true do
        ws()
        local k = str()
        ws()
        assert(s:sub(i, i) == ":", "JSON: ':' expected at " .. i)
        i = i + 1
        t[k] = value()
        t.__order[#t.__order + 1] = k
        ws()
        local d = s:sub(i, i)
        i = i + 1
        if d == "}" then return t end
        assert(d == ",", "JSON: ',' or '}' expected at " .. (i - 1))
      end
    elseif c == "[" then
      local t = { __array = true }
      i = i + 1
      ws()
      if s:sub(i, i) == "]" then
        i = i + 1
        return t
      end
      while true do
        t[#t + 1] = value()
        ws()
        local d = s:sub(i, i)
        i = i + 1
        if d == "]" then return t end
        assert(d == ",", "JSON: ',' or ']' expected at " .. (i - 1))
      end
    elseif c == '"' then
      return str()
    elseif s:sub(i, i + 3) == "true" then
      i = i + 4
      return true
    elseif s:sub(i, i + 4) == "false" then
      i = i + 5
      return false
    elseif s:sub(i, i + 3) == "null" then
      i = i + 4
      return T.null
    else
      local num = s:match("^-?%d+%.?%d*[eE]?[-+]?%d*", i)
      assert(num and #num > 0, "JSON: a value expected at " .. i)
      i = i + #num
      return math.tointeger(tonumber(num)) or tonumber(num)
    end
  end
  local v = value()
  ws()
  assert(i > #s, "JSON: text after the value at " .. i)
  return v
end

return T
