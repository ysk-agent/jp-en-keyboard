# Personal IME — Loosely Coupled Design Draft (2026-11-30)

Status: requirements being fixed by Yosuke in conversation; no code written yet.
This draft consolidates every decision made on 2026-11-30. It supersedes the
Google-Suggest-centred framing of `mvp_plan_draft.md` (2026-11-06).

## Motivation

- Google Japanese Input produces clearly wrong conversions at an increasing
  rate, to the point of being unusable for real work. The problem is not a
  mismatch with personal vocabulary: objectively wrong homophone choices are
  made even where a short look at the surrounding context decides the answer
  (e.g. context demands 得意, the IME produces 特異).
- The desired property is therefore **context-aware conversion**, with every
  part inspectable, version-pinned, and replaceable — the opposite of an
  opaque, silently-updated converter.

## Fixed decisions

1. **Personal IME, Rust backend shared between Mac and Android.**
   Platform frontends are thin shells; the backend logic lives in Rust.
2. **Normal conversion: Mozc, for now (provisional).**
   Mozc generates candidates and handles ordinary conversion locally.
   Its own learning is not relied on: candidate generation is kept as close
   to stateless/fixed as possible, so ranking changes come only from the
   decision layer and our own transparent learning layer.
3. **Contextual choice: Gemini Decision 1** (`gemini-decision-1`,
   Gemini Decisions API, announced 2026-11-11).
   - The decision model never generates text. Candidate sentences are built
     mechanically; the model only answers `choice` questions and returns a
     probability for every option.
   - Precedent: in the Jev homophone experiment (1,804 questions), a decision
     model picked the correct spelling 94.2% of the time, vs 79.3% for
     surrounding n-grams and 40.6% for the most frequent spelling. Passing
     the whole sentence beat a ±5-character window 94.2% vs 85.9%.
   - Free Tier (as listed on the rate-limit page): 200 RPM / 50,000 TPM /
     10,000 RPD. Paid: $0.10 per 1M input tokens, output free; shared input
     is billed once per request regardless of question count (up to 1,000
     questions per request).
   - Free Tier data may be used by Google for product improvement, so the
     free tier is for the bench (synthetic/public sentences); real work text
     belongs on the paid tier.
4. **Trigger: idle, not a conversion key.**
   Conversion fires when input has stopped for ~1 second (default), and the
   idle threshold is a user setting (target range ~300 ms–3 s).
   - The result applies only if the composition snapshot version is
     unchanged when the response returns; otherwise it is discarded and
     re-decided at the next idle point.
   - Idle conversion changes the displayed composition of the current
     segment only; it is not a commit. Displayed conversions never change
     silently afterwards. Committed/converted segments become the left
     context for the next segment.
   - Segments with no ambiguity under the local converter do not call the
     decision API at all.
5. **Japanese input on Android: flick only.**
   No romaji-QWERTY Japanese surface on Android. Mac enters romaji from a
   physical keyboard; both converge at the kana composition layer, which is
   where the shared core starts.
6. **Loosely coupled architecture (explicit goal).**
   See below.

## Loosely coupled architecture

Each component talks to the next through a narrow, data-only contract.
No component knows another component's internals.

| Component | Contract | Current choice | Replaceable with |
|---|---|---|---|
| Frontend (Mac / Android) | key/flick events in; `set_composition` / `commit` out; supplies surrounding text (left context) | Swift + InputMethodKit / Kotlin + InputMethodService | per-platform, independent |
| Core state machine (Rust) | owns composition text + version, idle timer, segment lifecycle; orchestrates converter and decider asynchronously | Rust crate, C ABI (FFI) to frontends | — |
| Converter | kana composition + left context → ranked candidate sentences (plain strings + local scores) | Mozc (external call for the bench; dictionary imported into a Rust converter for the product form) | azooKey-style converter, own Viterbi converter |
| Decider | shared input text (romaji/kana original + left context + candidate sentences) → `choice` probabilities per question | Gemini Decision 1 via Decisions API (v1beta) | Jev, a local decision model, or local ranking (fallback) |
| Learning store | append-only log of chosen/rejected candidates; user dictionary | own file format, inspectable and reversible | — |

Coupling rules:

- The decider receives plain candidate strings only — never Mozc-internal
  structures. The converter never knows when or why it was called.
- The frontend never contains conversion logic; the core never contains
  platform UI logic.
- Every external call is behind an adapter with a timeout. Failure of the
  decider (offline, quota exhausted, error) degrades silently to the
  converter's local ranking; input must never block on the network.
- Components are version-pinned independently. A dictionary or model update
  is an explicit, recorded change, never a silent drift.
- Each component is testable in isolation from recorded fixtures: the bench
  feeds the same sentence set to each converter/decider combination and
  compares sentence-level top-1 accuracy.

## Bench plan (first work)

Sentence-level test set (not isolated kana strings), each item carrying its
full context. Arms compared on the same set:

1. Mozc alone (top-1).
2. Mozc + wider co-occurrence / n-gram rescoring.
3. Mozc candidates + Gemini Decision 1 `choice` (batched: all ambiguous
   spots in a sentence go in one request; bench questions batched likewise).

Metrics: sentence-level top-1 accuracy, candidate-inclusion rate of the
converter, accuracy split by decision probability (to set the
auto-apply threshold, cf. Jev: ≥0.9 probability covered ~80% of questions
at 98.6% accuracy), latency per idle trigger, requests per day estimate.

## Open points

- Starting order (bench-first on Mac was recommended; Yosuke has been
  refining requirements instead of choosing — still open).
- Whether the product-form converter imports the Mozc dictionary into Rust
  or embeds Mozc via FFI — decided by the bench's candidate-inclusion rate.
- Local decision model as a future decider replacement (privacy/offline)
  — the loose coupling exists partly to keep this swap cheap.
