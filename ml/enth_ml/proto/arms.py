"""The T1 arms read together: ``compare``'s verdict for each arm against the base arm, and the prototype's numbers.

    python -m enth_ml.proto arms RUNS [--arms field,bins,bins-wide,snap] [--seeds 1,2] [--seed-sd X] [--out DIR]

``RUNS`` holds ``mhp-<arm>-s<seed>`` run directories (``t1-<arm>.toml``; ``scripts`` in docs/s2b-heads.md). Per arm it
writes into ``DIR`` (default ``RUNS/mhp-compare``):

* ``compare-<arm>.md`` and ``.json``: ``python -m enth_ml.train compare base-s1,base-s2 <arm>-s1,<arm>-s2`` (A is the
  base arm, so "B better" means the arm wins), on dev best-of-K by **the reference loss**, the same measure in every arm;
* ``compare-<arm>-fieldavg.md``: the same test on ``fa_best``, the best head's loss with every field weighted equally
  (``heads.ProtoMetrics``), which is the measure the field-averaged arm is built for;

and ``arms.md``: one row per run with the logged numbers at its last evaluation, and ``two-numbers.md``: the heads'
similarity on discrete choices and the oracle gap at every evaluation of every run. Numpy only.
"""

from __future__ import annotations

import argparse
import io
import json
import pathlib
import sys

import numpy as np

from ..train import compare as C

DEFAULT_ARMS = ("field", "bins", "bins-wide", "snap")


def run_dir(runs: pathlib.Path, arm: str, seed: int) -> pathlib.Path:
    return runs / f"mhp-{arm}-s{seed}"


def _swap_metric(src: pathlib.Path, dst: pathlib.Path, key: str) -> pathlib.Path:
    """A per-sample file whose ``best`` (and ``top``, ``meank``) is the array ``key`` of ``src``'s, so ``compare`` tests
    that measure with its own statistics."""
    with np.load(src) as z:
        arrays = {k: z[k] for k in z.files}
    if key not in arrays:
        raise KeyError(f"{src}: no {key!r} array (was the run evaluated with heads.ProtoMetrics?)")
    for k in C.LOSSES:
        arrays[k] = arrays[key]
    buf = io.BytesIO()
    np.savez(buf, **arrays)
    dst.write_bytes(buf.getvalue())
    return dst


def last_dev(run: pathlib.Path) -> dict | None:
    recs = C.dev_records(run)
    return recs[-1] if recs else None


def _pc(x) -> str:
    return "—" if x is None else f"{100 * x:.1f} %"


def _f(x, nd: int = 4) -> str:
    return "—" if x is None else f"{x:.{nd}f}"


def arms_table(runs: pathlib.Path, arms: tuple[str, ...], seeds: tuple[int, ...]) -> str:
    lines = [
        "| Run | Step | Best of 8 | Top-ranked | Field-averaged best | Head similarity | Pairs identical | Oracle gap (top - best) | Oracle gap (mean - best) / mean | Discrete oracle | `osc1.semi` within 1 JND: best / top / some head | `osc2.semi` within 1 JND: best / top / some head | Octave off: `osc1` / `osc2` (top) |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |",
    ]
    for arm in ("base",) + tuple(arms):
        for seed in seeds:
            d = run_dir(runs, arm, seed)
            r = last_dev(d)
            if r is None:
                lines.append(f"| `{d.name}` | not run |" + " |" * 11)
                continue
            p = r.get("proto", {})
            e = p.get("entries", {})

            def semi(name: str) -> str:
                x = e.get(name, {})
                return f"{_pc(x.get('best', {}).get('within_1jnd'))} / {_pc(x.get('top', {}).get('within_1jnd'))} / {_pc(x.get('some_head_within_1jnd'))}"

            octave = f"{_pc(e.get('osc1.semi', {}).get('top', {}).get('octave_off'))} / {_pc(e.get('osc2.semi', {}).get('top', {}).get('octave_off'))}"
            lines.append(
                f"| `{d.name}` | {r['step']} | {_f(r.get('loss_best'))} | {_f(r.get('loss_top'))} | {_f(p.get('field_avg_best'))} | {_f(p.get('head_similarity'))} | {_pc(p.get('pairs_identical'))} | "
                f"{_f(p.get('oracle_gap'))} | {_pc(p.get('oracle_gap_rel'))} | {_pc(p.get('discrete_oracle'))} | {semi('osc1.semi')} | {semi('osc2.semi')} | {octave} |"
            )
    return "\n".join(lines) + "\n"


