"""What the twin moves in a given patch, what it leaves to the engine, and the stem and probe patches.

**The cut.** The twin models the end of the voice path only: generator levels, a run of state-variable filters at
the end of the voice-effect chain, the amp stage. Everything before the cut is audio the real engine renders once (a
*stem*) with the twin's part neutralised, so oscillators, wavetables, pitch, audio routes, distortion, comb and
formant never have a Python copy. Two cuts exist:

* ``levels``: every enabled voice effect is an ``svf``. One stem per enabled generator at level 100 %, the
  generators' levels and everything after them in the twin.
* ``chain``: something the twin has no copy of (``dist``, ``comb``, ``formant``, ``ladder``) sits in the chain. One
  stem of the chain up to and including the last such module; only the filters after it and the amp stage are in the
  twin, and generator levels stay where they are.

**Out of scope, as whole patches:** any enabled global effect (reverb, compressor, OTT, chorus, phaser, EQ, delay:
their output depends on everything upstream through an operator the twin has no copy of, so a changed cutoff could
not be carried through them); a route into ``voice.pan``; a stereo (unison) voice with the pan off centre or through
a filter's drive; a performance of more than one note; no free modulator slot for the stems' flat envelope.

**Modulators.** An ``adsr`` is evaluated by the twin's own envelope and its times and sustain are moved, unless a
route modulates its parameters (then it is *probed*) or it also feeds something inside a stem, such as pitch or
pulse width (then it is evaluated by the twin but *frozen*: moving it would invalidate the stem). Every other
modulator that feeds the twin's part (an LFO, an MSEG) is probed: one engine render of a patch that routes it to
``voice.pan``, from which its value in each 32-frame segment is read back exactly. So LFO shapes, phases, seeds and
tempo sync have no Python copy either.
"""

from __future__ import annotations

import copy
import math
from dataclasses import dataclass, field

from .scale import DEPTH, SPECS, Spec

FLAT_ENV = "dplflat"
PROBE_NOISE = "dplnoise"
STEM_RELEASE_MS = 20000.0
MAX_MODULATORS = 8
GENERATOR_LEVEL_KINDS = ("osc", "noise", "wt")
CONST_SOURCES = ("velocity", "key", "modwheel") + tuple(f"macro{i}" for i in range(1, 9))


@dataclass
class Param:
    """One number the polish moves: where it lives in the patch, its catalogue spec and its report group."""

    name: str  # "filter1.cutoff", "env1.attack", "osc2.level", or "route:env2>filter1.cutoff"
    group: str  # "level", "svf", "adsr" or "depth"
    spec: Spec
    plain: float

    def address(self) -> str:
        """The address ``enth match --free`` takes; a route's depth has none."""
        return "" if self.name.startswith("route:") else self.name


@dataclass
class Scope:
    """The reading of one patch: the cut, what moves, and why anything was left out."""

    ok: bool
    cut: str = ""
    reasons: list[str] = field(default_factory=list)  # why the patch is out of scope (when not ok)
    notes: list[str] = field(default_factory=list)  # what was left out of an in-scope patch
    params: list[Param] = field(default_factory=list)
    generators: list[str] = field(default_factory=list)  # enabled generator ids (levels cut)
    filters: list[str] = field(default_factory=list)  # the twin's svf ids, in chain order
    twin_envs: list[str] = field(default_factory=list)  # adsr ids the twin evaluates
    moved_envs: list[str] = field(default_factory=list)  # ... and moves
    probed: list[str] = field(default_factory=list)  # modulator ids read back from the engine
    routes: list[int] = field(default_factory=list)  # indices of routes the twin evaluates


def enabled(module: dict) -> bool:
    return module.get("enabled", True)


def modules(patch: dict, section: str) -> list[dict]:
    return [m for m in patch.get(section, []) if enabled(m)]


def find(patch: dict, module_id: str) -> dict | None:
    for section in ("generators", "voice_fx", "fx", "modulators"):
        for m in patch.get(section, []):
            if m["id"] == module_id:
                return m
    return None


def get_value(patch: dict, name: str) -> float:
    if name.startswith("route:"):
        return float(patch["routes"][int(name.split("#")[1])]["depth"])
    module_id, key = name.split(".")
    return float(find(patch, module_id)["params"][key])


def set_value(patch: dict, name: str, value: float) -> None:
    if name.startswith("route:"):
        patch["routes"][int(name.split("#")[1])]["depth"] = float(value)
        return
    module_id, key = name.split(".")
    find(patch, module_id)["params"][key] = float(value)


