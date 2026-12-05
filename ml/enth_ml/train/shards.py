"""Reading ``ds1`` shards (lane DG's files, ``tools/datagen/src/shards.rs``; docs/r3.md, "Who computes what").

A shard (format 1) is ``ENTHSHRD``, a ``u32`` format, a ``u32`` header length, the header JSON (``enth.ds1-shard/1``)
padded to byte 1024, then structure-of-arrays at multiples of 64: ``mel`` ``<f4 [n, 3, 128, 64]``, ``context``
``<f4 [n, 5]``, ``label`` ``<f4 [n, W]``, ``mask`` ``<f4 [n, W]`` (0 or 1; W is the layout's width, 102 for layout 1), ``index``, ``seed``, ``gen_seed``
``<u8 [n]``, ``rate`` ``<u4 [n]``, ``source`` ``|u1 [n]``. A run directory has ``manifest.json``
(``enth.ds1-shards/1``): the ids a model's header copies, the per-entry JND scale and its table, and per shard the file,
counts and SHA-256.

**``ds2`` runs (lane DS2, S2b; ``tools/datagen/src/ds2/shard.rs``)** are format 2: format 1 with the label and mask
as wide as the run's layout (346 for layout 2, read from the header) and a tenth array, ``stratum`` ``|u1 [n]``
(``2 * source + register``); the header's schema is ``enth.ds2-shard/1`` and the manifest's ``enth.ds2-shards/1``, with
the sampler's version under ``ds2`` instead of ``ds1``. **A set of runs may join ``ds1`` runs (layout 1) to ``ds2`` runs
(layout 2):** the set is layout 2, and a ``ds1`` shard's label and mask are widened as they are read, by the layout's
pad (:func:`pad_arrays`; lane MLW step 2). The pad is a table Rust writes (``decode::Pad``), so no label is computed
here; ``tests/test_train_pad.py`` checks it against Rust's own fixture.

numpy only. Python never computes a feature or a label (the ML rules); it reads them.
"""

from __future__ import annotations

import hashlib
import json
import pathlib
import struct
from dataclasses import dataclass, field

import numpy as np

from ..model import layout as L

MAGIC = b"ENTHSHRD"
FORMAT = 1
DATA_START = 1024
HEADER_SCHEMA = "enth.ds1-shard/1"
MANIFEST_SCHEMA = "enth.ds1-shards/1"
ARRAYS = (
    ("mel", "<f4", L.MEL_SHAPE),
    ("context", "<f4", (L.CONTEXT_LEN,)),
    ("label", "<f4", (L.WIDTH,)),
    ("mask", "<f4", (L.WIDTH,)),
    ("index", "<u8", ()),
    ("seed", "<u8", ()),
    ("gen_seed", "<u8", ()),
    ("rate", "<u4", ()),
    ("source", "|u1", ()),
)
SOURCES = ("v1", "preset", "uniform")
# Format 2 (``ds2``): format 1's arrays and the sample's stratum.
FORMAT_2 = 2
HEADER_SCHEMA_2 = "enth.ds2-shard/1"
MANIFEST_SCHEMA_2 = "enth.ds2-shards/1"
STRATUM = ("stratum", "|u1", ())
#: The sampler of a run, by its manifest's schema, and the key its version is under.
SAMPLERS = {MANIFEST_SCHEMA: "ds1", MANIFEST_SCHEMA_2: "ds2"}
#: Dev sets by sampler, as the metrics and the per-sample files name and number them: ``ds1``'s ``r3/dev`` is old-dev,
#: ``ds2``'s ``s2/dev`` new-dev (docs/phase-s2b.md, "Read at every tier").
DEV_SETS = {"ds1": (0, "old"), "ds2": (1, "new")}


def arrays_for(width: int, fmt: int = FORMAT) -> tuple:
    """Format ``fmt``'s arrays for a layout ``width`` entries wide (``ARRAYS`` is layout 1's: 102; format 2 adds
    ``stratum``)."""
    base = ARRAYS + ((STRATUM,) if fmt == FORMAT_2 else ())
    return tuple((name, dtype, (width,) if name in ("label", "mask") else shape) for name, dtype, shape in base)


