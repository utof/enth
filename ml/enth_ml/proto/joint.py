"""The structure-first joint decode, as a reference implementation (docs/s2b-heads.md, "The joint decode").

**The probability model.** The network gives K head rows and K confidence logits. Head ``h`` gives every discrete
variable ``v`` (``units.Table``) a distribution ``p[h][v]``: a sigmoid of its logit for a flag or a route cell, a
softmax of its logits for a categorical group. A joint choice ``c`` (one value per variable, ``DEAD`` where a gate is
closed) has the probability

    P(c) = sum_h  pi[h] * prod_{v live in c} p[h][v][c[v]],        pi = softmax(confidence)

a mixture over the heads of products over the live variables. A dead variable contributes the factor 1: its
alternatives are summed out, because no decoded patch can tell them apart. This is the law of total probability under
the winner-takes-all training: a head's cross-entropy terms are trained on the samples it wins, so ``p[h]`` estimates
the choice given that ``h`` wins, and the confidence head is trained on which head wins.

**The search.** Best-first branch and bound over the variables in table order (flags, cells, groups: structure
first). A node is a prefix; its weights are ``w[h] = pi[h] * prod p[h][v][c[v]]`` over the decided variables and its
priority is ``sum_h w[h] * ub[h]``, where ``ub[h]`` is the product over the undecided variables of the largest
probability head ``h`` gives one of its options (1 for a variable whose gate is still open to be closed). The bound is
never below the best completion, and a complete choice's priority is its probability, so complete choices leave the
queue in descending probability. Ties leave in ascending order of the choice (lexicographic, ``DEAD`` first).

**Distinct, and the swap.** A popped choice is kept unless its ``signature`` was kept before. The default signature
is ``Table.key``: the smaller of the choice and its swapped image, so two choices that differ only by a listed swap
count as one, and the orientation kept is the more probable one. A caller that can decode (lane JNT) passes the
decoded patch's discrete signature instead, which also merges what the phrase hides.

**The row.** Choice ``c`` takes the continuous values and depths of the head with the largest ``w[h]`` at ``c`` (the
head most responsible for it; ties to the lower head): ``pairing="agree"``. ``pairing="distinct"`` gives each head to
at most one choice while heads remain, in probability order, so the K starts keep K different continuous rows.

**The decodes.** ``decode_keep`` is the one lane JNT builds: today's starts (each head's own choice with its own row)
with the lowest-ranked repeats replaced by, and optionally extended with, the most probable choices no head chose.
``decode`` is the plan's first idea (K rows over the J most probable choices), kept for the measurement.

Arithmetic is ``float64`` on probabilities computed from the ``f32`` logits; the Rust port reads its own kernels'
``sigmoid`` and ``softmax`` (``ops.rs``) and must fix the same orders: ``w`` is multiplied in variable order, sums over
heads ascend. Numpy only.
"""

from __future__ import annotations

import heapq
from dataclasses import dataclass

import numpy as np

from .units import DEAD, GROUP, Table


@dataclass
class Model:
    """The probabilities of one sound: ``pi`` [H] and, per variable, ``p[v]`` [options, H] (``float64``)."""

    pi: np.ndarray
    p: list[np.ndarray]
    ub: list[np.ndarray]  # per variable: the largest option probability of each head, [H]

    @property
    def heads(self) -> int:
        return len(self.pi)


def _softmax(x: np.ndarray, axis: int = -1) -> np.ndarray:
    x = x - x.max(axis=axis, keepdims=True)
    e = np.exp(x)
    return e / e.sum(axis=axis, keepdims=True)


def _sigmoid(x: np.ndarray) -> np.ndarray:
    return 1.0 / (1.0 + np.exp(-x))


