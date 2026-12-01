# UX Issues Report — Personal IME (investigation, 2026-12-01)

Scope: UX problems of the personal Japanese IME as currently designed and
implemented (v0.0.1). Sources: `plans/loose_ime_spec_draft.md`,
`plans/shared_components_design.md`, `crates/ime-core/src/lib.rs`,
`crates/ime-ffi/src/lib.rs`, `macos/Sources/PersonalIME/*.swift`,
`bench/RESULTS.md`. No code was changed for this report.

Each issue is tagged:

- **[confirmed]** — read directly from the code/spec cited.
- **[risk]** — design risk or unexamined area; not yet observable in code.

Priority is judged for the actual target user: one expert, a finance
professional who types Japanese all day and whose core complaint is
objectively wrong conversions. Pain = frequency × cost of recovery.

---

## P0 — Blocks daily use

### 1. After a decision is applied, further typing is invisible — and Commit silently drops it

- **Problem.** Once the idle trigger applies a conversion,
  `Engine.display` stays set. `push_kana` / `push_romaji_key` append to
  the kana buffer but never clear `display`, and `Engine::display()`
  returns the stale converted text. The shell therefore keeps rendering
  the old conversion while new keystrokes accumulate invisibly. Worse,
  `commit()` commits `display()` and then clears the kana buffer: any
  kana typed after the decision is **silently discarded**.
- **Why it hurts.** This is data loss plus a frozen-looking input field
  in the most common writing pattern there is: pause, glance, keep
  typing. The user types a continuation, sees nothing happen, presses
  Enter — and the continuation is gone.
- **Origin.** `crates/ime-core/src/lib.rs`: `push_kana`,
  `push_romaji_key`, `flush_romaji` do not invalidate `display`;
  `backspace` does (`self.display = None`), which shows the omission is
  an inconsistency, not a policy. **[confirmed]**
- **Mitigation.** Any composition mutation must invalidate or extend
  the display (the natural semantics: new input appends raw kana after
  the converted display, i.e. the display becomes a converted prefix +
  live kana tail). Needs a core-level decision on what the composition
  *is* after a decision — one string, or prefix + tail — because the
  converter contract currently assumes one flat kana string.

### 2. Space and Return are swallowed as "commit"; Space never converts, Return never acts

- **Problem.** The Mac shell maps keyCodes 36/76/49 (Return, Enter,
  Space) to flush + commit and returns `true` (key consumed)
  unconditionally — there is no check for an empty composition.
  Consequences: (a) with an empty composition, Space inserts nothing
  and Return produces no newline and triggers no app action; whether
  the key is dead forever or only once depends on whether the app keeps
  routing keys to the controller, which varies by app. (b) Space is
  the conversion key in every mainstream Japanese IME; here the first
  Space **commits whatever is currently displayed** — raw kana if the
  idle trigger has not fired yet. (c) In chat apps (Enter = send),
  terminals (Return = execute), and forms (Return = submit), Enter can
  never both finish a composition and perform the app's action.
- **Why it hurts.** A fast typist's muscle memory (type → Space →
  Space → Enter) produces committed hiragana and dead Enter keys. In a
  terminal, commands cannot be executed while this IME is active.
- **Origin.** `macos/Sources/PersonalIME/PersonalImeController.swift`,
  `handle(_:client:)`: the 36/76/49 branch runs before any
  composition-state check and always returns `true`. **[confirmed]**
- **Mitigation / open question.** Minimum: pass Space/Return through
  untouched when the composition is empty. Bigger question for the
  user: should Space adopt the conventional role (first press =
  convert/show candidates, Enter = confirm) *alongside* the idle
  trigger, or is the design committed to "no conversion key at all"?
  The spec fixes the idle trigger but never discusses what Space and
  Return mean; the shell filled the gap with the most destructive
  option.

### 3. Decider failure means *no conversion at all*, plus a blocking retry loop — not silent degradation

- **Problem.** The spec promises: decider failure "degrades silently to
  the converter's local ranking". The code does the opposite. In
  `Engine::on_idle`, when there are 2+ candidates, a decider error
  propagates via `?` before any display is set — the composition stays
  raw kana, not even Mozc's top-1 is applied. And because
  `decided_version` is never set on the error path, `idle_ready()`
  stays true, so the ime-ffi worker loop (20 ms poll) immediately
  retries the same blocking HTTP call, indefinitely, for as long as
  the composition is unchanged.
