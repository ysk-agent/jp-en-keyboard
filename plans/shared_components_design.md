# Shared Components Design — Mac / Android (2026-11-30)

Status: approved by Yosuke 2026-11-30 ("とりあえずそれで"); the ime-ffi
skeleton is implemented and verified (see the implementation note at
the end). Builds on `loose_ime_spec_draft.md` (fixed
decisions 1-6) and the verified v0.0.1 core. Question answered here:
exactly which parts are shared between the Mac and Android shells, where
the platform boundary sits, and how the Rust core crosses it.

## Principle

Both platforms converge at the **kana composition layer**. Everything at
or above that layer is one shared Rust codebase. Everything below it
(key capture, gesture decoding, OS IME plumbing, composition rendering)
is a thin per-platform shell. A behaviour difference between Mac and
Android must be traceable to the shell or to a converter adapter, never
to a forked core.

## Shared (single codebase, both platforms)

1. **ime-core — composition state machine.** Composition text + version,
   idle trigger (default 1000 ms, setting), segment lifecycle, ambiguity
   gate (decider runs only when the converter offers 2+ candidates),
   stale-result discard by version match, silent degradation to local
   ranking on decider failure. Already built and tested in v0.0.1.
2. **Input normalisation.** The core accepts abstract composition ops,
   not raw keys: `InsertKana`, `DeleteBackward`, `ToggleDakuten`,
   `ToggleSmall`, `InsertSymbol`, `MoveSegmentBoundary`, `Commit`,
   `Cancel`. Kana-editing semantics (dakuten cycling, small-kana
   toggling, long-vowel handling) live in the core so both platforms
   behave identically.
   - Mac: the shell turns key events into a romaji buffer; the core's
     romaji table (already built) converts romaji to kana ops.
   - Android: the shell decodes flick gestures into kana + ops directly.
3. **Converter contract + fallback adapter.** The `Converter` trait
   (kana + left context → ranked candidate sentences) and the built-in
   dictionary fallback are shared. The Mozc adapter *implementation*
   differs per platform (see below); the contract and its tests do not.
4. **Decider contract + Gemini adapter.** Fully shared: request
   building, response parsing (shape verified live 2026-11-30), timeout
   and failure handling. The API key is supplied by the shell at engine
   creation (Keychain on Mac, Keystore on Android) and never persisted
   by the core.
5. **Settings schema.** One JSON schema, both shells read/write it:
   `idle_ms`, `decider_enabled`, `candidate_count`, and the confidence
   display policy. Bench finding behind the policy field: a probability
   threshold must NOT fall back to the converter's top-1 (that cost
   94.3% → 83.6% at n=122); its role is display/confirmation only.
6. **Learning store format.** One append-only JSONL event format
   (timestamp, kana, candidates offered, chosen candidate, source =
   converter / decider / user-override, decider probability). Both
   platforms write identical files, so logs merge and the user
   dictionary derived from them is portable.
7. **Test fixtures.** `bench/cases.jsonl` (122 sentence-level cases) is
   the shared golden set: core integration tests on both platforms run
   the same cases, so a platform cannot silently drift.

## The FFI boundary (new crate: ime-ffi)

- **UniFFI** (proc-macro API) generates the Swift and Kotlin bindings
  from one Rust interface definition. The surface is small (about ten
  entry points), but hand-written JNI plus a Swift C bridge would be
  two more hand-maintained contracts; UniFFI keeps exactly one.
- Interface sketch:
  - `create_engine(config_json, callback) -> EngineHandle`
  - `engine.handle_op(op)` — thread-safe, non-blocking, enqueues.
  - `engine.update_settings(json)`, `engine.set_left_context(text)`,
    `engine.destroy()`.
  - Callback (foreign trait): `on_event(event)` with events
    `DisplayComposition(text, converted: bool)`, `CommitText(text)`,
    `DecisionState(pending / applied(probability) / failed)`.
- **Threading model:** ime-ffi owns one worker thread per engine. The
  core stays synchronous and single-threaded inside that thread (the
  decider's blocking HTTP call happens there, never on a UI thread).
  Ops arrive over a channel; events leave through the callback; each
  shell marshals events to its UI thread itself. Stale decider results
  are discarded by the core's existing version check before any event
  is emitted.
- No globals, no singletons: the shell owns the handle lifecycle.

## Per-platform (shells and adapters only)

| Part | Mac | Android |
|---|---|---|
| Shell | Swift + InputMethodKit, app bundle | Kotlin + InputMethodService |
| Input source | physical keyboard, romaji via core table | flick grid (12-key), gestures decoded in shell |
| Composition display | marked text inline; candidate window is a later addition | `setComposingText`; candidate strip is a later addition |
| Mozc adapter | real Mozc: link libmozc or talk to mozc_server over IPC (open, below) | embedded: libmozc via JNI inside the adapter, or the dictionary-import Rust converter (open, below) |
| Secret storage | Keychain | Android Keystore |
| Packaging | signed bundle + installer | APK/AAB via GitHub Actions (Gradle rule) |

## Build and versioning

- One Cargo workspace cross-compiles the core: `aarch64`/`x86_64`
  Apple targets (universal binary) and Android targets via cargo-ndk
  (`arm64-v8a` at minimum, `x86_64` for the emulator).
- GitHub Actions matrix builds both shells from the same core commit;
  core unit + fixture tests run on the host in the same workflow.
- The shell settings screen shows the embedded core / dictionary /
  decider-model versions (inspectability rule: updates are explicit,
  recorded changes, never silent drift).

## Open points for Yosuke

1. UniFFI vs hand-rolled C ABI — this design recommends UniFFI.
2. Mac Mozc route: link libmozc in-process vs IPC to a mozc_server.
3. Android converter: embed libmozc (heavier, true Mozc ranking) vs
   import the Mozc dictionary into a Rust converter (lighter; the
   bench showed dictionary quality is the inclusion ceiling — mozcpy's
   dictionary missed 勇気/大賞/農機/診る/鳴く/芽 entirely, and the
   imported-dictionary route stands or falls on using the real Mozc
   dictionary data, not mozcpy's).
4. Shell order: Mac first, Android first, or the FFI crate plus a
   minimal shell on both before either is polished.

## Implementation note (2026-11-30)

`crates/ime-ffi` exists: UniFFI (0.28) surface with `EngineConfig`,
`Op` (PushKana / PushRomaji / Backspace / FlushRomaji / Commit /
Cancel / SetLeftContext), the `EngineEvents` callback interface
(on_display / on_commit / on_decider_error), and a worker thread that
owns the core engine and the chosen converter/decider pair. Two small
core additions were needed: `Engine::cancel()`,
`Engine::set_left_context()`, and trait-object support
(`Box<dyn Converter>` / `Box<dyn Decider>` blanket impls plus `?Sized`
bounds on `on_idle`). Host test passes: romaji input converts on idle
to 彼は数学が得意だ and commits. Swift and Kotlin bindings generate
cleanly into `crates/ime-ffi/bindings/` (checked-in as proof, to be
regenerated by shell builds). Workspace tests: 9 passing. Version
remains 0.0.1.
