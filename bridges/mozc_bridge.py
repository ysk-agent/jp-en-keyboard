#!/usr/bin/env python3
"""Mozc bridge for ime-adapters (loosely coupled converter process).

Protocol: JSON Lines on stdin/stdout.
  in : {"kana": "...", "n_best": 5}
  out: {"candidates": ["...", "..."]}

Uses mozcpy (a Mozc-dictionary converter). Run inside a venv with
mozcpy installed:
  uv venv && uv pip install mozcpy
  .venv/bin/python bridges/mozc_bridge.py

Candidate generation is two-level, because whole-sentence n-best alone
misses homophone variants (its slots get consumed by other segments'
variations, e.g. とくいにしてんがある -> 得意に視点/支店, never 特異):
  1. whole-sentence n-best conversions;
  2. per-segment variants: segment with wakati, convert each segment on
     its own (single-segment conversion surfaces its homophones), and
     substitute one segment at a time into the base conversion.
"""
import json
import sys

import mozcpy

_CONVERTER = mozcpy.Converter()
_MAX_CANDIDATES = 8
_MAX_SEGMENT_ALTS = 3


def _as_list(value):
    if isinstance(value, str):
        return [value]
    return list(value)


def candidates(kana: str, n_best: int) -> list[str]:
    out: list[str] = []

    def add(cand: str) -> None:
        if cand and cand not in out and len(out) < _MAX_CANDIDATES:
            out.append(cand)

    for cand in _as_list(_CONVERTER.convert(kana, n_best=n_best)):
        add(cand)

    seg_kana = _CONVERTER.wakati(kana).split(" ")
    seg_conv = _as_list(_CONVERTER.convert_wakati(kana))
    # convert_wakati returns one string with spaces, or a list; normalise.
    if len(seg_conv) == 1:
        seg_conv = seg_conv[0].split(" ")
    if len(seg_kana) == len(seg_conv):
        for idx, reading in enumerate(seg_kana):
            if len(reading) < 2:
                continue
            alts = _as_list(_CONVERTER.convert(reading, n_best=5))
            for alt in alts[1 : _MAX_SEGMENT_ALTS + 1]:
                variant = "".join(
                    alt if j == idx else seg_conv[j] for j in range(len(seg_conv))
                )
                add(variant)
    return out


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
            out = {"candidates": candidates(req["kana"], int(req.get("n_best", 5)))}
        except Exception as exc:  # keep the bridge alive; report per-request
            out = {"error": str(exc)}
        sys.stdout.write(json.dumps(out, ensure_ascii=False) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