- **Why it hurts.** Offline, quota-exhausted, or a slow network turns
  the IME into raw-kana-only *and* makes it worse: the worker thread
  is single-threaded, so while a decision call is in flight (up to the
  5 s timeout configured in ime-ffi), queued key ops are not processed
  and the composition display does not echo typing. In the error case
  this repeats back-to-back. The failure mode is "input freezes for
  seconds at a time, forever, exactly when the network is bad".
- **Origin.** `crates/ime-core/src/lib.rs` `on_idle` (error path sets
  no state); `crates/ime-ffi/src/lib.rs` `run_worker` (single thread,
  blocking `on_idle` inside the op loop, no backoff or per-version
  failure latch). **[confirmed]**
- **Mitigation.** Three separable fixes: (a) on decider error, apply
  the converter's top-1 as the display (the spec's promised
  degradation); (b) latch "decider failed for version N" so a version
  is retried at most once (or with backoff); (c) run the decider call
  off the op-processing path so typing echo never waits on the network
  (the version-check machinery already exists to discard late results).

### 4. A wrong conversion cannot be corrected: no candidate UI, no segment editing, no revert

- **Problem.** There is no candidate window, no candidate selection by
  Space/number keys, no segment focus or boundary resizing, and no
  "revert to kana" operation — on either platform (Mac: confirmed in
  the controller, which handles only backspace/return/enter/space/
  escape/printable ASCII; Android: the design defers the candidate
  strip to "a later addition"). The core has no segment concept at
  all: the composition is one flat kana string and conversion produces
  whole-sentence candidates. Recovery from a wrong decision is exactly
  two options: Backspace (see issue 7) or Esc (discards everything,
  issue 6).
- **Why it hurts.** The bench says the decision is wrong ~5.7% of the
  time even at the inclusion ceiling (94.3% target accuracy, n=122),
  and *confidently* wrong when the correct candidate was never
  generated (0.93/0.96 probabilities on wrong picks). For a user whose
  entire motivation is "conversions are wrong", a wrong conversion
  with no cheap correction path is the central UX failure: every error
  costs a retype of the whole composition. Long compositions make this
  worse — one wrong homophone near the start cannot be fixed without
  destroying the rest.
- **Origin.** Spec fixes the decision layer but leaves all correction
  affordances unspecified; `PersonalImeController.swift` implements
  none; core `Engine` has no segments despite the spec's "segment
  lifecycle" wording. **[confirmed]**
- **Open question.** What is the minimum correction surface the user
  will accept for v1: a candidate window on Space (conventional), a
  "cycle to next candidate" key, or segment-level revert only? This
  decision shapes the core (segments) and both shells, so it should
  not stay implicit.

---

## P1 — Hurts every day

### 5. The confidence threshold still falls back to converter top-1 — the exact behaviour the bench refuted

- **Problem.** `Engine::confidence_threshold` (default 0.5; the Mac
  shell also passes 0.5) makes `on_idle` keep the converter's top-1
  whenever the decider's confidence is below the threshold. Bench v2:
  fallback below 0.9 costs 94.3% → 83.6%, because in ambiguous cases
  Mozc's top-1 is usually the wrong homophone; even the <0.7
  probability band beats Mozc top-1 when the decider is trusted. The
  shared-components design already records the correct conclusion —
  the threshold's role must be display/confirmation, not fallback —
  but the core still implements fallback. The `Applied` outcome even
  reports `decided: true` on the fallback path, so the shell cannot
  tell the difference.
- **Origin.** `crates/ime-core/src/lib.rs` `on_idle`;
  `plans/shared_components_design.md` §5 (policy already decided, not
  yet implemented). **[confirmed]**
- **Mitigation.** Always apply the decider's pick; use the threshold
  only to mark the display as "uncertain" (see issue 12) once a
  visual state for that exists.

### 6. Esc destroys the whole composition instead of reverting the conversion

- **Problem.** Esc maps to `Op::Cancel`, and `Engine::cancel` clears
  the kana buffer entirely. In Mozc, Apple Japanese IME, and Google
  Japanese Input, the first Esc (or equivalent) reverts a converted
  display to its kana form; discarding is a second, separate step.
- **Why it hurts.** Esc is the reflex key when a conversion looks
  wrong. Here the reflex deletes the user's text — the worst possible
  pairing of intent and outcome, and it compounds issue 4 (Esc is one
  of only two recovery paths, and it is destructive).
- **Origin.** `PersonalImeController.swift` keyCode 53 → `.cancel`;
  core `cancel()` semantics. **[confirmed]**
