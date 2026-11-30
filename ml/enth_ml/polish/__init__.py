"""Lane DPL (S2b wave 1): the differentiable polish, an experiment. Never shipped; in no cargo or CI build.

A partial differentiable twin of the engine's smooth parts (ADSR envelopes, the state-variable filter's cutoff and
resonance, generator levels, the amp stage) and a differentiable copy of metric v1, used to polish create's finalists
by gradient steps. Every candidate the polish keeps is rendered by the real engine (the ``enth`` CLI) and judged by
the real objective; the twin only proposes (docs/phase-s2b.md, rule 16).

**The owner's exception (decision 25) covers this folder only.** The ML rules forbid re-implementing the engine or
its features in Python; this package does both, on purpose, for the experiment. Nothing outside
``enth_ml.polish`` may import it, and no training feature or label ever comes from it. The design, the fidelity
numbers and the verdict are in docs/s2b-polish.md.

* ``scale``: the catalogue's normalised domain for the parameters the twin moves.
* ``adsr``: the ADSR envelope, per 32-frame segment, with a straight-through gradient across its tick boundaries.
* ``svf``: the TPT state-variable filter with per-sample interpolated coefficients, as a parallel affine scan.
* ``loss``: BS.1770 loudness and metric v1 (``logmel-l1/1``), differentiable.
* ``engine``: the only door to the real engine, the ``enth`` CLI; counts every render.
* ``scope``: what the twin moves in a given patch, what it leaves alone, and the stem and probe patches.
* ``twin``: stems from the engine plus the modules above, assembled into one differentiable render.
* ``polish``: gradient steps on the twin, each candidate rendered and judged by the engine.
* ``fidelity``: the two acceptance checks (twin against engine on the objective; gradient sign against a finite
  difference on the engine).
* ``measure``: the arms (gradient polish, CMA-ES through ``enth match``, create continued) and their statistics.
"""
