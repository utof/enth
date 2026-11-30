"""The layout of a hypothesis row as the network and its loss read it: layout 1 (``propose-layout/1``; docs/r3.md, "The
output: layout 1") pinned here, and any later layout read from the shard manifest's layout block (lane MLW, S2b).

One hypothesis of layout 1 is a row of 102 values. The offsets below are the model contract's (frozen at F3s); the
shard manifest's block is checked against them at load (``check_layout_block``), so a reader never trains on a layout
it misreads. **The model, the loss and the metrics no longer read these constants:** they read a :class:`Layout`, which
``check_layout_block`` returns. For layout 1 that is :data:`LAYOUT_1`, built from the constants (its block names no
segments, so the pinned values are what the block gives today). A block with another id must spell its segments,
categorical groups and interchangeable slots out (``Layout.from_block``), and is refused when they do not tile the
row, do not agree with the entry names, or use a kind this code has no loss for. Standard library only.
"""

from __future__ import annotations

import itertools
from dataclasses import dataclass

WIDTH = 102
LAYOUT_ID = 1
LAYOUT_NAME = "propose-layout/1"
LAYOUT_SHA256 = "2463ccea7ea768f368a80a7634369b93b00891f148560ad84989a15c8e3224a8"
FEATURE_SET_ID = 1
FEATURE_SET_NAME = "propose-logmel/1"
MEL_SHAPE = (3, 128, 64)
CONTEXT_LEN = 5

# Segments, as half-open [start, end) ranges of the row.
CONTINUOUS = (0, 33)  # normalised values, 0-1 (a sigmoid in the graph)
CATEGORICAL = (33, 66)  # 7 groups of logits
STRUCTURE = (66, 70)  # osc2, noise1, comp1, reverb1: logits, on above 0
PRESENCE = (70, 86)  # 4 sources x 4 destinations, source-major: logits
DEPTH = (86, 102)  # the same cells: (depth / 100 + 1) / 2, 0-1 (a sigmoid in the graph)

# The categorical groups: (name, start, end).
GROUPS = (
    ("voice.mode", 33, 36),
    ("osc1.wave", 36, 41),
    ("osc2.wave", 41, 46),
    ("noise1.color", 46, 48),
    ("filter1.mode", 48, 52),
    ("lfo1.shape", 52, 59),
    ("lfo2.shape", 59, 66),
)

CONTINUOUS_NAMES = (
    "voice.glide",
    "osc1.semi",
    "osc1.pw",
    "osc1.position",
    "osc2.semi",
    "osc2.fine",
    "osc2.level",
    "osc2.pw",
    "osc2.position",
    "noise1.level",
    "filter1.cutoff",
    "filter1.resonance",
    "filter1.keytrack",
    "filter1.drive",
    "comp1.threshold",
    "comp1.ratio",
    "comp1.attack",
    "comp1.release",
    "reverb1.wet",
    "reverb1.room",
    "reverb1.decay",
    "reverb1.high_cut",
    "env1.attack",
    "env1.decay",
    "env1.sustain",
    "env1.release",
    "env1.velocity",
    "env2.attack",
    "env2.decay",
    "env2.sustain",
    "env2.release",
    "lfo1.rate",
    "lfo2.rate",
)
STRUCTURE_NAMES = ("osc2", "noise1", "comp1", "reverb1")
ROUTE_SOURCES = ("env2", "lfo1", "lfo2", "velocity")
ROUTE_DESTS = ("osc1.fine", "osc1.level", "osc1.pw", "filter1.cutoff")

# Which entries of the graph's output are values in 0-1 (a sigmoid), the rest being logits.
SIGMOID_RANGES = (CONTINUOUS, DEPTH)


def _swap_pairs() -> list[tuple[int, int]]:
    """The LFO swap of the model contract: continuous 31<->32, categorical 52-58<->59-65, presence 74-77<->78-81,
    depth 90-93<->94-97 (the lfo1 and lfo2 rows of the route grid)."""
    pairs = [(31, 32)]
    pairs += [(52 + i, 59 + i) for i in range(7)]
    pairs += [(74 + i, 78 + i) for i in range(4)]
    pairs += [(90 + i, 94 + i) for i in range(4)]
    return pairs


