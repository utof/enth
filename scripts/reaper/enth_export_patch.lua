-- enth: export patch (lane PRF). Writes the selected enth instance's patch to the exchange folder as
-- <fx-guid>.patch.json, with <fx-guid>.exchange.json holding its fingerprint. Edit or replace the patch file (an agent
-- with the enth CLI, say), then run "enth: apply patch". See enth_exchange.lua for the details.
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
reaper.ShowConsoleMsg(string.format("enth: exported %s (%s)\n  fingerprint %s\n  then: enth rpp apply ... or run 'enth: apply patch' after editing it\n",
  done.patch_file, done.format, done.fingerprint))