- **Mitigation.** Two-stage Esc: if a decision is applied, revert to
  kana; if already kana, discard. (Or an explicit "revert" op distinct
  from "cancel".)

### 7. Backspace after a decision reverts the whole sentence to kana, minus one mora

- **Problem.** `Engine::backspace` pops one *kana* character and
  clears the display, so the next render is the raw kana composition.
  One Delete after 「彼は数学が得意だ」 is displayed turns the whole
  marked text back into hiragana (minus its last kana). There is no
  way to delete a single character of the converted display, and no
  per-segment deletion.
- **Why it hurts.** The visible text changes script wholesale in
  response to a one-character edit — disorienting, and it forces the
  user to wait for a full re-decision of the whole composition to get
  kanji back.
- **Origin.** Core composition is kana-only; the display is a
  rendering, so edits can only be expressed in kana units.
  **[confirmed]** This is the same root cause as issue 1: after a
  decision, the relationship between "what the user sees" and "what
  the core edits" is undefined.
- **Mitigation.** Define editing semantics on the *displayed* string
  (delete one displayed character; if the edit lands inside a decided
  span, that span reverts to its kana). Any answer here is a core
  design decision, not a shell tweak.

### 8. Left context is never reset on the Mac shell, grows unboundedly, and is sent to the cloud

- **Problem.** `Engine::commit` appends every committed segment to
  `left_context`; nothing ever trims it. The shell never calls
  `Op::SetLeftContext` (it never reads the surrounding text), and
  `deactivateServer` cancels the composition but not the context. So
  context accumulates across apps and documents for the lifetime of
  the controller, is included in every Decisions request
  (`state = left_context + kana`), and can actively mislead decisions
  after a context switch — as well as sending text typed in app A as
  payload while typing in app B.
- **Why it hurts.** Wrong-context decisions (the exact disease this
  IME exists to cure), plus a privacy smell that is trivially
  avoidable. Note the engine lifecycle makes this inconsistent rather
  than predictable: a new IMK controller means a new engine and an
  empty context.
- **Origin.** `crates/ime-core/src/lib.rs` `commit()`;
  `PersonalImeController.swift` (no surrounding-text reading, no
  `SetLeftContext` calls). **[confirmed]**
- **Mitigation.** Shell supplies real surrounding text on activation /
  selection change (what the frontend contract in the spec already
  promises); core caps context length; context resets on client
  change.

### 9. Silent quality cliff: offline, quota, and errors are invisible to the user

- **Problem.** `onDeciderError` in the Mac shell only writes to
  `NSLog`. There is no indicator anywhere — menu, marked-text style,
  or otherwise — that decisions have stopped. Combined with issue 3's
  retry loop, the user experience of "free-tier 10,000 RPD exhausted"
  or "offline" is: conversions silently revert to (or below) the
  quality level the user built this IME to escape, with no way to
  know why or when it will recover.
- **Origin.** Spec mandates silent degradation ("input must never
  block"); the shell implements silence literally, with no status
  surface at all. **[confirmed]** for the shell; the absence of any
  status UI is a design gap, not a spec requirement — the design's
  own callback sketch included a `DecisionState(pending / applied /
  failed)` event, which the implementation dropped.
- **Mitigation.** A minimal, non-modal status signal (e.g. in the
  input-menu extra or a marked-text style) for "decisions off-line /
  quota". Open question: how much status does the user want to see?

### 10. BYOK onboarding and settings do not exist; the free-tier data caveat is undisclosed at the point of use

- **Problem.** The product shape agreed in conversation is BYOK: the
  user pastes their own AI Studio API key. But the Mac shell
  hardcodes its `EngineConfig` (builtin converter, heuristic decider,
  `geminiApiKey: nil`, `idleMs: 1000`, threshold 0.5). There is no
  settings UI, no Keychain entry point, and no place where the
  free-tier caveat — on the unpaid tier Google may use submitted
  content to improve its products, which the spec itself flags — is
  shown to the user before their work text starts flowing to the API.
- **Why it hurts.** Until this exists, the decider that justifies the
  whole project cannot be enabled in the shell at all; and when it
  can, the most consequential consent in the product (sending
  everything you type, plus accumulated left context, to a cloud API
  on a data-using tier) has no surface.
- **Origin.** Shell scope for v0.0.1 was "standalone demo"; settings
  schema exists only in `shared_components_design.md` §5.
  **[confirmed]**
- **Open question.** Paid-tier key vs free-tier key is the user's
  choice, but should the IME warn once if a free-tier key is used
  with the decider on real documents?

### 11. Latency rhythm: ~1.6 s to conversion, and late changes while the user is reading

- **Problem.** Total time from last keystroke to converted display is
  idle wait (1000 ms default) + decision latency (median ≈ 0.6 s via
  the Rust client; up to the 5 s timeout on a bad network). Two
  rhythm problems follow. (a) A user who pauses to *think* mid-
  sentence gets a conversion of a fragment, with fragment-level
  context — the bench's accuracy figures are for complete sentences,
  and the design's own precedent (Jev: whole sentence 94.2% vs ±5
  chars 85.9%) says partial context decides worse. (b) On a slow
  network the display can change several seconds after the user
  stopped typing, while they are reading what they wrote — the
  "never silently changes" rule protects already-displayed text, but
  the *first* change can still arrive surprisingly late.