SWAP_PAIRS = tuple(_swap_pairs())


def swap_permutation() -> list[int]:
    """``perm`` such that ``row[perm]`` is the row with lfo1 and lfo2 exchanged (an involution)."""
    perm = list(range(WIDTH))
    for a, b in SWAP_PAIRS:
        perm[a], perm[b] = b, a
    return perm


def expected_entry_names() -> list[str]:
    """The 102 entry names as `tools/datagen` writes them in the shard manifest (``layout.entries``)."""
    names = list(CONTINUOUS_NAMES)
    items = {
        "voice.mode": ("poly", "mono", "legato"),
        "osc1.wave": ("sine", "triangle", "saw", "pulse", "table"),
        "osc2.wave": ("sine", "triangle", "saw", "pulse", "table"),
        "noise1.color": ("white", "pink"),
        "filter1.mode": ("lp", "bp", "hp", "notch"),
        "lfo1.shape": ("sine", "triangle", "saw_up", "saw_down", "square", "sample_hold", "smooth_random"),
        "lfo2.shape": ("sine", "triangle", "saw_up", "saw_down", "square", "sample_hold", "smooth_random"),
    }
    for name, start, end in GROUPS:
        assert len(items[name]) == end - start, name
        names += [f"{name}={item}" for item in items[name]]
    names += [f"{m}.enabled" for m in STRUCTURE_NAMES]
    names += [f"route {s}->{d} present" for s in ROUTE_SOURCES for d in ROUTE_DESTS]
    names += [f"route {s}->{d} depth" for s in ROUTE_SOURCES for d in ROUTE_DESTS]
    assert len(names) == WIDTH
    return names


class LayoutMismatch(ValueError):
    """The shards were written for another layout or feature set than this code reads."""


# -- a layout as data ----------------------------------------------------------------------------------------------------

#: The kinds of entry this code has a loss for, and how an entry of each is named in ``entries``.
KINDS = ("continuous", "categorical", "structure", "presence", "depth")
#: Layouts whose canonical text is pinned in this checkout, by id. A block with a pinned id must carry this hash.
PINNED_SHA256 = {LAYOUT_ID: LAYOUT_SHA256}
#: With n interchangeable pairs the loss takes the minimum over 2^n labellings; refuse a block that lists more.
MAX_SWAPS = 4


def _merge(ranges) -> tuple[tuple[int, int], ...]:
    out: list[tuple[int, int]] = []
    for a, b in sorted(ranges):
        if out and out[-1][1] == a:
            out[-1] = (out[-1][0], b)
        else:
            out.append((a, b))
    return tuple(out)


