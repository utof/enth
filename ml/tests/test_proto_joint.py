"""Lane MHP: the joint decode's reference implementation against brute force (``enth_ml/proto/joint.py``)."""

from __future__ import annotations

import itertools
import unittest

from train_support import needs_numpy


def small_table():
    """Two flags, a 2 x 2 grid of cells (two interchangeable sources), three groups: one free, one behind a flag,
    one per source row; the swap exchanges the rows and their groups."""
    from enth_ml.proto.units import CELL, FLAG, GROUP, Table, Var

    vars_ = [
        Var("a.enabled", FLAG, 0, 1),
        Var("b.enabled", FLAG, 1, 2),
        Var("s1->x", CELL, 2, 3),
        Var("s1->y", CELL, 3, 4),
        Var("s2->x", CELL, 4, 5),
        Var("s2->y", CELL, 5, 6),
        Var("free", GROUP, 6, 9),
        Var("a.kind", GROUP, 9, 11, ("flag", 0)),
        Var("s1.shape", GROUP, 11, 14, ("any", (2, 3))),
        Var("s2.shape", GROUP, 14, 17, ("any", (4, 5))),
    ]
    perm = list(range(len(vars_)))
    for a, b in ((2, 4), (3, 5), (8, 9)):
        perm[a], perm[b] = b, a
    return Table(tuple(vars_), (tuple(perm),), 17)


def brute(table, m):
    """Every canonical choice with its probability, by enumeration."""
    from enth_ml.proto import joint as J

    out = {}
    for raw in itertools.product(*[range(v.options) for v in table.vars]):
        c = table.canonical(raw)
        if c not in out:
            out[c] = J.probability(table, m, c)
    return out