def two_numbers(runs: pathlib.Path, arms: tuple[str, ...], seeds: tuple[int, ...]) -> str:
    lines = ["| Run | Step | Head similarity | Oracle gap (top - best) | Oracle gap (mean - best) / mean | Distinct of 8 (raw) |", "| --- | ---: | ---: | ---: | ---: | ---: |"]
    for arm in ("base",) + tuple(arms):
        for seed in seeds:
            d = run_dir(runs, arm, seed)
            for r in C.dev_records(d):
                p = r.get("proto", {})
                lines.append(f"| `{d.name}` | {r['step']} | {_f(p.get('head_similarity'))} | {_f(p.get('oracle_gap'))} | {_pc(p.get('oracle_gap_rel'))} | {_f(r.get('discrete', {}).get('distinct_mean'), 2)} |")
    return "\n".join(lines) + "\n"


def run(runs: str | pathlib.Path, arms: tuple[str, ...] = DEFAULT_ARMS, seeds: tuple[int, ...] = (1, 2), seed_sd: float | None = None, out: str | pathlib.Path | None = None, log=print) -> dict:
    runs = pathlib.Path(runs)
    out = pathlib.Path(out) if out else runs / "mhp-compare"
    out.mkdir(parents=True, exist_ok=True)
    verdicts: dict = {}
    base = [run_dir(runs, "base", s) for s in seeds]
    for arm in arms:
        dirs = [run_dir(runs, arm, s) for s in seeds]
        have = [s for s, a, b in zip(seeds, base, dirs) if C.persample_files(a) and C.persample_files(b)] if all(d.is_dir() for d in base + dirs) else []
        if not have:
            verdicts[arm] = {"verdict": "not run"}
            log(f"{arm}: not run (no per-sample file in {dirs[0].name} or its base)")
            continue
        a = [str(run_dir(runs, "base", s)) for s in have]
        b = [str(run_dir(runs, arm, s)) for s in have]
        rep = C.compare(a, b, seed_sd=seed_sd)
        (out / f"compare-{arm}.md").write_text(C.format_report(rep) + "\n")
        (out / f"compare-{arm}.json").write_text(json.dumps(rep, indent=1) + "\n")
        verdicts[arm] = {"verdict": rep["verdict"]["verdict"], "delta": rep["losses"]["best"]["delta"], "se": rep["losses"]["best"]["se"], "threshold": rep["verdict"]["threshold"], "rule": rep["verdict"]["rule"], "seeds": have}
        try:
            tmp = out / "fieldavg"
            tmp.mkdir(exist_ok=True)
            fa, fb = [], []
            for s in have:
                for arm_name, sink in (("base", fa), (arm, fb)):
                    files = C.persample_files(run_dir(runs, arm_name, s))
                    step = max(files)
                    sink.append(str(_swap_metric(files[step], tmp / f"{arm_name}-s{s}.npz", "fa_best")))
            rep2 = C.compare(fa, fb, seed_sd=None)
            (out / f"compare-{arm}-fieldavg.md").write_text("Measure: the best head's loss with every field weighted equally (fa_best); the seed SD here is this measure's own.\n\n" + C.format_report(rep2) + "\n")
            verdicts[arm]["fieldavg"] = {"verdict": rep2["verdict"]["verdict"], "delta": rep2["losses"]["best"]["delta"], "se": rep2["losses"]["best"]["se"], "threshold": rep2["verdict"]["threshold"]}
        except (KeyError, ValueError) as err:
            verdicts[arm]["fieldavg"] = {"verdict": f"not read: {err}"}
        log(f"{arm}: {verdicts[arm]['verdict']} (delta {verdicts[arm]['delta']:+.4f}, threshold {verdicts[arm]['threshold']:.4f}); field-averaged: {verdicts[arm]['fieldavg'].get('verdict')}")
    (out / "arms.md").write_text(arms_table(runs, arms, seeds))
    (out / "two-numbers.md").write_text(two_numbers(runs, arms, seeds))
    (out / "verdicts.json").write_text(json.dumps(verdicts, indent=1) + "\n")
    return verdicts


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="python -m enth_ml.proto arms", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("runs")
    ap.add_argument("--arms", default=",".join(DEFAULT_ARMS))
    ap.add_argument("--seeds", default="1,2")
    ap.add_argument("--seed-sd", type=float, default=None, help="the T1 calibration's seed SD, used when an arm has one seed")
    ap.add_argument("--out", default=None)
    args = ap.parse_args(argv)
    v = run(args.runs, tuple(a for a in args.arms.split(",") if a), tuple(int(s) for s in args.seeds.split(",")), args.seed_sd, args.out)
    print(json.dumps(v, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