@dataclass(frozen=True)
class Layout:
    """One layout: what each entry of a hypothesis row is, as the model, the loss and the metrics need it.

    * ``segments``: ``(kind, start, end)`` half-open ranges that tile ``[0, width)`` in order; ``kind`` is one of
      :data:`KINDS`. Continuous and depth entries are values in 0-1 (a sigmoid in the graph), the rest are logits.
    * ``groups``: the categorical groups ``(name, start, end)``, tiling every categorical segment.
    * ``swaps``: the interchangeable slots, ``(name, ((i, j), ...))``: exchanging every listed pair of entries gives
      another labelling of the same sound, and the loss takes the minimum over them (docs/phase-s2b.md, amendment A4).
    """

    id: int
    name: str
    sha256: str
    width: int
    entries: tuple[str, ...]
    segments: tuple[tuple[str, int, int], ...]
    groups: tuple[tuple[str, int, int], ...]
    swaps: tuple[tuple[str, tuple[tuple[int, int], ...]], ...]

    # -- reading it ---------------------------------------------------------------------------------------------------
    def ranges(self, kind: str) -> tuple[tuple[int, int], ...]:
        """The half-open ranges of ``kind``, in row order, adjacent ones merged."""
        return _merge((a, b) for k, a, b in self.segments if k == kind)

    def indices(self, kind: str) -> list[int]:
        return [i for a, b in self.ranges(kind) for i in range(a, b)]

    def count(self, kind: str) -> int:
        return sum(b - a for a, b in self.ranges(kind))

    def names(self, kind: str) -> tuple[str, ...]:
        """The entry names of ``kind`` in row order; a structure entry without its ``.enabled``."""
        names = [self.entries[i] for i in self.indices(kind)]
        if kind == "structure":
            names = [n.removesuffix(".enabled") for n in names]
        return tuple(names)

    @property
    def sigmoid_ranges(self) -> tuple[tuple[int, int], ...]:
        """Where the graph's output holds values in 0-1 (a sigmoid), the rest being logits."""
        return _merge((a, b) for k, a, b in self.segments if k in ("continuous", "depth"))

    @property
    def pinned(self) -> bool:
        return PINNED_SHA256.get(self.id) == self.sha256

    def swap_permutations(self) -> list[list[int]]:
        """Every labelling but the one as written: ``perm`` such that ``row[perm]`` has one or more of the listed pairs
        of slots exchanged (each an involution). One listed pair gives one permutation; n give 2^n - 1."""
        perms = []
        for r in range(1, len(self.swaps) + 1):
            for chosen in itertools.combinations(self.swaps, r):
                perm = list(range(self.width))
                for _, pairs in chosen:
                    for a, b in pairs:
                        perm[a], perm[b] = perm[b], perm[a]
                perms.append(perm)
        return perms

    def index_of(self) -> dict[str, int]:
        """Entry name -> its index (``--init-from`` maps a narrower model's columns by name)."""
        return {n: i for i, n in enumerate(self.entries)}

    # -- as a manifest block ------------------------------------------------------------------------------------------
    def to_block(self) -> dict:
        """The explicit block (what a checkpoint keeps for a layout that is not pinned here); ``from_block`` reads it."""
        return {
            "id": self.id,
            "name": self.name,
            "width": self.width,
            "sha256": self.sha256,
            "entries": list(self.entries),
            "segments": [{"kind": k, "start": a, "end": b} for k, a, b in self.segments],
            "groups": [{"name": n, "start": a, "end": b} for n, a, b in self.groups],
            "swaps": [{"name": n, "pairs": [list(p) for p in pairs]} for n, pairs in self.swaps],
        }

    def summary(self) -> dict:
        """What a run manifest records. Layout 1: the three keys it always recorded."""
        d = {"id": self.id, "sha256": self.sha256, "width": self.width}
        if self.id != LAYOUT_ID:
            d |= {
                "name": self.name,
                "pinned": self.pinned,
                "counts": {k: self.count(k) for k in KINDS},
                "groups": len(self.groups),
                "swaps": [{"name": n, "pairs": len(pairs)} for n, pairs in self.swaps],
            }
        return d

    @classmethod
    def from_block(cls, block: dict) -> "Layout":
        """The layout a shard manifest's (or a checkpoint's) block describes, or :class:`LayoutMismatch`.

        Layout 1's block names no segments: it must carry layout 1's width, pinned hash and entry names, and the result
        is :data:`LAYOUT_1`. Any other id must carry ``segments``, ``groups`` and ``swaps`` (``to_block``'s shape)."""
        lid, width, sha, names = block.get("id"), block.get("width"), block.get("sha256"), block.get("entries")
        if lid == LAYOUT_ID:
            if width != WIDTH:
                raise LayoutMismatch(f"layout 1 width {width}; layout 1 is {WIDTH} wide")
            if sha != LAYOUT_SHA256:
                raise LayoutMismatch(f"layout SHA-256 {sha} is not layout 1's pinned {LAYOUT_SHA256}")
            if names != expected_entry_names():
                raise LayoutMismatch("the manifest's entry names are not layout 1's in its order")
            explicit = [k for k in ("segments", "groups", "swaps") if k in block]
            if explicit and _explicit(block) != _explicit(LAYOUT_1.to_block()):
                raise LayoutMismatch(f"the block's {', '.join(explicit)} are not layout 1's")
            return LAYOUT_1
        if not isinstance(lid, int) or isinstance(lid, bool) or lid < 1:
            raise LayoutMismatch(f"layout id {lid!r}")
        if not isinstance(width, int) or width < 1 or not isinstance(names, list) or len(names) != width:
            raise LayoutMismatch(f"layout {lid}: width {width!r} and {len(names) if isinstance(names, list) else 'no'} entry names")
        if len(set(names)) != width or not all(isinstance(n, str) and n for n in names):
            raise LayoutMismatch(f"layout {lid}: entry names must be distinct non-empty strings")
        if not isinstance(sha, str) or len(sha) != 64 or any(c not in "0123456789abcdef" for c in sha):
            raise LayoutMismatch(f"layout {lid}: SHA-256 {sha!r}")
        if lid in PINNED_SHA256 and sha != PINNED_SHA256[lid]:
            raise LayoutMismatch(f"layout SHA-256 {sha} is not layout {lid}'s pinned {PINNED_SHA256[lid]}")
        missing = [k for k in ("segments", "groups", "swaps") if not isinstance(block.get(k), list)]
        if missing:
            raise LayoutMismatch(f"layout {lid} ({width}): the block has no {', '.join(missing)}; only layout 1's offsets are pinned in this reader")
        try:
            segments = tuple((str(s["kind"]), int(s["start"]), int(s["end"])) for s in block["segments"])
            groups = tuple((str(g["name"]), int(g["start"]), int(g["end"])) for g in block["groups"])
            swaps = tuple((str(w["name"]), tuple((int(a), int(b)) for a, b in w["pairs"])) for w in block["swaps"])
        except (KeyError, TypeError, ValueError) as err:
            raise LayoutMismatch(f"layout {lid}: a malformed segment, group or swap ({err!r})") from err
        lay = cls(id=lid, name=str(block.get("name", "")), sha256=sha, width=width, entries=tuple(names), segments=segments, groups=groups, swaps=swaps)
        lay._validate()
        return lay

    def _validate(self) -> None:
        """Refuse a layout this code would misread: every entry has one kind this code has a loss for, its name says
        the same, the groups tile the categorical entries, and a swap exchanges like for like."""
        me = f"layout {self.id}"
        at = 0
        kind_of: list[str] = []
        for kind, a, b in self.segments:
            if kind not in KINDS:
                raise LayoutMismatch(f"{me}: segment kind {kind!r}; this reader has a loss for {', '.join(KINDS)}")
            if a != at or b <= a:
                raise LayoutMismatch(f"{me}: segment {kind} [{a}, {b}) does not continue the row at {at}")
            kind_of += [kind] * (b - a)
            at = b
        if at != self.width:
            raise LayoutMismatch(f"{me}: the segments end at {at}, the row at {self.width}")
        group_of: dict[int, int] = {}
        seen = set()
        for g, (name, a, b) in enumerate(self.groups):
            if name in seen or not (0 <= a < b <= self.width) or b - a < 2:
                raise LayoutMismatch(f"{me}: group {name} [{a}, {b})")
            seen.add(name)
            for i in range(a, b):
                if kind_of[i] != "categorical" or i in group_of:
                    raise LayoutMismatch(f"{me}: group {name} covers entry {i} ({self.entries[i]}), which is {kind_of[i]} or in another group")
                if not self.entries[i].startswith(name + "=") or len(self.entries[i]) == len(name) + 1:
                    raise LayoutMismatch(f"{me}: entry {i} is named {self.entries[i]!r}, not an item of group {name}")
                group_of[i] = g
        for i, (kind, name) in enumerate(zip(kind_of, self.entries)):
            ok = {
                "continuous": "=" not in name and not name.endswith((".enabled", " present", " depth")),
                "categorical": i in group_of,
                "structure": name.endswith(".enabled"),
                "presence": name.endswith(" present"),
                "depth": name.endswith(" depth"),
            }[kind]
            if not ok:
                raise LayoutMismatch(f"{me}: entry {i} ({name!r}) is in a {kind} segment, which its name does not say")
        if len(self.swaps) > MAX_SWAPS:
            raise LayoutMismatch(f"{me}: {len(self.swaps)} interchangeable pairs; this reader takes at most {MAX_SWAPS}")
        used: set[int] = set()
        names = set()
        for name, pairs in self.swaps:
            if name in names or not pairs:
                raise LayoutMismatch(f"{me}: swap {name!r} is empty or listed twice")
            names.add(name)
            for a, b in pairs:
                if not (0 <= a < self.width and 0 <= b < self.width) or a == b or a in used or b in used:
                    raise LayoutMismatch(f"{me}: swap {name} pairs {a} and {b}: out of the row, or an entry used twice")
                used |= {a, b}
                if kind_of[a] != kind_of[b]:
                    raise LayoutMismatch(f"{me}: swap {name} exchanges a {kind_of[a]} entry ({a}) with a {kind_of[b]} one ({b})")
            # A categorical group moves whole, onto a group of the same size and item order; never half of one.
            image = {a: b for a, b in pairs} | {b: a for a, b in pairs}
            for g, (gname, a, b) in enumerate(self.groups):
                moved = [i for i in range(a, b) if i in image]
                if not moved:
                    continue
                other = group_of[image[a]] if image.get(a) in group_of else None
                if len(moved) != b - a or other is None or other == g:
                    raise LayoutMismatch(f"{me}: swap {name} moves part of group {gname}")
                oname, oa, ob = self.groups[other]
                if ob - oa != b - a or any(image[a + k] != oa + k or self.entries[a + k].split("=", 1)[1] != self.entries[oa + k].split("=", 1)[1] for k in range(b - a)):
                    raise LayoutMismatch(f"{me}: swap {name} does not map group {gname} onto {oname} item for item")


