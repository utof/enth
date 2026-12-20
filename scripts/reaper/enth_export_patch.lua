-- enth: export patch (lane PRF; lane CAP added the capture). Writes the selected enth instance's patch to the exchange
-- folder as <fx-guid>.patch.json, with <fx-guid>.exchange.json holding its fingerprint. Edit or replace the patch file
-- (an agent with the enth CLI, say), then run "enth: apply patch". See enth_exchange.lua for the details.
--
-- With a time selection it also captures what the instance plays there (enth_capture.lua): <fx-guid>.capture.json,
-- REAPER's own account of the notes reaching the instance (from its track and from tracks that send MIDI to it), its
-- automation and its chain; then the enth CLI turns it into <fx-guid>.perf.json (the performance, with a lead-in for
-- notes held at the selection's start) and <fx-guid>.receipt.json (what it carries, both fingerprints, and what it
-- cannot carry). Set the CLI once: reaper.SetExtState("enth", "cli", "/path/to/enth", true) (else `enth` on the
-- PATH). Without a time selection it does what it always did.
--
-- Load: Actions > Show action list > New action > Load ReaScript, with enth_exchange.lua and enth_capture.lua in the
-- same folder (REAPER 6.71 or later).
-- Install the five scripts together with `enth rpp scripts --to DIR` (any folder REAPER can open; keep them in one folder).
local here = ({ reaper.get_action_context() })[2]:match("^(.*)[/\\]")
local X = dofile(here .. "/enth_exchange.lua")

local track, fx = X.selected()
if not track then
  reaper.ShowConsoleMsg("enth: " .. fx .. "\n")
  return
end
local dir = X.exchange_dir()
local done, why = X.export_to(dir, track, fx)
if not done then
  reaper.ShowConsoleMsg("enth: export failed: " .. why .. "\n")
  return
end
reaper.ShowConsoleMsg(string.format("enth: exported %s (%s)\n  fingerprint %s\n  edit or replace that file, then run 'enth: apply patch'\n",
  done.patch_file, done.format, done.fingerprint))
if done.unloaded and X.kept_own(done.unloaded) then
  -- Review 8, F1: a plugin built since then keeps the round's or the lesson's patch in its state when it refuses one:
  -- that is what was exported, and it plays.
  reaper.ShowConsoleMsg(string.format("enth: note: a Recreate round or a lesson open in the instance refused a patch "
    .. "written into it (%s: %s); the patch exported is the round's or the lesson's own, which plays; %s (plugin engine "
    .. "%s, %s module kinds)\n", done.unloaded.code, done.unloaded.error, done.unloaded.hint, done.unloaded.engine,
    tostring(done.unloaded.kinds or "?")))
elseif done.unloaded and X.refused_in_round(done.unloaded) then
  -- Lane HRN (FXC's follow-up): a Recreate round or a lesson open in the instance refused this patch; its own patch
  -- plays, not the init patch (a plugin built before review 8 kept the refused text in its state).
  reaper.ShowConsoleMsg(string.format("enth: note: a Recreate round or a lesson open in the instance refused this patch "
    .. "(%s: %s); the round's or the lesson's own patch plays, not this one; %s (plugin engine %s, %s module kinds)\n",
    done.unloaded.code, done.unloaded.error, done.unloaded.hint, done.unloaded.engine,
    tostring(done.unloaded.kinds or "?")))
elseif done.unloaded then
  -- Lane FXA (review F2): the instance holds a patch its plugin could not load; the record says so (`not_loaded`).
  reaper.ShowConsoleMsg(string.format("enth: note: the plugin could not load this patch (%s: %s) and plays its init "
    .. "patch; %s (plugin engine %s, %s module kinds)\n", done.unloaded.code, done.unloaded.error, done.unloaded.hint,
    done.unloaded.engine, tostring(done.unloaded.kinds or "?")))
end

local span_start, span_end = reaper.GetSet_LoopTimeRange2(0, false, false, 0, 0, false)
if span_end > span_start then
  local C = dofile(here .. "/enth_capture.lua")
  local path, err = C.write(X, dir, track, fx, span_start, span_end)
  if not path then
    reaper.ShowConsoleMsg("enth: capture failed: " .. tostring(err) .. "\n")
    return
  end
  local ok, a, b = C.build(path)
  if ok then
    reaper.ShowConsoleMsg(string.format("enth: captured %.3f-%.3f s\n  performance %s\n  receipt %s\n", span_start, span_end, a, b))
  else
    reaper.ShowConsoleMsg(string.format("enth: captured %.3f-%.3f s to %s\n  the enth CLI did not build the performance (%s); run:\n  %s\n",
      span_start, span_end, path, b, a))
  end
end
