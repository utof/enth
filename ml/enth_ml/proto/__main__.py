"""``python -m enth_ml.proto``: lane MHP's prototype tools (run from ``ml/``).

    python -m enth_ml.proto outputs --ckpt CKPT --dev DEV --out OUT.npz [--trained] [--limit N]
    python -m enth_ml.proto measure --outputs OUT.npz --out DIR [--procs 3] [--limit N] [--variants mix,pool]
    python -m enth_ml.proto fixture --outputs OUT.npz --out F.json [--count 20]   # cross-check vectors for lane JNT
    python -m enth_ml.proto arms RUNS [--arms field,bins,bins-wide,snap] [--seeds 1,2] [--seed-sd X]   # arms.py
"""

from __future__ import annotations

import argparse
import json
import sys


def main(argv: list[str] | None = None) -> int:
    if argv is None:
        argv = sys.argv[1:]
    if argv and argv[0] == "arms":  # its own parser (arms.py); numpy only
        from .arms import main as arms_main

        return arms_main(argv[1:])
    ap = argparse.ArgumentParser(prog="python -m enth_ml.proto", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    o = sub.add_parser("outputs", help="a checkpoint's outputs on a dev set")
    o.add_argument("--ckpt", required=True)
    o.add_argument("--dev", action="append", required=True)
    o.add_argument("--out", required=True)
    o.add_argument("--trained", action="store_true", help="the trained f32 weights instead of the stored (folded, f16) ones")
    o.add_argument("--limit", type=int, default=None)
    m = sub.add_parser("measure", help="the joint decode against today's heads on those outputs")
    m.add_argument("--outputs", required=True)
    m.add_argument("--out", required=True)
    m.add_argument("--procs", type=int, default=3)
    m.add_argument("--limit", type=int, default=None)
    m.add_argument("--variants", default=None)
    fx = sub.add_parser("fixture", help="cross-check vectors of the reference decode for lane JNT's port")
    fx.add_argument("--outputs", required=True)
    fx.add_argument("--out", required=True)
    fx.add_argument("--count", type=int, default=20)
    args = ap.parse_args(argv)
    if args.cmd == "fixture":
        from . import measure

        print(json.dumps(measure.fixture(args.outputs, args.out, args.count)))
        return 0
    if args.cmd == "outputs":
        from .outputs import dump

        print(json.dumps(dump(args.ckpt, args.dev, args.out, stored=not args.trained, limit=args.limit)))
        return 0
    if args.cmd == "measure":
        from . import measure

        variants = tuple(args.variants.split(",")) if args.variants else measure.DEFAULT_VARIANTS
        s = measure.run(args.outputs, args.out, args.procs, args.limit, variants)
        print(measure.table_md(s))
        return 0
    return 2


if __name__ == "__main__":
    sys.exit(main())