def _explicit(block: dict) -> dict:
    return {k: block.get(k) for k in ("segments", "groups", "swaps")}


#: Layout 1 as data, from the constants above (the model contract's offsets and its one swap, the two LFOs).
LAYOUT_1 = Layout(
    id=LAYOUT_ID,
    name=LAYOUT_NAME,
    sha256=LAYOUT_SHA256,
    width=WIDTH,
    entries=tuple(expected_entry_names()),
    segments=(("continuous", *CONTINUOUS), ("categorical", *CATEGORICAL), ("structure", *STRUCTURE), ("presence", *PRESENCE), ("depth", *DEPTH)),
    groups=GROUPS,
    swaps=(("lfo1<->lfo2", SWAP_PAIRS),),
)
LAYOUT_1._validate()


def of_checkpoint(state: dict) -> Layout:
    """The layout a training checkpoint was written for: its ``layout`` block, or layout 1 (every checkpoint before
    lane MLW, v0-b's included, and every layout-1 checkpoint since: they carry no block)."""
    return Layout.from_block(state["layout"]) if state.get("layout") else LAYOUT_1


def check_layout_block(layout: dict, feature_set: dict) -> Layout:
    """Refuse a shard manifest whose layout this code would misread or whose feature set is not feature set 1;
    otherwise the :class:`Layout` to train on (``LAYOUT_1`` for layout 1's block)."""
    lay = Layout.from_block(layout)
    if feature_set.get("id") != FEATURE_SET_ID:
        raise LayoutMismatch(f"feature set {feature_set.get('id')}; this reader reads feature set 1")
    dims = {i["name"]: tuple(i["dims"]) for i in feature_set.get("inputs", [])}
    if dims != {"mel": MEL_SHAPE, "context": (CONTEXT_LEN,)}:
        raise LayoutMismatch(f"feature set inputs {dims}")
    return lay
