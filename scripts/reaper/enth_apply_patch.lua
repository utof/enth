-- enth: apply patch (lane PRF). Writes <fx-guid>.patch.json from the exchange folder into the selected enth instance,
-- as one undo step ("enth: apply patch"), if the instance still has the patch the agent's patch was made from (the
-- `base` in <fx-guid>.exchange.json: the last export's or apply's). If the sound was changed in REAPER since (an edit,
-- an undo, another apply), nothing is written: export again, and have the agent rebuild its patch from that export.
-- Set the ExtState "enth"/"apply_force" to "1" to write anyway. If the plugin cannot load the patch (a module kind or
-- a parameter its build does not know), it plays its init patch: the action says so, with the plugin's reason, never
-- "applied", and Edit > Undo brings the old patch back. If a Recreate round or a lesson open in the instance refuses it
-- (it holds an experimental module: `experimental_refused`, lane FXC), the round's or the lesson's own patch plays on,
-- and the action says that instead (a plugin built since review 8 also keeps that patch in the project: the patch
-- file keeps the agent's). After the apply it keeps watching the instance while the
-- project stays open, so an undo (or a later edit) is written into <fx-guid>.exchange.json (lane ENV: `undone`,
-- `changed`); running it again ends the old watch, and running it when the file holds the instance's patch already
-- (nothing new from the agent) only stops the watch. See enth_exchange.lua for the details.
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
local dir = X.exchange_dir()
-- A run of this action ends the watch of the last one (REAPER 7.03 or later ends that run itself, see above).
reaper.SetExtState("enth", "watch:" .. X.id(track, fx), "", false)
local applied, why, same = X.apply_from(dir, track, fx, force)
if not applied then
  if same then
    reaper.ShowConsoleMsg("enth: nothing to apply: " .. why .. "; stopped watching the instance\n")
  else
    reaper.ShowConsoleMsg("enth: not applied: " .. why .. "\n")
  end
  return
end
local t0 = reaper.time_precise()
local function poll()
  local ok, fingerprint, exact, unloaded = X.finish_apply(track, fx, applied)
  if ok and unloaded and X.kept_own(unloaded) then
    -- Review 8, F1: a plugin built since then keeps the round's or the lesson's patch in the project too (the flag
    -- names the text it refused); the patch file keeps the agent's patch.
    reaper.ShowConsoleMsg(string.format("enth: not applied: a Recreate round or a lesson open in the instance refused it "
      .. "(%s.patch.json, which keeps it; %s: %s); the round's or the lesson's own patch plays on, and the project "
      .. "keeps that patch. %s, then apply again. (plugin engine %s, %s module kinds)\n", applied.base, unloaded.code,
      unloaded.error, unloaded.hint, unloaded.engine, tostring(unloaded.kinds or "?")))
    X.watch(track, fx, applied)
  elseif ok and unloaded and X.refused_in_round(unloaded) then
    -- Lane HRN (FXC's follow-up): a Recreate round or a lesson open in the instance refused the patch (it holds an
    -- experimental module); the round's or the lesson's own patch plays on, not the init patch. A plugin built before
    -- review 8 kept the refused text in its saved state.
    reaper.ShowConsoleMsg(string.format("enth: not applied: a Recreate round or a lesson open in the instance refused it "
      .. "(%s.patch.json; %s: %s); the round's or the lesson's own patch plays on, and its saved state keeps the patch "
      .. "as text until the next change. %s, then export and apply again. Edit > Undo ('%s') takes the text back. "
      .. "(plugin engine %s, %s module kinds)\n", applied.base, unloaded.code, unloaded.error, unloaded.hint,
      X.UNDO_NAME, unloaded.engine, tostring(unloaded.kinds or "?")))
    X.watch(track, fx, applied)
  elseif ok and unloaded then
    -- Lane FXA (review F2): the plugin kept the text but plays its init patch.
    reaper.ShowConsoleMsg(string.format("enth: not applied: the plugin could not load the patch in %s.patch.json "
      .. "(%s: %s); it plays its init patch now, and its saved state keeps the patch as text. Edit > Undo ('%s') brings "
      .. "the old patch back. %s (plugin engine %s, %s module kinds)\n", applied.base, unloaded.code, unloaded.error,
      X.UNDO_NAME, unloaded.hint, unloaded.engine, tostring(unloaded.kinds or "?")))
    X.watch(track, fx, applied)
  elseif ok then
    reaper.ShowConsoleMsg(string.format("enth: applied (undo: '%s'); fingerprint %s%s; watching the instance for an "
      .. "undo or an edit while the project is open (run this action again with no new patch to stop)\n",
      X.UNDO_NAME, fingerprint, exact and "" or " (the plugin rewrote the file in its own form)"))
    X.watch(track, fx, applied)
  elseif reaper.time_precise() - t0 < 3 then
    reaper.defer(poll)
  else
    reaper.ShowConsoleMsg("enth: the plugin did not take the patch: check it with `enth validate`; Edit > Undo restores the old one\n")
  end
end
poll()