def pad_arrays(pad, arrays: dict[str, np.ndarray]) -> dict[str, np.ndarray]:
    """``arrays`` with a narrower layout's ``label`` and ``mask`` widened by ``pad`` (a ``model.layout.Pad``), as Rust's
    ``Pad::apply`` does: the appended values and mask, then the masks copied from an entry of the narrower mask. Arrays
    already ``pad.width`` wide, and the other arrays, are returned as they are."""
    if pad is None or "label" not in arrays or arrays["label"].shape[1] == pad.width:
        return arrays
    label = arrays["label"]
    if label.shape[1] != pad.from_width:
        raise ShardError(f"labels {label.shape[1]} wide: the pad widens {pad.from_width} to {pad.width}")
    n = label.shape[0]
    out = dict(arrays)
    out["label"] = np.concatenate([label, np.broadcast_to(np.asarray(pad.values, dtype=label.dtype), (n, len(pad.values)))], axis=1)
    if "mask" in arrays:
        mask = arrays["mask"]
        wide = np.concatenate([mask, np.broadcast_to(np.asarray(pad.mask, dtype=mask.dtype), (n, len(pad.mask)))], axis=1)
        for a, b, src in pad.copies:
            wide[:, a:b] = mask[:, src : src + 1]
        out["mask"] = wide
    return out


class ShardError(ValueError):
    """A file that is not a format-1 shard, or a run that disagrees with itself or with this reader."""


def read_header(path: pathlib.Path | str, width: int | None = None) -> dict:
    """The shard's header (its arrays' offsets included), from the first 1024 bytes. The label and the mask are as
    wide as the run's layout (102 for layout 1); ``width`` refuses any other."""
    with open(path, "rb") as fh:
        head = fh.read(DATA_START)
    if len(head) < DATA_START or head[:8] != MAGIC:
        raise ShardError(f"{path}: not a shard file")
    fmt, hlen = struct.unpack_from("<II", head, 8)
    if fmt not in (FORMAT, FORMAT_2):
        raise ShardError(f"{path}: shard format {fmt}; this reader reads {FORMAT} and {FORMAT_2}")
    if 16 + hlen > DATA_START:
        raise ShardError(f"{path}: the header is longer than its block")
    header = json.loads(head[16 : 16 + hlen])
    if header.get("schema") != (HEADER_SCHEMA if fmt == FORMAT else HEADER_SCHEMA_2) or header.get("format") != fmt:
        raise ShardError(f"{path}: unknown shard header {header.get('schema')}")
    n = int(header["n"])
    got = [(a["name"], a["dtype"], list(a["shape"])) for a in header["arrays"]]
    w = width
    if w is None:  # the label's own width, which the mask must share
        label = [shape for name, _, shape in got if name == "label"]
        w = label[0][1] if label and len(label[0]) == 2 and isinstance(label[0][1], int) and label[0][1] > 0 else L.WIDTH
    want = [(name, dtype, [n, *shape]) for name, dtype, shape in arrays_for(w, fmt)]
    if got != want:
        raise ShardError(f"{path}: the header's arrays are not format {fmt}'s" + (f" for a layout {width} wide" if width is not None else ""))
    return header


def read_shard(path: pathlib.Path | str, names: tuple[str, ...] | None = None, mel_dtype: str = "f4", pad=None) -> dict[str, np.ndarray]:
    """The shard's arrays (all, or ``names``), each read with one ``numpy.fromfile`` call.

    ``mel_dtype="f2"`` converts ``mel`` to ``float16`` after reading (half the memory; see the model card's note on
    storage). A ``.npz`` path is a TR training cache (``cache.py``): its ``mel`` is stored as ``float16``;
    ``mel_dtype="f2"`` returns it as stored, the default widens it to ``float32`` (exactly). ``pad`` (a layout's
    ``Pad``): a narrower label and mask are widened to the layout's (:func:`pad_arrays`)."""
    if pad is not None:
        return pad_arrays(pad, read_shard(path, names, mel_dtype))
    if str(path).endswith(".npz"):
        with np.load(path) as z:
            out = {k: z[k] for k in (names or z.files) if k in z.files}
        if "mel" in out and mel_dtype == "f4":
            out["mel"] = out["mel"].astype(np.float32)
        return out
    header = read_header(path)
    out: dict[str, np.ndarray] = {}
    for a in header["arrays"]:
        if names is not None and a["name"] not in names:
            continue
        count = int(np.prod(a["shape"]))
        arr = np.fromfile(path, dtype=a["dtype"], count=count, offset=int(a["offset"]))
        if arr.size != count:
            raise ShardError(f"{path}: {a['name']} is truncated")
        arr = arr.reshape(a["shape"])
        if a["name"] == "mel" and mel_dtype == "f2":
            arr = arr.astype(np.float16)
        out[a["name"]] = arr
    return out


