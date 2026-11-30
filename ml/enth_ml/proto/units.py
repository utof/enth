"""The discrete variables of a layout as the joint decode reads them: flags, route cells, categorical groups, and the
gates between them (docs/s2b-heads.md, "The joint decode"). Standard library only.

A *choice* is one value per variable: 0 or 1 for a flag or a cell, an item index for a group, and ``DEAD`` (-1) for a
variable whose gate is closed, which no decoded patch can show (the wave of an oscillator that is off, the shape of an
LFO with no route). The order is **structure first**: every flag, then every cell, then the groups, each in layout
order, so a gate is always decided before the variable it gates.

Layout 1's table is built from ``model/layout.py``'s constants. The gates are the ones the layout's own module tree
gives (a group belongs to a module that a structure flag switches, or to a modulator whose row of the route grid may
be empty); what else a phrase or a patch hides (``voice.mode`` under one note, a route into ``osc1.pw`` when the wave
is not a pulse) is not modelled here: the decode merges such choices after decoding (``joint.top_k``'s ``signature``).
"""

from __future__ import annotations

from dataclasses import dataclass

from ..model import layout as L

DEAD = -1

FLAG = "flag"
CELL = "cell"
GROUP = "group"


@dataclass(frozen=True)
class Var:
    """One discrete variable. ``start``/``end``: its logits in the row (one logit for a flag or a cell). ``gate``:
    ``None`` (always live), ``("flag", i)`` (live when variable ``i`` is 1) or ``("any", (i, ...))`` (live when one of
    those variables is 1; a dead one counts as 0)."""

    name: str
    kind: str
    start: int
    end: int
    gate: tuple | None = None

    @property
    def options(self) -> int:
        return 2 if self.kind != GROUP else self.end - self.start


@dataclass(frozen=True)
class Table:
    """A layout's variables in search order, and its listed swaps: each swap is a permutation of the variables (an
    involution) under which two choices count as one (phase-s2b.md, amendment A4)."""

    vars: tuple[Var, ...]
    swaps: tuple[tuple[int, ...], ...]
    width: int

    def index(self, name: str) -> int:
        for i, v in enumerate(self.vars):
            if v.name == name:
                return i
        raise KeyError(name)

    def live(self, i: int, choice: list[int] | tuple[int, ...]) -> bool:
        """Is variable ``i`` live under the earlier variables of ``choice``?"""
        g = self.vars[i].gate
        if g is None:
            return True
        if g[0] == "flag":
            return choice[g[1]] == 1
        return any(choice[j] == 1 for j in g[1])

    def canonical(self, choice: list[int] | tuple[int, ...]) -> tuple[int, ...]:
        """``choice`` with every dead variable set to ``DEAD`` (gates read in order, so a dead cell closes its row)."""
        out: list[int] = []
        for i in range(len(self.vars)):
            out.append(choice[i] if self.live(i, out) else DEAD)
        return tuple(out)

    def swapped(self, choice: tuple[int, ...], swap: int = 0) -> tuple[int, ...]:
        """The choice with the listed slots exchanged."""
        perm = self.swaps[swap]
        return tuple(choice[perm[i]] for i in range(len(choice)))

    def key(self, choice: tuple[int, ...]) -> tuple[int, ...]:
        """One key per swap class: the smallest of the choice and its swapped images (one listed pair in layout 1;
        with several pairs, the smallest over the group they generate, which a caller with more pairs must close)."""
        best = choice
        for s in range(len(self.swaps)):
            other = self.swapped(choice, s)
            if other < best:
                best = other
        return best


def layout1() -> Table:
    """Layout 1's 27 variables: 4 flags, 16 cells (source-major), 7 groups; the LFO swap."""
    vars_: list[Var] = []
    s0, _ = L.STRUCTURE
    p0, _ = L.PRESENCE
    for i, name in enumerate(L.STRUCTURE_NAMES):
        vars_.append(Var(f"{name}.enabled", FLAG, s0 + i, s0 + i + 1))
    n_flags = len(vars_)
    nd = len(L.ROUTE_DESTS)
    for si, src in enumerate(L.ROUTE_SOURCES):
        for di, dst in enumerate(L.ROUTE_DESTS):
            o = p0 + si * nd + di
            vars_.append(Var(f"{src}->{dst}", CELL, o, o + 1))

    def row(src: str) -> tuple[int, ...]:
        si = L.ROUTE_SOURCES.index(src)
        return tuple(n_flags + si * nd + di for di in range(nd))

    gates = {
        "osc2.wave": ("flag", L.STRUCTURE_NAMES.index("osc2")),
        "noise1.color": ("flag", L.STRUCTURE_NAMES.index("noise1")),
        "lfo1.shape": ("any", row("lfo1")),
        "lfo2.shape": ("any", row("lfo2")),
    }
    for name, a, b in L.GROUPS:
        vars_.append(Var(name, GROUP, a, b, gates.get(name)))
    table = Table(tuple(vars_), (), L.WIDTH)
    perm = list(range(len(vars_)))
    for a, b in zip(row("lfo1"), row("lfo2")):
        perm[a], perm[b] = b, a
    a, b = table.index("lfo1.shape"), table.index("lfo2.shape")
    perm[a], perm[b] = b, a
    return Table(tuple(vars_), (tuple(perm),), L.WIDTH)


def row_swap(table: Table, swap: int = 0) -> list[int]:
    """The row permutation a variable swap implies on the discrete entries (layout 1: the LFO swap's categorical and
    presence pairs of ``layout.SWAP_PAIRS``); the caller adds the continuous and depth pairs."""
    perm = list(range(table.width))
    for i, j in enumerate(table.swaps[swap]):
        if i != j:
            a, b = table.vars[i], table.vars[j]
            for k in range(a.end - a.start):
                perm[a.start + k] = b.start + k
    return perm
