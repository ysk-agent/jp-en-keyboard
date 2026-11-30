# Bench v1 results (2026-11-30)

Test set: `bench/cases.jsonl`, 38 sentence-level cases across 19
homophone pairs, each case scored on the target spelling (exact
sentence match is also reported). Converter is the mozcpy bridge
(n_best=8 after the improvement below). Decision arm calls Gemini
Decision 1 once per ambiguous case with all candidates as options.

| metric | Mozc top-1 (A) | + Decision (B) | B with 0.9 fallback (B9) |
|---|---|---|---|
| exact sentence accuracy | 50.0% | 84.2% | - |
| target spelling accuracy | 63.2% | 97.4% | 92.1% |

Candidate inclusion (the Decision arm's ceiling): exact 86.8%,
target 97.4%. B's target accuracy equals the inclusion ceiling:
Decision picked the target-correct candidate in every case where one
was offered. By winning probability: >=0.9 was 26/26 correct,
0.7-0.9 was 3/3, <0.7 was 1/2 (the one miss is the inclusion failure
below, which no chooser could win).

Findings:

- The 0.9-confidence fallback to Mozc top-1 (B9) is worse than always
  trusting Decision (92.1% vs 97.4%). In ambiguous cases Mozc's top-1
  is usually the wrong homophone, so a probability-only fallback
  reintroduces the error. The core's confidence threshold needs a
  different role (e.g. flagging for user confirmation), not a fallback.
- The single target-inclusion failure is a mozcpy dictionary gap, not
  a generation-cap gap: for ゆうき, mozcpy ranks personal names
  (優希, 佑希) and 有機 above 勇気, which does not appear even in the
  top 10 single-word conversions. Raising segment alternatives or the
  candidate cap changed nothing. Real Mozc likely ranks 勇気 normally,
  so these inclusion numbers are a lower bound for the product
  converter.
- Raising whole-sentence n_best from 5 to 8 lifted target inclusion
  94.7% -> 97.4% and B exact accuracy 78.9% -> 84.2%. The Rust
  adapter default was changed to match.
- Mean Decision latency was about 1.1 s per case including the helper
  subprocess startup, so the API itself is a few hundred ms. With the
  1 s idle trigger, conversion appears roughly 1.5 s after typing
  stops, which is acceptable for the idle-trigger design.

Limits: n=38 synthetic cases written by the author; mozcpy is not
real Mozc; no n-gram rescoring arm yet. Next: expand the set toward
100+ cases with messier real-world sentences, and test against real
Mozc when a shell exists.

# Bench v2 results (2026-11-30, expanded set)

Test set expanded to 122 cases (about 60 homophone pairs, including
business-flavoured sentences). The Decision gate now mirrors the
product: the decider runs whenever the converter offers more than one
candidate. The earlier gate (decide only when the rival spelling was
present) had misclassified cases like はやくねた, where Mozc's top-1
was 早くネタ and no 練 variant existed to trigger the gate.

| metric | Mozc top-1 (A) | + Decision (B) | B with 0.9 fallback (B9) |
|---|---|---|---|
| exact sentence accuracy | 51.6% | 84.4% | - |
| target spelling accuracy | 59.0% | 94.3% | 83.6% |

Candidate inclusion: exact 88.5%, target 95.1%. B lost only one
winnable case, so Decision is again effectively at its ceiling. By
winning probability: >=0.9 was 81/83 (97.6%), 0.7-0.9 was 25/26
(96.2%), <0.7 was 9/13 (69.2%). Even the <0.7 band beats Mozc top-1
on the same cases, and B9 (fallback below 0.9) remains far worse
than B, confirming the v1 finding at larger n.

The 6 target-inclusion failures are all mozcpy dictionary gaps of
the same kind as ゆうき/勇気: 大賞, 農機, 診る, 鳴く, 芽 were never
generated as candidates. Two of them show the calibration caveat:
when the correct option is absent, Decision can still be confident
(0.93 and 0.96 for the wrong pick), so probabilities are only
meaningful conditional on inclusion. The one genuine Decision loss
was くもがすをつくった, where mozcpy's segmentation produced
雲ガス-style candidates and Decision picked one at 0.56.

Mean Decision latency stayed about 1.05 s including helper startup.
