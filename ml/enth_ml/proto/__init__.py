"""Lane MHP (S2b wave 1): the model-head prototype on layout-1 data (docs/s2b-heads.md, docs/phase-s2b.md).

A prototype that never ships and that nothing else in ``ml/`` imports. It holds

* ``units``, ``joint``: the structure-first joint decode as a reference implementation (plain loops over ``float``
  lists, so lane JNT can port it to ``propose/joint.rs`` and compare number for number);
* ``outputs``, ``measure``: v0-b's outputs on the dev set, and the decode measured on them without training;
* ``heads``: the T1 arms' model, loss and metric classes (binned and interval-class ``semi`` heads, a field-averaged
  loss, the heads' similarity on discrete choices and the oracle gap), named by a config through lane MLW's seam;
* ``t1-*.toml`` and ``arms``: the five arms' configs, and ``train compare``'s verdict for each against the base arm.

**One prototype-only exception to the ML rules** (ml/README.md, "Features are computed in Rust"; phase-s2b.md rule 6):
the binned arms derive their bin targets inside the loss from the scalar label Rust wrote (``heads.bin_targets``,
``heads.interval_targets``).
Layout 2's bins are written by Rust's ``encode``; nothing here is a precedent for computing a label in Python.
Everything else in this package is a metric on model outputs.
"""