@needs_numpy
class JointDecode(unittest.TestCase):
    def setUp(self) -> None:
        import numpy as np

        self.np = np
        self.table = small_table()

    def outputs(self, seed: int, heads: int = 3, scale: float = 2.0):
        rng = self.np.random.default_rng(seed)
        return rng.normal(0, scale, size=(heads, self.table.width)), rng.normal(0, 1, size=heads)

    def test_the_canonical_choices_carry_all_the_probability(self) -> None:
        from enth_ml.proto import joint as J

        for seed in range(3):
            hyp, conf = self.outputs(seed)
            m = J.model_of(self.table, hyp, conf)
            self.assertAlmostEqual(sum(brute(self.table, m).values()), 1.0, places=9)

    def test_top_k_is_the_brute_force_order(self) -> None:
        from enth_ml.proto import joint as J

        for seed in range(6):
            for pooled in (False, True):
                hyp, conf = self.outputs(seed)
                m = J.model_of(self.table, hyp, conf, pooled=pooled)
                every = brute(self.table, m)
                # One entry per swap class: its more probable member (ties: the smaller choice).
                best: dict = {}
                for c, p in sorted(every.items(), key=lambda cp: (-cp[1], cp[0])):
                    best.setdefault(self.table.key(c), (c, p))
                want = sorted(best.values(), key=lambda cp: (-cp[1], cp[0]))[:12]
                got = J.top_k(self.table, m, 12, pair_model=J.model_of(self.table, hyp, conf) if pooled else None).starts
                self.assertEqual([s.choice for s in got], [c for c, _ in want])
                for s, (_, p) in zip(got, want):
                    self.assertAlmostEqual(s.probability, p, places=12)

    def test_the_starts_are_distinct_and_a_swap_counts_once(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(11)
        m = J.model_of(self.table, hyp, conf)
        starts = J.top_k(self.table, m, 40).starts
        keys = [self.table.key(s.choice) for s in starts]
        self.assertEqual(len(set(keys)), len(keys))
        for s in starts:
            self.assertGreaterEqual(s.probability, J.probability(self.table, m, self.table.swapped(s.choice)) - 1e-15)

    def test_the_first_start_of_agreeing_heads_is_their_choice(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(5, heads=1, scale=4.0)
        hyp = self.np.repeat(hyp, 4, axis=0)
        conf = self.np.zeros(4)
        m = J.model_of(self.table, hyp, conf)
        first = J.top_k(self.table, m, 1).starts[0]
        own = J.head_choice(self.table, hyp[0])
        self.assertEqual(self.table.key(first.choice), self.table.key(own))
        self.assertEqual(first.head, 0)  # ties to the lower head

    def test_pairing(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(7, heads=4)
        m = J.model_of(self.table, hyp, conf)
        agree = J.top_k(self.table, m, 4, pairing="agree").starts
        for s in agree:
            self.assertEqual(s.head, int(self.np.argmax(J.weights_at(self.table, m, s.choice))))
        distinct = J.top_k(self.table, m, 4, pairing="distinct").starts
        self.assertEqual(sorted(s.head for s in distinct), [0, 1, 2, 3])
        self.assertEqual([s.choice for s in distinct], [s.choice for s in agree])

    def test_decode_gives_every_head_one_start(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(21, heads=8)
        m = J.model_of(self.table, hyp, conf)
        top = J.top_k(self.table, m, 8, pairing="distinct").starts
        for j in range(1, 9):
            starts = J.decode(self.table, m, j)
            self.assertEqual(sorted(s.head for s in starts), list(range(8)))
            self.assertEqual([s.choice for s in starts[:j]], [s.choice for s in top[:j]])  # the J choices, in order
            self.assertEqual(len({s.choice for s in starts}), j)
            for s in starts[j:]:
                # A head left over joins the choice it finds most probable of the J.
                w = [J.weights_at(self.table, m, c.choice)[s.head] for c in starts[:j]]
                self.assertEqual(s.choice, starts[int(self.np.argmax(w))].choice)
        self.assertEqual([(s.choice, s.head) for s in J.decode(self.table, m, 8)], [(s.choice, s.head) for s in top])

    def test_agreeing_heads_keep_their_rows_on_their_choice(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(5, heads=1, scale=4.0)
        hyp = self.np.repeat(hyp, 8, axis=0)
        conf = self.np.linspace(1.0, 0.0, 8)
        m = J.model_of(self.table, hyp, conf)
        starts = J.decode(self.table, m, 3)
        own = self.table.key(J.head_choice(self.table, hyp[0]))
        self.assertEqual([self.table.key(s.choice) == own for s in starts], [True, False, False] + [True] * 5)
        self.assertEqual([s.head for s in starts], [0, 1, 2, 3, 4, 5, 6, 7])

    def test_decode_keep_never_loses_a_heads_own_choice(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(31, heads=8, scale=1.0)
        hyp[5] = hyp[0]  # two repeats of head 0's choice, with lower confidences
        hyp[6] = hyp[0]
        conf[0], conf[5], conf[6] = 3.0, -2.0, -3.0
        m = J.model_of(self.table, hyp, conf)
        key = self.table.key
        own = [J.head_choice(self.table, hyp[h]) for h in range(8)]
        today = J.decode_keep(self.table, m, hyp, conf)
        order = sorted(range(8), key=lambda h: (-conf[h], h))
        self.assertEqual([(s.head, s.choice) for s in today], [(h, own[h]) for h in order])  # today's decode
        self.assertGreaterEqual(8 - len({key(c) for c in own}), 2)
        for replace, extra in ((1, 0), (2, 0), (0, 3), (2, 2), (3, 0), (4, 1), (8, 0)):
            starts = J.decode_keep(self.table, m, hyp, conf, replace=replace, extra=extra)
            repeats = 8 - len({key(c) for c in own})
            dropped = min(replace, repeats)
            self.assertEqual(len(starts), 8 + extra)
            self.assertTrue({key(c) for c in own} <= {key(s.choice) for s in starts})
            kept = starts[: 8 - dropped]
            self.assertTrue(all(s.choice == own[s.head] for s in kept))
            new = starts[8 - dropped :]
            self.assertEqual(len(new), dropped + extra)
            self.assertFalse({key(s.choice) for s in new} & {key(c) for c in own})
            self.assertEqual(len({key(s.choice) for s in new}), len(new))
            probs = [s.probability for s in new]
            self.assertEqual(probs, sorted(probs, reverse=True))
            if replace >= 1:
                self.assertNotIn(6, [s.head for s in kept])  # the lowest-ranked repeat goes first
        # The new choices are the most probable ones that no head has.
        every = brute(self.table, m)
        best: dict = {}
        for c, p in sorted(every.items(), key=lambda cp: (-cp[1], cp[0])):
            best.setdefault(key(c), (c, p))
        want = [c for c, _ in sorted(best.values(), key=lambda cp: (-cp[1], cp[0])) if key(c) not in {key(o) for o in own}][:3]
        self.assertEqual([s.choice for s in J.decode_keep(self.table, m, hyp, conf, extra=3)[8:]], want)

    def test_a_hidden_variable_is_closed(self) -> None:
        from enth_ml.proto import joint as J
        from enth_ml.proto.units import DEAD

        hyp, conf = self.outputs(3)
        m = J.model_of(self.table, hyp, conf)
        free = self.table.index("free")
        starts = J.top_k(self.table, m, 10, hidden=frozenset({free})).starts
        self.assertTrue(all(s.choice[free] == DEAD for s in starts))
        # Summing the free group out of the brute-force table gives the same order.
        merged: dict = {}
        for c, p in brute(self.table, m).items():
            c2 = tuple(DEAD if i == free else v for i, v in enumerate(c))
            merged[c2] = merged.get(c2, 0.0) + p
        self.assertAlmostEqual(starts[0].probability, max(merged.values()), places=12)

    def test_the_row_decodes_to_the_choice(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(9)
        m = J.model_of(self.table, hyp, conf)
        for s in J.top_k(self.table, m, 6).starts:
            row = J.row_of(self.table, hyp, s)
            self.assertEqual(J.head_choice(self.table, row), s.choice)

    def test_deterministic(self) -> None:
        from enth_ml.proto import joint as J

        hyp, conf = self.outputs(13)
        a = J.top_k(self.table, J.model_of(self.table, hyp, conf), 8)
        b = J.top_k(self.table, J.model_of(self.table, hyp.copy(), conf.copy()), 8)
        self.assertEqual([(s.choice, s.probability, s.head) for s in a.starts], [(s.choice, s.probability, s.head) for s in b.starts])
        self.assertEqual(a.expanded_at, b.expanded_at)


@needs_numpy
class Layout1Table(unittest.TestCase):
    def test_it_covers_the_discrete_entries_once(self) -> None:
        from enth_ml.model import layout as L
        from enth_ml.proto.units import layout1

        t = layout1()
        covered = sorted(i for v in t.vars for i in range(v.start, v.end))
        self.assertEqual(covered, list(range(L.CATEGORICAL[0], L.PRESENCE[1])))
        self.assertEqual(len(t.vars), 27)
        kinds = [v.kind for v in t.vars]
        self.assertEqual(kinds, ["flag"] * 4 + ["cell"] * 16 + ["group"] * 7)  # structure first

    def test_the_swap_is_the_layouts(self) -> None:
        from enth_ml.model import layout as L
        from enth_ml.proto.units import layout1, row_swap

        t = layout1()
        perm = row_swap(t)
        want = L.swap_permutation()
        c0, c1 = L.CATEGORICAL[0], L.PRESENCE[1]
        self.assertEqual(perm[c0:c1], want[c0:c1])
        self.assertEqual(t.swapped(t.swapped(tuple(range(27)))), tuple(range(27)))

    def test_gates_come_before_what_they_gate(self) -> None:
        from enth_ml.proto.units import layout1

        t = layout1()
        for i, v in enumerate(t.vars):
            if v.gate is not None:
                gates = (v.gate[1],) if v.gate[0] == "flag" else v.gate[1]
                self.assertTrue(all(g < i for g in gates), v.name)


if __name__ == "__main__":
    unittest.main()
