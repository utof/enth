-- starter-sound (lane HRN): what a person does first in the plugin's window, with real X events (xinput.py, under Xvfb
-- only): Browse, the Starters tab and a starter's row (ENTH_STARTER) load a starter; + Add, then the "Experimental
-- modules" switch at the bottom of that menu; + Add, Experimental ▸, Attack add an `attack` (it has no sound); then a
-- sound file (ENTH_SOUND) is dragged from a "file manager" and dropped on the attack card's sound: `xinput.py
-- dropfile`, an XDND version 5 source on its own X connection that drops on REAPER's floating FX window the way a
-- Qt-style file manager does (the outermost XdndAware window under the point), as drop-probe's `--into` measured it
-- (vendor/tests/drop-probe). The stored sound is in the patch, so the project holds it.
--
--   create: the clicks, the drop, the checks on the saved state at each step (dumped as chunk-<tag>-starter-*.b64),
--           saved as starter-sound-<tag>.rpp.
--   reload: in a NEW REAPER process, starter-sound-<tag>.rpp: the state (dumped as chunk-<tag>-starter-reloaded.b64)
--           must hold the same patch, the sound and the switch; the xtask compares the bytes.
--
-- The points are offsets into the plugin's window (layout "lanes" at 1200 x 800). `reaper_points_hit_their_controls`
-- in crates/enth-ui/tests/starter_sound_points.rs makes the same clicks and the same drop on the real editor and
-- asserts each lands on its control, so a layout change fails there first.
dofile(os.getenv("ENTH_LUA_DIR") .. "/common.lua")

local tag = os.getenv("ENTH_TAG")
local phase = os.getenv("ENTH_PHASE")
local PROJECT = OUT .. "/starter-sound-" .. tag .. ".rpp"
local STARTER = os.getenv("ENTH_STARTER") -- the starter's name, as its patch's meta names it ("Choir Pad")

local POINTS = {
  browse = { 347, 28 },
  starters_tab = { 194, 80 },
  starter_row = { 200, 192 },
  close_browser = { 347, 28 },
  add = { 707, 28 },
  switch = { 761, 673 },
  experimental = { 761, 673 },
  attack = { 913, 340 },
}
-- The new attack card's sound ("Attack 1 sound").
local DROP = { 373, 387 }

local function window()
  local ok, text = xinput("client " .. string.format("%q", editor_title()))
  if not ok then return nil end
  local x, y, w, h = text:match("^%d+ (%-?%d+) (%-?%d+) (%d+) (%d+)$")
  if not x then return nil end
  return tonumber(x), tonumber(y), tonumber(w), tonumber(h)
end

-- The saved state's patch and enth field (decoded), with the library the shipped actions use.
local X = dofile(os.getenv("ENTH_LUA_DIR") .. "/../../scripts/reaper/enth_exchange.lua")

local function slurp_file(path)
  local f = io.open(path, "r")
  if not f then return "" end
  local text = f:read("*a")
  f:close()
  return text
end
local function state(track, fx)
  local st = X.read(track, fx)
  return st and st.patch or "", st and st.enth or ""
end

-- Runs `xinput.py dropfile … <extra>` in the background and calls fn(ok, output) when it exits. A drop must not block
-- REAPER's main thread, as `xinput()` does: REAPER's own window (the floating FX window, the target a file manager
-- picks) answers XDND on that thread, so a blocking call hears no XdndStatus from it. The plugin's window answers on
-- its own thread.
local function drop_in_background(label, extra, fn)
  local out, exit = OUT .. "/" .. label .. ".out", OUT .. "/" .. label .. ".exit"
  os.remove(exit)
  local script = OUT .. "/" .. label .. ".sh"
  local f = assert(io.open(script, "w"))
  f:write(string.format("python3 '%s/xinput.py' dropfile %q %d %d '%s'%s > '%s' 2>&1\n", os.getenv("ENTH_LUA_DIR"),
    editor_title(), DROP[1], DROP[2], os.getenv("ENTH_SOUND"), extra, out))
  f:write(string.format("echo $? > '%s.tmp' && mv '%s.tmp' '%s'\n", exit, exit, exit))
  f:close()
  os.execute(string.format("sh '%s' > /dev/null 2>&1 &", script))
  wait_until(function() return reaper.file_exists(exit) end, 20, 0.05, function(done)
    local code = done and tonumber(slurp_file(exit)) or nil
    fn(code == 0, (slurp_file(out):gsub("%s+$", "")))
  end)
end

local function create()
  local track, fx = new_project_with_fx()
  if fx < 0 then return finish() end
  show_editor(track, fx, function(drew)
    check("editor-drew", drew, "the editor drew before the clicks")
    if not drew then return finish() end
    local x, y, w, h = window()
    if not x then
      check("editor-window", false, "no plugin window found")
      return finish()
    end
    data("editor-window", string.format("%d,%d %dx%d", x, y, w, h))
    local function click(name)
      local p = POINTS[name]
      xinput(string.format("click %d %d", x + p[1], y + p[2]))
    end
    click("browse")
    sleep(0.4)
    click("starters_tab")
    sleep(0.4)
    click("starter_row")
    wait_until(function() return contains(state(track, fx), '"name":"' .. STARTER .. '"') end, 4, 0.1, function(loaded)
      check("starter-loaded", loaded, loaded and ("the saved patch is " .. STARTER)
        or "no load: the click points moved? see crates/enth-ui/tests/starter_sound_points.rs")
      if not loaded then shot("starter") return finish() end
      dump_chunk("starter-loaded", track, fx)
      click("close_browser")
      sleep(0.4)
      click("add")
      sleep(0.4)
      click("switch")
      wait_until(function() return contains(select(2, state(track, fx)), '"experimental":true') end, 4, 0.1, function(on)
        check("switch-on", on, select(2, state(track, fx)))
        if not on then shot("switch") return finish() end
        -- The switch closes the menu; the menu opens again with the "Experimental" submenu where the switch was.
        click("add")
        sleep(0.4)
        click("experimental")
        sleep(0.4)
        click("attack")
        wait_until(function() return contains(state(track, fx), '"kind":"attack"') end, 4, 0.1, function(added)
          check("attack-added", added, "the patch holds an attack module")
          if not added then shot("attack") return finish() end
          sleep(0.5)
          dump_chunk("starter-attack", track, fx)
          drop_in_background("starter-sound-" .. tag .. "-drop", "", function(ok, said)
            data("drop", (said:gsub("[\r\n\t]+", " | ")))
            check("drop-accepted", ok, said)
            if not ok then
              -- What a source that drops on the plugin's own window gets (a diagnostic, not a check).
              local _, direct = xinput(string.format("dropfile %q %d %d '%s' direct", editor_title(), DROP[1], DROP[2],
                os.getenv("ENTH_SOUND")))
              data("drop-direct", (direct:gsub("[\r\n\t]+", " | ")))
            end
            wait_until(function() return contains(state(track, fx), '"assets"') end, 6, 0.1, function(stored)
              check("sound-stored", stored, stored and "the patch holds the dropped sound" or "no sound in the patch")
              if not stored then shot("drop") end
              dump_chunk("starter-sound", track, fx)
              hide_editor(track, fx)
              reaper.Main_SaveProjectEx(0, PROJECT, 0)
              check("project-saved", reaper.file_exists(PROJECT), PROJECT)
              wait(0.5, finish)
            end)
          end)
        end)
      end)
    end)
  end)
end

local function reload()
  reaper.Main_openProject("noprompt:" .. PROJECT)
  local track = reaper.GetTrack(0, 0)
  local fx = track and 0 or -1
  check("reopened", track ~= nil and reaper.TrackFX_GetCount(track) == 1, PROJECT)
  if fx < 0 then return finish() end
  wait(1.0, function()
    dump_chunk("starter-reloaded", track, fx)
    local patch, enth = state(track, fx)
    check("reloaded-sound", contains(patch, '"assets"') and contains(patch, '"kind":"attack"'), "the sound and its attack")
    check("reloaded-switch", contains(enth, '"experimental":true'), enth)
    check("reloaded-not-flagged", not contains(enth, "patch_unloaded"), enth)
    finish()
  end)
end

safe(({ create = create, reload = reload })[phase])()
