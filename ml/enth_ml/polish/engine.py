"""The only door to the real engine: the ``enth`` CLI, as a subprocess. Every render is counted.

The polish edits no Rust and links nothing: it writes patch files, calls ``enth render``, ``enth compare``,
``enth match`` and ``enth create``, and reads their JSON and WAV output. ``ENTH_BIN`` names the binary (a release
build of ``enth-cli``).

**What counts as a render.** One ``render`` or ``compare`` call renders one patch once (``compare`` against a WAV
renders the candidate; the target is the file). ``match`` and ``create`` report their own count. ``Engine.renders``
is the sum, so an arm's cost in renders is read off the object that ran it.
"""

from __future__ import annotations

import json
import os
import pathlib
import struct
import subprocess
import tempfile
import time

import numpy as np


class EngineError(RuntimeError):
    """``enth`` exited with an error; the message carries its ``enth.error/1`` object."""


def read_wav(path: str | os.PathLike) -> tuple[np.ndarray, int]:
    """A WAV as ``float64`` ``[channels, frames]`` and its sample rate (PCM 16/24/32 or 32-bit float)."""
    data = pathlib.Path(path).read_bytes()
    if data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError(f"{path}: not a RIFF WAVE file")
    pos, fmt, body = 12, None, None
    while pos + 8 <= len(data):
        tag, size = data[pos : pos + 4], struct.unpack("<I", data[pos + 4 : pos + 8])[0]
        chunk = data[pos + 8 : pos + 8 + size]
        if tag == b"fmt ":
            fmt = chunk
        elif tag == b"data":
            body = chunk
        pos += 8 + size + (size & 1)
    if fmt is None or body is None:
        raise ValueError(f"{path}: no fmt or data chunk")
    code, channels, rate, _, _, bits = struct.unpack("<HHIIHH", fmt[:16])
    if code == 0xFFFE:
        code = struct.unpack("<H", fmt[24:26])[0]
    if code == 3 and bits == 32:
        x = np.frombuffer(body, dtype="<f4").astype(np.float64)
    elif code == 1 and bits == 16:
        x = np.frombuffer(body, dtype="<i2").astype(np.float64) / 32768.0
    elif code == 1 and bits == 24:
        raw = np.frombuffer(body, dtype=np.uint8).reshape(-1, 3).astype(np.int32)
        v = raw[:, 0] | (raw[:, 1] << 8) | (raw[:, 2] << 16)
        x = np.where(v >= 1 << 23, v - (1 << 24), v).astype(np.float64) / float(1 << 23)
    elif code == 1 and bits == 32:
        x = np.frombuffer(body, dtype="<i4").astype(np.float64) / float(1 << 31)
    else:
        raise ValueError(f"{path}: unsupported WAV format (code {code}, {bits} bits)")
    return x.reshape(-1, channels).T.copy(), rate


def write_wav_f32(path: str | os.PathLike, mono: np.ndarray, rate: int) -> None:
    """A mono 32-bit float WAV (a target clip cut from a longer file)."""
    body = np.asarray(mono, dtype="<f4").tobytes()
    fmt = struct.pack("<HHIIHH", 3, 1, rate, rate * 4, 4, 32)
    riff = b"WAVE" + b"fmt " + struct.pack("<I", len(fmt)) + fmt + b"data" + struct.pack("<I", len(body)) + body
    pathlib.Path(path).write_bytes(b"RIFF" + struct.pack("<I", len(riff)) + riff)