def active_routes(patch: dict) -> list[tuple[int, dict]]:
    """Routes that contribute: a non-zero depth between enabled ends (the plan compiler drops the rest)."""
    out = []
    for i, r in enumerate(patch.get("routes", [])):
        if float(r.get("depth", 0.0)) == 0.0:
            continue
        src = r["src"]
        if src not in CONST_SOURCES:
            m = find(patch, src)
            if m is None or not enabled(m):
                continue
        dst_module = r["dst"].split(".")[0]
        if dst_module not in ("voice", "master"):
            m = find(patch, dst_module)
            if m is None or not enabled(m):
                continue
        out.append((i, r))
    return out


def analyse(patch: dict, perf: dict) -> Scope:
    """Read a patch against the twin's scope (module docstring)."""
    reasons = []
    if len(perf.get("notes", [])) != 1:
        reasons.append("performance: the twin plays one note")
    fx = modules(patch, "fx")
    if fx:
        reasons.append("global effect enabled: " + ", ".join(f"{m['id']} ({m['kind']})" for m in fx))
    routes = active_routes(patch)
    for _, r in routes:
        if r["dst"].startswith("voice.") or r["dst"].startswith("master."):
            reasons.append(f"route into {r['dst']}")
    # A unison wavetable makes the voice stereo. The twin works on the mid signal, which is exact only while
    # everything after the stem is linear and the same on both channels: no drive, the pan centred.
    wide = any(g["kind"] == "wt" and float(g["params"].get("unison", 1)) >= 2 for g in modules(patch, "generators"))
    if wide:
        if float(patch["voice"].get("pan", 0.0)) != 0.0:
            reasons.append("a stereo voice (unison) with the pan off centre")
        if any(m["kind"] == "svf" and float(m["params"].get("drive", 0.0)) > 0.0 for m in modules(patch, "voice_fx")) or any(
            r["dst"].endswith(".drive") for _, r in routes
        ):
            reasons.append("a stereo voice (unison) through a filter's drive")
    amp_env = patch["voice"].get("amp_env")
    amp = find(patch, amp_env) if amp_env else None
    if amp is None or amp["kind"] != "adsr" or not enabled(amp):
        reasons.append("the amp envelope is not an enabled adsr")
    if len(patch.get("modulators", [])) >= MAX_MODULATORS:
        reasons.append("no free modulator slot for the stems' flat envelope")
    if not modules(patch, "generators"):
        reasons.append("no enabled generator")
    if reasons:
        return Scope(ok=False, reasons=reasons)

    scope = Scope(ok=True)
    chain = modules(patch, "voice_fx")
    tail = []
    for m in reversed(chain):
        if m["kind"] != "svf":
            break
        tail.insert(0, m["id"])
    scope.filters = tail
    scope.cut = "levels" if len(tail) == len(chain) else "chain"
    if scope.cut == "chain":
        kept = [m["id"] for m in chain if m["id"] not in tail]
        scope.notes.append("generator levels and the chain up to " + kept[-1] + " stay in the stem")
    else:
        scope.generators = [g["id"] for g in modules(patch, "generators")]

    # Destinations the twin evaluates per segment.
    twin_dst = {}
    if scope.cut == "levels":
        for g in modules(patch, "generators"):
            if g["kind"] in GENERATOR_LEVEL_KINDS:
                twin_dst[f"{g['id']}.level"] = (g["kind"], "level")
            else:
                return Scope(ok=False, reasons=[f"generator kind {g['kind']} has no level the twin knows"])
    for fid in tail:
        for key in ("cutoff", "resonance", "drive"):
            twin_dst[f"{fid}.{key}"] = ("svf", key)

    adsrs = {m["id"] for m in modules(patch, "modulators") if m["kind"] == "adsr"}
    modulated_envs = {r["dst"].split(".")[0] for _, r in routes if r["dst"].split(".")[0] in adsrs}
    feeds_stem = set()  # modulators with a route into something the twin does not evaluate
    needed = {amp_env}
    for i, r in routes:
        src = r["src"]
        is_generator = any(g["id"] == src for g in patch.get("generators", []))
        if is_generator:
            continue
        if r["dst"] in twin_dst:
            scope.routes.append(i)
            if src not in CONST_SOURCES:
                needed.add(src)
        elif src not in CONST_SOURCES:
            feeds_stem.add(src)
    # A modulator that modulates a modulator the stems or the twin depend on is itself part of the frozen world.
    for m_id in sorted(needed):
        if m_id in adsrs and m_id not in modulated_envs:
            scope.twin_envs.append(m_id)
            if m_id not in feeds_stem:
                scope.moved_envs.append(m_id)
            else:
                scope.notes.append(f"{m_id} also feeds a stem: evaluated, not moved")
        else:
            scope.probed.append(m_id)
            if m_id in adsrs:
                scope.notes.append(f"{m_id} has modulated parameters: probed, not moved")
    if amp_env in scope.probed:
        # The amp stage would be a fixed signal; allowed, the envelope is just not moved.
        pass

    # The moved parameters.
    drive_on = any(float(find(patch, f)["params"].get("drive", 0.0)) > 0.0 for f in tail) or any(
        patch["routes"][i]["dst"].endswith(".drive") for i in scope.routes
    )
    level_routed = {patch["routes"][i]["dst"] for i in scope.routes if patch["routes"][i]["dst"].endswith(".level")}
    if scope.cut == "levels":
        for g in scope.generators:
            name = f"{g}.level"
            kind = find(patch, g)["kind"]
            # Metric v1 scales every clip to -23 LUFS, so one generator's level through a linear chain is a gauge.
            if len(scope.generators) == 1 and not drive_on and name not in level_routed:
                scope.notes.append(f"{name} is a gauge under a loudness-normalised objective: not moved")
                continue
            scope.params.append(Param(name, "level", SPECS[(kind, "level")], get_value(patch, name)))
    for fid in tail:
        for key in ("cutoff", "resonance"):
            name = f"{fid}.{key}"
            scope.params.append(Param(name, "svf", SPECS[("svf", key)], get_value(patch, name)))
    for e in scope.moved_envs:
        for key in ("attack", "decay", "sustain", "release"):
            name = f"{e}.{key}"
            scope.params.append(Param(name, "adsr", SPECS[("adsr", key)], get_value(patch, name)))
    for i in scope.routes:
        r = patch["routes"][i]
        name = f"route:{r['src']}>{r['dst']}#{i}"
        scope.params.append(Param(name, "depth", DEPTH, float(r["depth"])))
    return scope


