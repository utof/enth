-- enth: apply patch (lane PRF). Writes <fx-guid>.patch.json from the exchange folder into the selected enth instance,
-- as one undo step ("enth: apply patch"), if the instance still has the patch it had at the export (its fingerprint in
-- <fx-guid>.exchange.json). If the sound was changed in REAPER since, nothing is written: export again and merge. Set
-- the ExtState "enth"/"apply_force" to "1" to write anyway. After the apply it keeps watching the instance while the
-- project stays open, so an undo (or a later edit) is written into <fx-guid>.exchange.json (lane ENV: `undone`,
-- `changed`); running it again ends the old watch. See enth_exchange.lua for the details.
--
-- Load: Actions > Show action list > New action > Load ReaScript, with enth_exchange.lua in the same folder (REAPER 6.71
-- or later).
-- Install the five scripts together with `enth rpp scripts --to DIR` (any folder REAPER can open; keep them in one folder).
local here = ({ reaper.get_action_context() })[2]:match("^(.*)[/\\]")
local X = dofile(here .. "/enth_exchange.lua")
-- REAPER 7.03 or later: running the action again while it watches ends the watch and starts the new apply, without
-- asking.
if reaper.set_action_options then reaper.set_action_options(1 | 2) end

local track, fx = X.selected()
if not track then
  reaper.ShowConsoleMsg("enth: " .. fx .. "\n")
  return
end
local force = reaper.GetExtState("enth", "apply_force") == "1"
local applied, why = X.apply_from(X.exchange_dir(), track, fx, force)
if not applied then
  reaper.ShowConsoleMsg("enth: not applied: " .. why .. "\n")
  return
end
local t0 = reaper.time_precise()
local function poll()
  local ok, fingerprint, exact = X.finish_apply(track, fx, applied)
  if ok then
    reaper.ShowConsoleMsg(string.format("enth: applied (undo: '%s'); fingerprint %s%s\n", X.UNDO_NAME, fingerprint,
      exact and "" or " (the plugin rewrote the file in its own form)"))
    X.watch(track, fx, applied)
  elseif reaper.time_precise() - t0 < 3 then
    reaper.defer(poll)
  else
    reaper.ShowConsoleMsg("enth: the plugin did not take the patch: check it with `enth validate`; Edit > Undo restores the old one\n")
  end
end
poll()