def sha256_file(path: pathlib.Path | str, chunk: int = 1 << 22) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        while True:
            b = fh.read(chunk)
            if not b:
                break
            h.update(b)
    return h.hexdigest()


@dataclass
class Run:
    """One run directory: its manifest and its shards."""

    path: pathlib.Path
    manifest: dict
    manifest_sha256: str
    layout: L.Layout = L.LAYOUT_1  # what the manifest's layout block describes (model/layout.py)

    @property
    def shards(self) -> list[tuple[pathlib.Path, int]]:
        return [(self.path / s["file"], int(s["kept"])) for s in self.manifest["shards"] if int(s["kept"]) > 0]

    @property
    def kept(self) -> int:
        return int(self.manifest["kept"])

    @property
    def sampler(self) -> str:
        """``ds1`` or ``ds2``: which sampler wrote the run (its manifest's schema); its version is under that key."""
        return SAMPLERS[self.manifest["schema"]]


def load_run(path: pathlib.Path | str) -> Run:
    """Read ``manifest.json`` and check it is a ``ds1`` or ``ds2`` run on feature set 1 and a layout this code reads:
    layout 1, or one whose block spells its segments out (``Layout.from_block``). The JND block must fit the layout."""
    path = pathlib.Path(path)
    mpath = path / "manifest.json"
    raw = mpath.read_bytes()
    m = json.loads(raw)
    if m.get("schema") not in SAMPLERS:
        raise ShardError(f"{mpath}: schema {m.get('schema')}, not {' or '.join(SAMPLERS)}")
    layout = L.check_layout_block(m["layout"], m["feature_set"])
    jnd = m["jnd"]
    n_cont = layout.count("continuous")
    if len(jnd["scale"]) != layout.width or len(jnd["table"]) != n_cont or any(len(r) != 17 for r in jnd["table"]):
        raise ShardError(f"{mpath}: the JND block is not {layout.width} scales and a {n_cont} x 17 table")
    return Run(path=path, manifest=m, manifest_sha256=hashlib.sha256(raw).hexdigest(), layout=layout)


def _jnd_prefix_agrees(narrow: Run, wide: L.Layout, jnd: dict) -> bool:
    """Whether a padded run's JND block is the wide layout's on the prefix (``ds2``'s scale repeats ``ds1``'s rows)."""
    n = wide.old_width
    rows = sum(1 for i in wide.indices("continuous") if i < n)
    return narrow.manifest["jnd"]["scale"] == list(jnd["scale"][:n]) and narrow.manifest["jnd"]["table"] == [list(r) for r in jnd["table"][:rows]]