class Engine:
    """``enth`` as a subprocess, with a scratch directory and a render counter."""

    def __init__(self, binary: str | None = None, workdir: str | None = None, workers: int | None = None) -> None:
        self.binary = binary or os.environ.get("ENTH_BIN", "enth")
        self._tmp = None
        if workdir is None:
            self._tmp = tempfile.TemporaryDirectory(prefix="enth-polish-")
            workdir = self._tmp.name
        self.dir = pathlib.Path(workdir)
        self.dir.mkdir(parents=True, exist_ok=True)
        self.workers = workers
        self.renders = 0
        self.calls = 0
        self.seconds = 0.0
        self._n = 0

    def run(self, *args: str, stdin: str | None = None, ok: tuple[int, ...] = (0,)) -> dict:
        """Run ``enth`` and return its JSON object; an exit status outside ``ok`` raises with the error object."""
        start = time.perf_counter()
        done = subprocess.run([self.binary, *args], input=stdin, capture_output=True, text=True, check=False)
        self.seconds += time.perf_counter() - start
        self.calls += 1
        if done.returncode not in ok:
            raise EngineError(f"enth {' '.join(args[:3])} … exit {done.returncode}: {(done.stdout or done.stderr).strip()[:600]}")
        return json.loads(done.stdout)

    def _path(self, stem: str, suffix: str) -> pathlib.Path:
        self._n += 1
        return self.dir / f"{stem}-{self._n:06d}{suffix}"

    def write_patch(self, patch: dict, stem: str = "p") -> pathlib.Path:
        path = self._path(stem, ".patch.json")
        path.write_text(json.dumps(patch), encoding="utf-8")
        return path

    def render(self, patch: dict, perf: dict, keep: bool = False) -> tuple[np.ndarray, int]:
        """Render ``patch`` through ``perf`` (an ``enth.perf/1`` object); ``[2, frames]`` and the sample rate."""
        p = self.write_patch(patch)
        wav = p.with_suffix("").with_suffix(".wav")
        self.run("render", str(p), "--perf", json.dumps(perf), "--out", str(wav))
        self.renders += 1
        audio, rate = read_wav(wav)
        if not keep:
            wav.unlink(missing_ok=True)
            p.unlink(missing_ok=True)
        return audio, rate

    def compare(self, patch: dict, target_wav: str | os.PathLike, perf: dict) -> float:
        """The real objective for one candidate: ``enth compare``'s ``logmel-l1/1`` distance to a WAV (one render)."""
        p = self.write_patch(patch)
        out = self.run("compare", str(p), "--target", str(target_wav), "--perf", json.dumps(perf))
        self.renders += 1
        p.unlink(missing_ok=True)
        return float(out["distance"])

    def score(self, patch: dict, target_patch: dict, phrase: str = "held") -> dict:
        """``sound/1`` and ``structure/1`` of a patch against a target patch through a phrase (not counted)."""
        p, t = self.write_patch(patch), self.write_patch(target_patch, "t")
        # Exit 1 is "scored, and under the pass mark": still a score.
        out = self.run("compare", str(p), "--target", str(t), "--phrase", phrase, ok=(0, 1))
        p.unlink(missing_ok=True)
        t.unlink(missing_ok=True)
        return out

    def match(
        self,
        start: dict,
        target_wav: str | os.PathLike,
        perf: dict,
        free: list[str],
        budget: int,
        seed: int = 1,
        max_seconds: float | None = None,
    ) -> tuple[dict, dict]:
        """CMA-ES on the freed parameters (``enth match``); the best patch and the ``enth.match/1`` record."""
        s = self.write_patch(start, "start")
        out_path = self._path("matched", ".patch.json")
        args = ["match", "--target", str(target_wav), "--start", str(s), "--perf", json.dumps(perf)]
        args += ["--free", ",".join(free), "--budget", str(budget), "--seed", str(seed), "--out", str(out_path)]
        if self.workers:
            args += ["--workers", str(self.workers)]
        if max_seconds is not None:
            args += ["--max-seconds", f"{max_seconds:.3f}"]
        start_t = time.perf_counter()
        record = self.run(*args)
        record["wall_s"] = time.perf_counter() - start_t
        self.renders += int(record.get("renders", 0))
        best = json.loads(out_path.read_text(encoding="utf-8")) if out_path.exists() else start
        return best, record

    def create(self, target_wav: str | os.PathLike, budget: int, seed: int = 1, extra: list[str] | None = None) -> dict:
        """``enth create`` on a WAV; the whole ``enth.create/1`` record (its ``renders`` are counted)."""
        record_path = self._path("create", ".json")
        args = ["create", "--target", str(target_wav), "--budget", str(budget), "--seed", str(seed)]
        args += ["--seconds", "300", "--record", str(record_path)]
        if self.workers:
            args += ["--workers", str(self.workers)]
        self.run(*(args + (extra or [])))
        record = json.loads(record_path.read_text(encoding="utf-8"))
        self.renders += int(record.get("renders", 0))
        return record