def model_of(table: Table, hyp: np.ndarray, conf: np.ndarray, weights: str = "conf", pooled: bool = False, t_head: float = 1.0, t_conf: float = 1.0) -> Model:
    """The mixture of one sound from ``hyp`` [K, W] and ``conf`` [K].

    ``weights``: ``"conf"`` (``softmax(conf / t_conf)``) or ``"uniform"``. ``pooled=True`` collapses the mixture to one
    component whose per-variable distribution is the heads' weighted mean: the independent model the measurement
    compares against. ``t_head`` divides every discrete logit (a calibration knob; 1 is the model as trained).
    """
    hyp = np.asarray(hyp, dtype=np.float64)
    k = hyp.shape[0]
    pi = _softmax(np.asarray(conf, dtype=np.float64) / t_conf) if weights == "conf" else np.full(k, 1.0 / k)
    p: list[np.ndarray] = []
    for v in table.vars:
        z = hyp[:, v.start : v.end] / t_head
        if v.kind == GROUP:
            q = _softmax(z, axis=1).T  # [options, K]
        else:
            on = _sigmoid(z[:, 0])
            q = np.stack([1.0 - on, on])
        p.append(q)
    if pooled:
        p = [(q * pi).sum(axis=1, keepdims=True) for q in p]
        pi = np.ones(1)
    return Model(pi, p, [q.max(axis=0) for q in p])


def probability(table: Table, m: Model, choice: tuple[int, ...]) -> float:
    """``P(choice)`` under the mixture (dead variables contribute 1)."""
    return float(weights_at(table, m, choice).sum())


def weights_at(table: Table, m: Model, choice: tuple[int, ...]) -> np.ndarray:
    """``w[h] = pi[h] * prod p[h][v][c[v]]`` over the live variables of ``choice``."""
    w = m.pi.copy()
    for i, c in enumerate(choice):
        if c != DEAD:
            w = w * m.p[i][c]
    return w


def head_choice(table: Table, hyp_row: np.ndarray) -> tuple[int, ...]:
    """What today's decode reads from one head: the arg-max of each group (ties: the lower item), a flag or cell on
    above 0, dead variables marked."""
    raw = []
    for v in table.vars:
        z = hyp_row[v.start : v.end]
        raw.append(int(np.argmax(z)) if v.kind == GROUP else int(z[0] > 0.0))
    return table.canonical(raw)


def label_choice(table: Table, label: np.ndarray) -> tuple[int, ...]:
    """A label row's choice, uncanonicalised (the mask says which variables count)."""
    return tuple(int(np.argmax(label[v.start : v.end])) if v.kind == GROUP else int(label[v.start] > 0.5) for v in table.vars)


@dataclass
class Start:
    choice: tuple[int, ...]
    probability: float
    head: int  # whose continuous values and depths it takes
    weights: np.ndarray  # w[h] at the choice


@dataclass
class Result:
    starts: list[Start]
    expanded: int  # nodes taken from the queue
    capped: bool  # the node cap ended the search before K choices were found
    expanded_at: list[int]  # nodes taken when each start was found