@dataclass
class Dataset:
    """Several runs read as one set (a stream's shards, possibly from more than one run): they must agree on the ids
    and the JND scale.

    **Mixed layouts (lane MLW step 2):** ``ds1`` runs (layout 1) may join ``ds2`` runs (layout 2). The set is then
    layout 2, its JND block the ``ds2`` runs', and a ``ds1`` run must agree with that block on the prefix; the readers
    widen a ``ds1`` shard by the layout's pad (``pad``). ``wide``: the ``(layout, jnd block)`` to widen to when the set
    holds no run of it (a ``ds1``-only dev set beside a mixed training set, or a layout-2 checkpoint's: ``widened``)."""

    runs: list[Run]
    role: str = ""
    shards: list[tuple[pathlib.Path, int]] = field(default_factory=list)
    wide: tuple | None = None

    def __post_init__(self) -> None:
        if not self.runs:
            raise ShardError("no run")
        first = self.runs[0]
        if self.wide is None and all(r.layout == first.layout for r in self.runs):
            for r in self.runs[1:]:
                if r.sampler != first.sampler:
                    raise ShardError(f"{r.path}: a {r.sampler} run beside {first.path}'s {first.sampler}")
                for k in (first.sampler, "layout", "feature_set", "jnd"):
                    if r.manifest[k] != first.manifest[k]:
                        raise ShardError(f"{r.path}: its {k} differs from {first.path}'s")
            self._layout, self._jnd = first.layout, first.manifest["jnd"]
        else:
            if self.wide is not None:
                wide, jnd = self.wide
                where = f"layout {wide.id}"
            else:
                ref = max(self.runs, key=lambda r: r.layout.width)
                wide, jnd, where = ref.layout, ref.manifest["jnd"], str(ref.path)
            if wide.pad is None:
                raise ShardError(f"{where}: layout {wide.id} has no pad, so runs of other layouts cannot join it")
            groups: dict[bool, Run] = {}
            for r in self.runs:
                same = groups.setdefault(r.layout == wide, r)  # the first run of its kind is the reference
                if r.manifest["feature_set"] != first.manifest["feature_set"]:
                    raise ShardError(f"{r.path}: its feature_set differs from {first.path}'s")
                if r.sampler != same.sampler:
                    raise ShardError(f"{r.path}: a {r.sampler} run beside {same.path}'s {same.sampler}")
                for k in (same.sampler, "layout", "jnd"):
                    if r.manifest[k] != same.manifest[k]:
                        raise ShardError(f"{r.path}: its {k} differs from {same.path}'s")
            if True in groups and groups[True].manifest["jnd"] != jnd:
                raise ShardError(f"{groups[True].path}: its JND block differs from {where}'s")
            if False in groups:
                r = groups[False]
                if r.layout.id != wide.pad.from_layout or r.layout.width != wide.pad.from_width:
                    raise ShardError(f"{r.path}: layout {r.layout.id} ({r.layout.width}) cannot be padded to layout {wide.id}: its pad extends layout {wide.pad.from_layout}")
                if not _jnd_prefix_agrees(r, wide, jnd):
                    raise ShardError(f"{r.path}: its JND block is not {where}'s on layout {r.layout.id}'s entries")
            self._layout, self._jnd = wide, jnd
        self.shards = [s for r in self.runs for s in r.shards]

    @property
    def n(self) -> int:
        return sum(n for _, n in self.shards)

    @property
    def layout(self) -> L.Layout:
        """The set's layout: the runs' (they agree on the block: ``__post_init__``), or the widest when they mix."""
        return self._layout

    @property
    def jnd(self) -> dict:
        """The set's JND block (``scale``, ``table``): the runs', or the wide layout's when some run is padded."""
        return self._jnd

    @property
    def pad(self):
        """The pad the readers apply (``read_shard(..., pad=)``): the layout's, when some run is narrower; else None."""
        lay = self.layout
        return lay.pad if any(r.layout != lay for r in self.runs) else None

    @property
    def jnd_scale(self) -> np.ndarray:
        return np.asarray(self._jnd["scale"], dtype=np.float32)

    @property
    def jnd_table(self) -> np.ndarray:
        return np.asarray(self._jnd["table"], dtype=np.float32)

    @property
    def samplers(self) -> list[str]:
        """The samplers of the set's runs, in run order without repeats."""
        return list(dict.fromkeys(r.sampler for r in self.runs))

    def shards_of(self, sampler: str) -> list[tuple[pathlib.Path, int]]:
        return [s for r in self.runs if r.sampler == sampler for s in r.shards]

    def shard_samplers(self) -> list[str]:
        """Each shard's sampler, in ``shards`` order."""
        return [r.sampler for r in self.runs for _ in r.shards]

    def widened(self, layout: L.Layout, jnd: dict) -> "Dataset":
        """This set read on ``layout`` with the JND block ``jnd`` (a ``ds1``-only dev set beside a mixed training set,
        or under a layout-2 checkpoint): itself when its layout is that already, else a set whose readers pad."""
        if self.layout == layout:
            return self
        return Dataset(runs=self.runs, role=self.role, wide=(layout, jnd))

    def describe(self) -> dict:
        """What a training manifest records of the data (no local path beyond the run directories' names)."""
        out = {
            "role": self.role,
            "samples": self.n,
            "shards": len(self.shards),
            "runs": [
                {
                    "dir": r.path.name,
                    "manifest_sha256": r.manifest_sha256,
                    "stream": r.manifest.get("stream"),
                    "run_seed": r.manifest.get("run_seed"),
                    "count": r.manifest.get("count"),
                    "kept": r.manifest.get("kept"),
                    "skips": r.manifest.get("skips"),
                    "sources": r.manifest.get("sources"),
                    "kind": r.manifest.get("kind"),
                    "engine": r.manifest.get("engine"),
                }
                | ({} if r.sampler == "ds1" else {"sampler": r.sampler, "ds2": r.manifest.get("ds2"), "strata": r.manifest.get("strata")})
                | ({} if r.layout == self.layout else {"padded_from_layout": r.layout.id})
                for r in self.runs
            ],
            "ds1": next((r.manifest.get("ds1") for r in self.runs if r.sampler == "ds1"), None),
            "layout_sha256": self.layout.sha256,
            "feature_set": self.runs[0].manifest["feature_set"].get("id"),
        }
        if self.samplers != ["ds1"] or self.layout.id != L.LAYOUT_ID:
            out["ds2"] = next((r.manifest.get("ds2") for r in self.runs if r.sampler == "ds2"), None)
            out["samples_by_sampler"] = {k: sum(n for _, n in self.shards_of(k)) for k in self.samplers}
            out["layout"] = self.layout.id
        return out


