# Personal IME (v0.0.1)

A loosely coupled, personal Japanese IME. The backend is Rust and shared;
platform frontends (Mac / Android) will be thin shells over the same core.
v0.0.1 is the first working form: a terminal frontend (`ime-cli`) that runs
the full pipeline end to end. The version stays at 0.0.1 until this form
was verified working (per the project's versioning rule).

## Pipeline

```
frontend (CLI now; Swift/Kotlin shells later)
  -> ime-core: composition state machine + idle trigger (default 1000 ms,
     configurable; NOT a conversion key)
  -> Converter trait: kana + left context -> candidate sentences
       - MozcBridgeConverter: external Mozc bridge process (mozcpy),
         JSON Lines; whole-sentence n-best + per-segment variants
       - BuiltinConverter: small dictionary converter (offline fallback)
  -> Decider trait (only when candidates disagree): candidate sentences
     -> one choice + probabilities
       - GeminiDecider: Gemini Decision 1 (Decisions API, v1beta)
       - HeuristicDecider: offline test double (NOT product logic)
       - FirstChoiceDecider: keeps the converter's ranking
  -> result applied only if the composition version is unchanged
     (stale results are discarded); commit turns the display into the
     left context of the next segment
```

Japanese input on Android will be flick only; the CLI simulates the Mac
path (romaji keys -> kana) and also accepts kana directly (`convert`).

## Run

```sh
cargo test --workspace
cargo run -p ime-cli -- demo                      # built-in converter
cargo run -p ime-cli -- demo --idle-ms 500         # configurable idle
cargo run -p ime-cli -- convert かれはすうがくがとくいだ
cargo run -p ime-cli -- repl                       # interactive romaji
```

With the real Mozc bridge (mozcpy):

```sh
uv venv .venv-mozc && uv pip install --python .venv-mozc/bin/python mozcpy
IME_MOZC_BRIDGE="$PWD/.venv-mozc/bin/python $PWD/bridges/mozc_bridge.py" \
  cargo run -p ime-cli -- demo --converter mozc
```

With Gemini Decision 1 (set a key; without one the CLI falls back to the
heuristic test double and says so):

```sh
GEMINI_API_KEY=... cargo run -p ime-cli -- demo --decider gemini
```

## Known limits of v0.0.1

- The Gemini Decisions API response shape was verified live on
  2026-11-30 (via the custom.gemini-api connector helper), and the
  parser's test fixture now uses that real shape. The Rust client's own
  live call still awaits a device-side key. TLS uses the platform
  verifier so OS CA stores (and TLS-intercepting proxies) work.
- mozcpy's whole-sentence n-best misses homophone variants; the bridge
  compensates with per-segment variants (see `bridges/mozc_bridge.py`).
  Candidate-inclusion rate vs. real Mozc is a bench item.
- The built-in converter's lexicon is a small demo set, not a dictionary.
- No Mac/Android shells yet; the CLI is the v0.0.1 frontend.
