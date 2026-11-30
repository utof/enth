"""``python -m enth_ml.polish <command>``: the lane's runs (docs/s2b-polish.md has the exact invocations).

* ``fidelity --count N --out rows.jsonl``: the two acceptance checks over N generator patches.
* ``prepare --budget B --out DIR [--manifest M --set S --ids KEY]``: render the uploads and run ``enth create`` on each.
* ``measure --cases DIR --budget B --out rows.jsonl [--shard i/n]``: the arms for every finalist.
* ``measure-create --cases DIR --budget B --out rows.jsonl``: the polish under a copy of create's own objective.
* ``report --rows rows.jsonl [--kind measure-create]``: a measurement's statistics.

``ENTH_BIN`` (or ``--enth``) names a release build of the ``enth`` CLI.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import sys


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="python -m enth_ml.polish", description=__doc__.split("\n\n")[0])
    parser.add_argument("--enth", default=None, help="the enth binary (default: $ENTH_BIN, then `enth`)")
    parser.add_argument("--workers", type=int, default=1, help="worker threads for enth match and create")
    sub = parser.add_subparsers(dest="command", required=True)
    fid = sub.add_parser("fidelity")
    fid.add_argument("--count", type=int, default=100)
    fid.add_argument("--seed", type=int, default=1)
    fid.add_argument("--moves", type=int, default=2, help="random moves per module group and per patch")
    fid.add_argument("--out", type=pathlib.Path, required=True)
    prep = sub.add_parser("prepare")
    prep.add_argument("--budget", type=int, default=4000)
    prep.add_argument("--out", type=pathlib.Path, required=True)
    prep.add_argument("--repo", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parents[3])
    prep.add_argument("--manifest", default=None, help="a target manifest under the repo (default: GR3's synth.toml)")
    prep.add_argument("--set", action="append", default=[], help="keep the dev targets of this set (repeatable)")
    prep.add_argument("--ids", default=None, help="also keep the ids the manifest lists at this dotted key")
    meas = sub.add_parser("measure")
    meas.add_argument("--cases", type=pathlib.Path, required=True)
    meas.add_argument("--budget", type=int, default=4000)
    meas.add_argument("--out", type=pathlib.Path, required=True)
    meas.add_argument("--shard", default="0/1")
    meas.add_argument("--top", type=int, default=2)
    meas.add_argument("--long-budget", type=int, default=2000)
    meas.add_argument("--tail-start", type=int, default=1000)
    mc = sub.add_parser("measure-create")
    mc.add_argument("--cases", type=pathlib.Path, required=True)
    mc.add_argument("--budget", type=int, default=4000)
    mc.add_argument("--out", type=pathlib.Path, required=True)
    mc.add_argument("--shard", default="0/1")
    mc.add_argument("--top", type=int, default=2)
    mc.add_argument("--window", type=int, default=1000)
    rep = sub.add_parser("report")
    rep.add_argument("--rows", type=pathlib.Path, nargs="+", required=True)
    rep.add_argument("--kind", choices=("measure", "measure-create"), default="measure")
    rep.add_argument("--continued", type=pathlib.Path, default=None, help="measure-create: the cases directory, to read create continued from the longer runs")
    rep.add_argument("--longer", type=int, default=5000)
    args = parser.parse_args(argv)

    if args.command == "report":
        from . import measure, measure_create

        rows = [json.loads(line) for path in args.rows for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
        summary = measure.summarise(rows) if args.kind == "measure" else measure_create.summarise(rows)
        if args.kind == "measure-create" and args.continued is not None:
            from .engine import Engine

            cache = args.rows[0].with_name(args.rows[0].stem + f"-continued-b{args.longer}.jsonl")
            cont = measure_create.continued(Engine(args.enth), args.continued, rows, cache, longer=args.longer)
            summary["create_continued"] = measure_create.summarise_continued(rows, cont)
        print(json.dumps(summary, indent=1))
        return 0

    from .engine import Engine

    engine = Engine(args.enth, workers=args.workers)
    if args.command == "fidelity":
        from . import fidelity

        summary = fidelity.run(engine, args.count, args.out, seed=args.seed, moves=args.moves)
        summary["renders"] = engine.renders
        print(json.dumps(summary, indent=1))
    elif args.command == "prepare":
        from . import targets

        chosen = targets.load_targets(
            args.repo, manifest=args.manifest or targets.GR3_MANIFEST, sets=tuple(args.set), ids_key=args.ids
        )
        for target in chosen:
            case = targets.prepare(engine, args.repo, target, args.out / target["id"], args.budget)
            print(case["id"], case["renders"], case["stop"], flush=True)
    else:
        from . import measure, measure_create

        index, count = (int(x) for x in args.shard.split("/"))
        paths = sorted(args.cases.glob(f"*/case-b{args.budget}-s1.json"))
        cases = [json.loads(p.read_text(encoding="utf-8")) for i, p in enumerate(paths) if i % count == index]
        if args.command == "measure":
            measure.run(engine, cases, args.out, top=args.top, long_budget=args.long_budget, tail_start=args.tail_start)
        else:
            measure_create.run(engine, cases, args.out, top=args.top, window=args.window)
    return 0


if __name__ == "__main__":
    sys.exit(main())