def open_dataset(dirs: list[pathlib.Path | str], role: str = "") -> Dataset:
    return Dataset(runs=[load_run(d) for d in dirs], role=role)


def streams_disjoint(a: Dataset, b: Dataset) -> bool:
    """Train and dev must come from different stream keys (docs/r3.md: splits by stream key, never index ranges)."""
    sa = {r.manifest.get("stream") for r in a.runs}
    sb = {r.manifest.get("stream") for r in b.runs}
    return not (sa & sb)


# -- writing (tests only: lane DG writes real shards) ------------------------------------------------------------------


def write_shard(path: pathlib.Path | str, arrays: dict[str, np.ndarray], meta: dict | None = None) -> int:
    """Write a format-1 shard with DG's layout (for tests and fixtures), or a format-2 one (``ds2``) when ``arrays``
    holds ``stratum``. Returns the file's size."""
    n = int(arrays["label"].shape[0])
    fmt = FORMAT_2 if "stratum" in arrays else FORMAT
    spec = arrays_for(int(arrays["label"].shape[1]), fmt)
    infos = []
    at = DATA_START
    for name, dtype, shape in spec:
        nbytes = int(np.prod([n, *shape])) * np.dtype(dtype).itemsize
        infos.append({"name": name, "dtype": dtype, "shape": [n, *shape], "offset": at, "bytes": nbytes})
        at = (at + nbytes + 63) // 64 * 64
    header = {"schema": HEADER_SCHEMA if fmt == FORMAT else HEADER_SCHEMA_2, "format": fmt, **(meta or {}), "n": n, "arrays": infos}
    js = json.dumps(header, separators=(",", ":")).encode()
    assert 16 + len(js) <= DATA_START
    end = infos[-1]["offset"] + infos[-1]["bytes"]
    buf = bytearray(b" " * DATA_START)
    buf[0:8] = MAGIC
    buf[8:16] = struct.pack("<II", fmt, len(js))
    buf[16 : 16 + len(js)] = js
    buf.extend(b"\0" * (end - DATA_START))
    for info, (name, dtype, shape) in zip(infos, spec):
        a = np.ascontiguousarray(arrays[name], dtype=dtype).reshape([n, *shape])
        buf[info["offset"] : info["offset"] + info["bytes"]] = a.tobytes()
    pathlib.Path(path).write_bytes(bytes(buf))
    return len(buf)
