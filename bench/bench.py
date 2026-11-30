#!/usr/bin/env python3
"""Conversion bench v1: Mozc alone vs Mozc + Gemini Decision 1.

Cases are sentence-level (bench/cases.jsonl): kana input, the correct
sentence, and the target homophone spelling plus its rival. Scoring is
two-level because exact sentence match punishes unrelated okurigana or
variant differences:
  - exact: chosen sentence == correct sentence
  - target: chosen sentence contains target and not rival

Arms:
  A  mozc        top-1 of the bridge candidate list
  B  decision    Gemini Decision 1 chooses among all candidates
  B9 decision@.9 like B, but falls back to A when max probability < 0.9

The Decision arm calls the custom.gemini-api connector helper as a
subprocess, so the API key never enters this process.

Run:
  bench/.venv/bin/python bench/bench.py
Writes bench/results.json and prints a summary.
"""
import importlib.util
import json
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
DECISIONS = Path.home() / "workspace/custom-connectors/custom.gemini-api/bin/decisions.py"
INSTRUCTIONS = "次の文のうち、文脈に合った正しい漢字表記の文はどれですか。"

spec = importlib.util.spec_from_file_location("mozc_bridge", ROOT / "bridges/mozc_bridge.py")
bridge = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge)


def target_ok(sentence: str, case: dict) -> bool:
    if case["target"] not in sentence:
        return False
    # Check the rival outside the target itself, so pairs where the
    # rival is a substring of the target (風 vs 風邪) score correctly.
    rest = sentence.replace(case["target"], "")
    return case["rival"] not in rest


def decide(kana: str, cands: list[str]) -> tuple[int, list[float], float]:
    body = {
        "model": "gemini-decision-1",
        "input": kana,
        "questions": {
            "conversion": {
                "type": "choice",
                "instructions": INSTRUCTIONS,
                "criteria": {f"o{i + 1}": c for i, c in enumerate(cands)},
            }
        },
    }
    req = HERE / "_req.json"
    req.write_text(json.dumps(body, ensure_ascii=False), encoding="utf-8")
    t0 = time.monotonic()
    proc = subprocess.run(
        [sys.executable, str(DECISIONS), str(req)],
        capture_output=True, text=True, timeout=120,
    )
    latency = time.monotonic() - t0
    if proc.returncode != 0:
        raise RuntimeError(f"decisions helper failed: {proc.stderr[-500:]}")
    out = json.loads(proc.stdout)
    if out["status"] != 200:
        raise RuntimeError(f"decisions status {out['status']}: {out['body']}")
    ans = out["body"]["answers"]["conversion"]
    probs = [float(ans["probabilities"].get(f"o{i + 1}", 0.0)) for i in range(len(cands))]
    index = max(range(len(cands)), key=lambda i: probs[i])
    return index, probs, latency


def main() -> int:
    cases = [json.loads(l) for l in (HERE / "cases.jsonl").read_text(encoding="utf-8").splitlines() if l.strip()]
    rows = []
    for n, case in enumerate(cases, 1):
        cands = bridge.candidates(case["kana"], 8)
        row = {"kana": case["kana"], "correct": case["correct"], "candidates": cands}
        row["included_exact"] = case["correct"] in cands
        row["included_target"] = any(target_ok(c, case) for c in cands)
        row["a"] = cands[0] if cands else ""
        # Mirror the product: the decider runs whenever the converter
        # offers more than one candidate (local ambiguity), regardless
        # of which spellings happen to be present.
        ambiguous = len(cands) >= 2
        if ambiguous:
            idx, probs, latency = decide(case["kana"], cands)
            row["b"] = cands[idx]
            row["b_prob"] = probs[idx]
            row["b_latency_s"] = round(latency, 2)
            row["b9"] = cands[idx] if probs[idx] >= 0.9 else row["a"]
        else:
            row["b"] = row["a"]
            row["b_prob"] = None
            row["b9"] = row["a"]
        rows.append(row)
        print(f"[{n}/{len(cases)}] {case['kana'][:20]} A={'OK' if target_ok(row['a'], case) else 'NG'} "
              f"B={'OK' if target_ok(row['b'], case) else 'NG'} p={row['b_prob']}", flush=True)

    def acc(arm: str, key) -> float:
        return sum(1 for r, c in zip(rows, cases) if key(r[arm], c)) / len(cases)

    decided = [r for r in rows if r["b_prob"] is not None]
    buckets = {}
    for lo, hi in [(0.9, 1.01), (0.7, 0.9), (0.0, 0.7)]:
        sel = [r for r in decided if lo <= r["b_prob"] < hi]
        if sel:
            ok = sum(1 for r in sel if target_ok(r["b"], next(c for c in cases if c["kana"] == r["kana"])))
            buckets[f"{lo}-{hi}"] = {"n": len(sel), "target_acc": ok / len(sel)}
    summary = {
        "n": len(cases),
        "inclusion_exact": sum(r["included_exact"] for r in rows) / len(rows),
        "inclusion_target": sum(r["included_target"] for r in rows) / len(rows),
        "A_exact": acc("a", lambda s, c: s == c["correct"]),
        "A_target": acc("a", target_ok),
        "B_exact": acc("b", lambda s, c: s == c["correct"]),
        "B_target": acc("b", target_ok),
        "B9_target": acc("b9", target_ok),
        "decided": len(decided),
        "prob_buckets_target_acc": buckets,
        "mean_decision_latency_s": (sum(r["b_latency_s"] for r in decided) / len(decided)) if decided else None,
    }
    (HERE / "results.json").write_text(
        json.dumps({"summary": summary, "rows": rows}, ensure_ascii=False, indent=1), encoding="utf-8")
    print(json.dumps(summary, ensure_ascii=False, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