- **Origin.** Fixed design (idle trigger) + measured latency
  (`bench/RESULTS.md`; Rust-client re-measurement 2026-12-01).
  **[confirmed]** as numbers; the *felt* severity is **[risk]** until
  used on a real machine.
- **Mitigation / open question.** The conversation already produced a
  candidate refinement — trigger after 2–5 clause boundaries
  (particles/punctuation) rather than every segment pause. Whether
  the idle trigger should also require a minimum composition length,
  and whether a "decision pending" visual state is wanted, are open.

---

## P2 — Conventions users will expect, currently absent

### 12. No visual distinction between raw kana, decided conversion, and low-confidence decision

- **Problem.** `on_display` delivers `decided` and `confidence` to
  the shell; `EventsHandler` and `applyDisplay` ignore both and set a
  plain `NSAttributedString` with the caret at the end. Raw kana,
  a 0.99 decision, and a 0.55 decision look identical. There is also
  no "decision pending" state.
- **Why it hurts.** Discoverability of the core mechanic ("pause and
  it converts") and calibration of trust both depend on this. Apple's
  live conversion and Google's automatic conversion both keep the
  text visibly *editable-looking* (marked/segment styling); here the
  user cannot tell whether they are looking at their own kana or the
  model's choice, which feeds directly back into issues 1 and 4.
- **Origin.** `PersonalImeController.swift` `applyDisplay` /
  `EventsHandler`. **[confirmed]**

### 13. Romaji buffer wedges on uppercase letters, digits, and unlisted symbols

- **Problem.** The core romaji table is lowercase-only. An uppercase
  letter, a digit, or any character that is not a table entry, a
  prefix, or one of `-` `,` `.` makes `drain_kana` wait forever: the
  character stays at the head of the buffer and no subsequent romaji
  drains. At flush time the whole stuck buffer is pushed into the
  kana string verbatim. Typing "Mac", "API", or "2026" with the IME
  active therefore jams composition until a commit boundary.
- **Why it hurts.** A finance professional types tickers, acronyms,
  and figures constantly. English proper nouns are not an edge case
  in this user's writing; they are every paragraph.
- **Origin.** `crates/ime-core/src/lib.rs` `romaji::step` /
  `other_char`. **[confirmed]**
- **Mitigation.** Pass-through rule: a character that cannot start or
  continue any romaji syllable should be emitted immediately as
  literal input (and probably end/flush the composition), rather than
  buffered.

### 14. Missing standard conversion keys and modes

- **Problem.** No katakana conversion (F7 equivalent), no
  hiragana/katakana/hankaku mode switching, no direct-ASCII mode
  within the IME, no reconversion of already-committed text
  (select text → convert again), and no undo of a commit. The shell
  passes Cmd/Ctrl/Option chords through (good), but every printable
  ASCII character is captured as romaji, so there is no way to type
  a plain English sentence without switching input sources entirely.
- **Origin.** Shell handles only the keys listed in issue 4; the
  design documents do not mention modes or reconversion at all.
  **[confirmed]** (absence in code), **[risk]** (how much the user
  cares — he switches input sources today, so the expected baseline
  is "at least as good as Mozc/Apple here").

### 15. Whole-composition re-decision on every idle; no segment lifecycle despite the spec's language

- **Problem.** Every idle trigger re-converts the *entire* current
  composition from scratch (converter call + decision over full-
  sentence candidates). Cost and latency grow with composition
  length, earlier parts of a long composition are re-decided
  repeatedly (each time with a chance to come back different once
  they scroll out of the "already displayed" protection — protection
  applies to the display string, but the display is regenerated
  wholesale each time, so an early word can change between idle
  cycles as later context arrives; whether that is a feature —
  context improves choices — or a violation of "displayed conversions
  never change silently" is currently ambiguous in the implementation:
  `display` is replaced wholesale by each `Applied` outcome).
- **Origin.** Core has no segments; spec §4 says converted segments
  become left context, but the implementation only moves text into
  left context at explicit `commit()`. **[confirmed]**
- **Open question.** Is mid-composition re-decision of earlier words
  desired (better context) or forbidden (stability)? The spec says
  both in different sentences; the user should pick, because it
  determines whether segments must exist in the core.

---

## Android / flick — unexamined areas (shell not built yet)

### 16. The implemented Op set cannot express what the shared design promises

- **Problem.** The design's abstract ops include `ToggleDakuten`,
  `ToggleSmall`, and `MoveSegmentBoundary`, with kana-editing
  semantics in the core. The implemented UniFFI `Op` enum has only
  PushKana / PushRomaji / Backspace / FlushRomaji / Commit / Cancel /
  SetLeftContext. A flick shell therefore cannot ask the core to
  toggle dakuten on the last kana (か→が), toggle small kana, or move
  a segment boundary; it would have to fake it with Backspace +
  PushKana, which puts kana-editing semantics in the shell — exactly
  what the design forbids — and interacts badly with issue 7's
  display-editing problem.
- **Origin.** `crates/ime-ffi/src/lib.rs` `Op` vs
  `shared_components_design.md` §2. **[confirmed]** (gap between the
  two documents/implementations).

### 17. Flick-specific UX questions nobody has asked yet

- **[risk]** Cursor movement inside a composition: the core is
  append-only with backspace-at-end; flick IMEs (Google Japanese
  Input, Gboard) provide cursor keys / swipe on the space key. There
  is no cursor position in the core's composition model or in the
  display event, so mid-composition edits are impossible on both
  platforms.
- **[risk]** One-handed / reachability and the flick grid layout are
  shell-side, but the *idle trigger on a phone* interacts with flick
  typing speed: flick input is slower per character than a physical
  keyboard, so inter-key gaps during normal typing can approach the
  idle threshold — a 1000 ms default tuned on Mac may fire
  mid-word on Android. The threshold is one shared setting; whether
  it should be per-platform is unexamined.
- **[risk]** Selection and candidate strip: design defers the strip;
  on Android the strip is also where mode toggles (kana/English/
  symbols) conventionally live, so deferring it defers mode switching
  too (cf. issue 14).

---

## Summary table

| # | Issue | Tag | Priority |
|---|---|---|---|
| 1 | Typing after a decision is invisible; Commit drops it | confirmed | P0 |
| 2 | Space/Return swallowed; Space commits instead of converting | confirmed | P0 |
| 3 | Decider error → no conversion + blocking retry loop | confirmed | P0 |
| 4 | No candidate UI / segment editing / revert — errors are uncorrectable | confirmed | P0 |
| 5 | Confidence threshold falls back to top-1 (bench-refuted) | confirmed | P1 |
| 6 | Esc discards everything instead of reverting | confirmed | P1 |
| 7 | Backspace reverts whole sentence to kana −1 mora | confirmed | P1 |
| 8 | Left context never reset, unbounded, sent to cloud | confirmed | P1 |
| 9 | Silent quality cliff (offline/quota invisible) | confirmed | P1 |
| 10 | No BYOK onboarding / settings / data-caveat surface | confirmed | P1 |
| 11 | ~1.6 s rhythm; fragment decisions; late display changes | confirmed/risk | P1 |
| 12 | No visual state for raw vs decided vs low-confidence | confirmed | P2 |
| 13 | Romaji buffer wedges on uppercase/digits/symbols | confirmed | P2 |
| 14 | No katakana/hankaku/ASCII modes, no reconversion, no undo | confirmed/risk | P2 |
| 15 | Whole-composition re-decision; "never changes" is ambiguous | confirmed | P2 |
| 16 | Op set lacks dakuten/small/boundary ops the design promises | confirmed | P2 (blocks Android) |
| 17 | Flick: cursor model, idle threshold on flick timing, strip | risk | P2 |

## Questions that need the user's decision

1. Space/Return semantics: conventional conversion-key behaviour
   alongside the idle trigger, or idle-only with pass-through keys?
2. Minimum correction surface for v1 (candidate window, candidate
   cycling, or revert-only)?
3. May an already-displayed word change when later context arrives,
   or is displayed text frozen until commit?
4. How visible should decider status (pending / offline / quota) be?
5. Free-tier key with real documents: warn once, or leave entirely
   to the user?