def top_k(table: Table, m: Model, k: int, signature=None, pairing: str = "agree", max_nodes: int = 200_000, hidden: frozenset[int] = frozenset(), pair_model: Model | None = None) -> Result:
    """The ``k`` most probable distinct joint choices in descending probability, each with its head.

    ``hidden``: variables the hearing hides whatever the patch (``voice.mode`` under one note); they are closed for the
    whole search, as a closed gate is. ``pair_model``: the mixture whose weights pair the heads (for a pooled ``m``,
    which has no heads of its own)."""
    n = len(table.vars)
    h = m.heads
    signature = signature or table.key
    live = table.live if not hidden else (lambda i, c: i not in hidden and table.live(i, c))
    # tail[d][h]: the product over variables d.. of the bound that needs no gate (ungated variables only).
    gated = [v.gate is not None or i in hidden for i, v in enumerate(table.vars)]
    tail = np.ones((n + 1, h))
    for i in range(n - 1, -1, -1):
        tail[i] = tail[i + 1] * (1.0 if gated[i] else m.ub[i])
    gated_idx = [i for i in range(n) if gated[i] and i not in hidden]

    def bound(d: int, choice: tuple[int, ...], w: np.ndarray) -> float:
        u = w * tail[d]
        for i in gated_idx:
            if i >= d and _gate_open_for_sure(table, i, choice, d):
                u = u * m.ub[i]
        return float(u.sum())

    heap: list = []
    w0 = m.pi.astype(np.float64)
    heapq.heappush(heap, (-bound(0, (), w0), (), 0))
    store = {0: w0}
    serial = 1
    seen: set = set()
    found: list[Start] = []
    at: list[int] = []
    expanded = 0
    while heap and len(found) < k and expanded < max_nodes:
        neg, choice, ident = heapq.heappop(heap)
        w = store.pop(ident)
        expanded += 1
        d = len(choice)
        if d == n:
            sig = signature(choice)
            if sig in seen:
                continue
            seen.add(sig)
            found.append(Start(choice, -neg, -1, w))
            at.append(expanded)
            continue
        if not live(d, choice):
            child = choice + (DEAD,)
            heapq.heappush(heap, (-bound(d + 1, child, w), child, serial))
            store[serial] = w
            serial += 1
            continue
        for o in range(table.vars[d].options):
            wc = w * m.p[d][o]
            child = choice + (o,)
            heapq.heappush(heap, (-bound(d + 1, child, wc), child, serial))
            store[serial] = wc
            serial += 1
    if pair_model is not None:
        for s in found:
            s.weights = weights_at(table, pair_model, s.choice)
    pair(found, pairing)
    return Result(found, expanded, len(found) < k and bool(heap), at)


def _gate_open_for_sure(table: Table, i: int, choice: tuple[int, ...], d: int) -> bool:
    """Is gated variable ``i`` certainly live given the first ``d`` decided variables? (Else its bound factor is 1.)"""
    g = table.vars[i].gate
    if g[0] == "flag":
        return g[1] < d and choice[g[1]] == 1
    return any(j < d and choice[j] == 1 for j in g[1])


def pair(starts: list[Start], pairing: str = "agree") -> None:
    """Give each start its head in place (module docstring, "The row")."""
    used: set[int] = set()
    for s in starts:
        order = sorted(range(len(s.weights)), key=lambda j: (-s.weights[j], j))
        if pairing == "distinct":
            order = [j for j in order if j not in used] or order
        s.head = order[0]
        used.add(s.head)


def decode(table: Table, m: Model, distinct: int, signature=None, hidden: frozenset[int] = frozenset(), max_nodes: int = 200_000) -> list[Start]:
    """**The plan's decode, measured and not recommended** (docs/s2b-heads.md, "What it says"): one start per head
    (K starts, every head's row exactly once) over the ``distinct`` most probable distinct joint choices
    (``distinct`` = J, 1 to K). It finds the right choice more often than ``decode_keep`` at J = K and gives it a worse
    row, because a head's row is fitted to the head's own choice.

    1. The J choices are ``top_k``'s, in descending probability.
    2. In that order each choice takes, of the heads not yet taken, the one with the largest ``w[h]`` at it (ties to
       the lower head): its *first row*.
    3. Each head left over (ascending) joins the choice at which its own ``w[h]`` is largest (ties to the more probable
       choice): the choice it finds most probable of the J.

    The starts come out as the J first rows in probability order, then the other rows by choice, each choice's by
    descending ``w[h]`` (ties to the lower head). With J = K every start is a different choice; with a smaller J the
    likelier choices keep several continuous rows, as today's agreeing heads give one choice several. If the search
    finds fewer than J choices (a tiny table, or the node cap), the rule runs on what it found."""
    found = top_k(table, m, distinct, signature=signature, pairing="distinct", hidden=hidden, max_nodes=max_nodes).starts
    k = m.heads
    taken = {s.head for s in found}
    extra: list[tuple[int, float, int]] = []  # (choice rank, -weight, head)
    for h in range(k):
        if h in taken:
            continue
        j = max(range(len(found)), key=lambda r: (found[r].weights[h], -r))
        extra.append((j, -float(found[j].weights[h]), h))
    out = list(found)
    for j, _, h in sorted(extra):
        out.append(Start(found[j].choice, found[j].probability, h, found[j].weights))
    return out


