"""The proposal network (lane TR; pre-declared empty by lane S0s, R3).

A small 2D CNN of about 1 to 4 M parameters, K = 8 winner-takes-all hypothesis head sets and a confidence head
(docs/r3.md, "The model: propose v0"), built only from the op set of ``enth-solver::propose`` (lane ONX) so that every
layer runs on our own scalar kernels. The model contract is frozen at F3s by a judge before any long training run.

* ``layout``: ``Layout``, read from the shard manifest's block: layout 1's pinned offsets, groups and LFO swap, or a
  later layout's as its block spells them out (standard library only; lane MLW, S2b);
* ``net``: ``ProposeV0`` and ``ModelConfig`` (torch), the parameter and FLOP counts, and the op-set audit;
* ``fold``: BatchNorm folded into the convolutions, for export.

``net`` and ``fold`` need torch (``uv sync --group train``); importing this package does not.
"""