def _flat_env() -> dict:
    return {
        "id": FLAT_ENV,
        "kind": "adsr",
        "params": {"attack": 0.0, "decay": 0.0, "sustain": 100.0, "release": STEM_RELEASE_MS, "velocity": 0.0},
    }


def _neutral_output(patch: dict) -> dict:
    """A copy with the amp stage flat, the pan centred and the master at 0 dB (what every stem and probe shares)."""
    p = copy.deepcopy(patch)
    p["modulators"] = list(p.get("modulators", [])) + [_flat_env()]
    p["voice"]["amp_env"] = FLAT_ENV
    p["voice"]["pan"] = 0.0
    p["master"]["level"] = 0.0
    for m in p.get("fx", []):
        m["enabled"] = False
    return p


def stem_patch(patch: dict, scope: Scope, generator: str | None) -> dict:
    """The patch whose render is one stem: the twin's filters off, the amp stage flat.

    ``generator`` (the ``levels`` cut) plays alone at level 100 % with the routes into generator levels removed; the
    other generators stay enabled at level 0, so hard sync and audio routes between generators still run.
    """
    p = _neutral_output(patch)
    for m in p.get("voice_fx", []):
        if m["id"] in scope.filters:
            m["enabled"] = False
    drop = set()
    for i in scope.routes:
        r = patch["routes"][i]
        module_id = r["dst"].split(".")[0]
        if module_id in scope.filters or (generator is not None and r["dst"].endswith(".level")):
            drop.add(i)
    p["routes"] = [r for i, r in enumerate(p.get("routes", [])) if i not in drop]
    if generator is not None:
        for g in p["generators"]:
            if enabled(g) and "level" in g["params"]:
                g["params"]["level"] = 100.0 if g["id"] == generator else 0.0
    return p


def probe_patch(patch: dict, source: str) -> dict:
    """The patch whose render reveals a modulator's value per segment: white noise, panned by ``source`` at 50 %.

    The modulators and the routes between modulators are the patch's own, so the source behaves exactly as it does
    in the patch; everything that makes or shapes audio is replaced by one white-noise generator.
    """
    p = _neutral_output(patch)
    modulator_ids = {m["id"] for m in p["modulators"]}
    p["generators"] = [{"id": PROBE_NOISE, "kind": "noise", "params": {"color": "white", "level": 100.0}}]
    p["voice_fx"] = []
    p["fx"] = []
    p["routes"] = [r for r in p.get("routes", []) if r["dst"].split(".")[0] in modulator_ids and r["src"] in modulator_ids | set(CONST_SOURCES)]
    p["routes"].append({"src": source, "dst": "voice.pan", "depth": 50.0})
    return p


def pan_mid_gain(pan_pct: float) -> float:
    """``0.5 * (cos t + sin t)``, ``t = (pan / 100 + 1) * pi / 4``: a centred voice's gain into the mid signal."""
    t = (pan_pct * 0.01 + 1.0) * math.pi / 4.0
    return 0.5 * (math.cos(t) + math.sin(t))