def decode_keep(table: Table, m: Model, hyp: np.ndarray, conf: np.ndarray, replace: int = 0, extra: int = 0, signature=None, hidden: frozenset[int] = frozenset(), max_nodes: int = 200_000, drop: str = "confidence", scale: np.ndarray | None = None) -> list[Start]:
    """**The decode lane JNT builds** (docs/s2b-heads.md, "The decode lane JNT builds"). It keeps the heads' own
    starts: each head's own choice with its own row, as today's decode gives them, in the confidence head's order; then
    joint choices that no head chose.

    A *repeat* is a head whose own choice (its signature) an earlier head in confidence order already has. The
    ``replace`` lowest-ranked repeats are dropped (fewer when there are fewer), and that many plus ``extra`` new choices
    are appended: the most probable joint choices whose signature no head's own choice has, in descending probability,
    each with the row of the head most responsible for it (the largest ``w[h]``; ties to the lower head). So
    ``replace=0, extra=0`` is today's decode, the starts number ``K + extra``, and no head's own choice is ever lost."""
    signature = signature or table.key
    k = hyp.shape[0]
    order = sorted(range(k), key=lambda h: (-float(conf[h]), h))
    own = {h: tuple(DEAD if i in hidden else c for i, c in enumerate(head_choice(table, hyp[h]))) for h in range(k)}
    seen: set = set()
    repeats = []
    for h in order:
        sig = signature(own[h])
        if sig in seen:
            repeats.append(h)
        seen.add(sig)
    if drop == "near" and replace > 0:
        # The measurement's other rule: drop, one at a time, the head whose row is nearest another kept head's with the
        # same choice (the mean absolute difference over the value entries in units of ``scale``; ties to the lower
        # confidence). It keeps the rows of one choice spread out.
        dropped: set[int] = set()
        vals = [i for i in range(table.width) if all(not (v.start <= i < v.end) for v in table.vars)]
        rank = {h: r for r, h in enumerate(order)}
        for _ in range(min(replace, len(repeats))):
            best = None
            for h in order:
                if h in dropped:
                    continue
                mates = [g for g in order if g != h and g not in dropped and signature(own[g]) == signature(own[h])]
                if not mates:
                    continue
                dist = min(float(np.mean(np.abs(hyp[h, vals] - hyp[g, vals]) / scale[vals])) for g in mates)
                if best is None or (dist, -rank[h]) < (best[0], -rank[best[1]]):
                    best = (dist, h)
            dropped.add(best[1])
    else:
        dropped = set(repeats[max(0, len(repeats) - replace) :]) if replace > 0 else set()
    starts = []
    for h in order:
        if h not in dropped:
            w = weights_at(table, m, own[h])
            starts.append(Start(own[h], float(w.sum()), h, w))
    want = len(dropped) + extra
    if want > 0:
        # Enough of the most probable choices to hold ``want`` that no head has.
        taken = set(seen)
        found = top_k(table, m, want + len(taken), signature=signature, hidden=hidden, max_nodes=max_nodes).starts
        new = [s for s in found if signature(s.choice) not in taken][:want]
        pair(new, "agree")
        starts.extend(new)
    return starts


def row_of(table: Table, hyp: np.ndarray, start: Start, margin: float = 8.0) -> np.ndarray:
    """The row a start decodes from: the paired head's row with the discrete logits overwritten so that today's
    ``decode`` reads the choice (``+margin`` for the chosen item or an on flag, ``-margin`` elsewhere). A dead group
    keeps the head's logits: decoding resets it whatever they say."""
    row = np.array(hyp[start.head], dtype=np.float32, copy=True)
    for v, c in zip(table.vars, start.choice):
        if v.kind == GROUP:
            if c != DEAD:
                row[v.start : v.end] = -margin
                row[v.start + c] = margin
        else:
            row[v.start] = margin if c == 1 else -margin
    return row
