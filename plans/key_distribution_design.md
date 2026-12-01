# Key Distribution Design — Tailnet Vault for the Personal IME (2026-12-01)

Status: **draft for Yosuke's decision. No implementation.** This memo is
the deliverable of the key-distribution design track. It covers the
placement and delivery of API keys — starting with the Gemini Decision
key for jp-en-keyboard, but designed so the same mechanism serves the
other keys this workspace already handles ad hoc (AMO signing pair,
future provider keys). Decisions needed from Yosuke are collected in
§8; everything else is a recommendation with its reasoning, so a
decision can be taken by crossing out alternatives rather than by
designing from a blank page.

## 1. Problem and current state

Key handling for the IME's Gemini Decision key currently exists in
three unrelated forms, none of which generalises:

| # | Consumer | Current form | Why it does not generalise |
|---|----------|--------------|----------------------------|
| 1 | This VM (development / bench verification) | Muse Secure Vault via the `custom.gemini-api` connector: helpers receive an `hsurr:` surrogate, Muse swaps in the real key only on an approved request to `generativelanguage.googleapis.com` | Muse-only. Mac, Android, and CI cannot use it; the real key never exists outside Muse's runtime by design |
| 2 | Android app (interim) | GitHub Secret → CI injects the key at build time, obfuscated into the APK | Obfuscation is not protection: anyone with the APK can extract the key. Rotation requires a rebuild and redistribution. Acceptable only as a stopgap for a personal build that is never shared |
| 3 | Product form | BYOK: the user enters their own AI Studio key in the app settings; the shell stores it in Keychain (Mac) / Keystore (Android) and hands it to the Rust core at engine creation; the core never persists it (see `shared_components_design.md`) | Correct for other people's devices, but says nothing about Yosuke's own fleet, CI, or development machines — which is where the repeated friction is |

Yosuke's proposal (2026-12-01): **make membership in the tailnet the
precondition for key distribution** — a shared vault reachable only
inside the tailnet, plus small workers (e.g. one that registers/rotates
GitHub Secrets) that are safe to run because their only reachable
surface is the tailnet. This memo designs that system.

Non-goals:

- Replacing BYOK for end users who are not Yosuke. A shipped product
  must never depend on Yosuke's tailnet or Yosuke's key.
- A general secrets platform. The fleet is one person's: a handful of
  nodes, a handful of keys. The design is deliberately sized to that.
- Storing keys in git, in this repository, in memory files, or in any
  document — including this one. No key value appears anywhere in the
  design's artefacts; the vault holds values, everything else holds
  names and policies.

## 2. Principles

1. **Tailnet membership is the network boundary, not the
   authorisation.** Being on the tailnet gets a packet to the vault;
   it does not by itself entitle a node to any key. Authorisation is
   per device, per secret (§4). This mirrors the existing precedent:
   Moka VPN's control endpoint on moto g05 (port 8091) sits on the
   tailnet *and* requires an allowlist entry plus a per-device token.
2. **Keys are fetched at runtime, held in memory, and never written to
   disk by consumers** — with one deliberate exception: Yosuke's own
   end devices cache the key in the OS key store (Keychain/Keystore),
   exactly as the BYOK form does, so the IME works off-tailnet
   (a phone is routinely outside any useful tailnet reachability for
   this purpose, and an IME must never block on a network fetch).
3. **Short exposure over strong storage.** Prefer a fetch that lives
   for one process run (VM tooling, CI job) over a stored copy. Where
   a stored copy is unavoidable (end devices, GitHub Secrets), the
   vault is still the source of truth and the copy is a cache that
   rotation can invalidate.
4. **The vault is the single place a rotation happens.** Rotate once
   in the vault; consumers either pick it up on next fetch or are
   pushed by the worker (§5d). Any flow that requires editing a key
   in two places is a design failure.
5. **Failure of the vault degrades, never blocks.** The IME already
   degrades silently to local converter ranking when the decider is
   unreachable; key distribution must preserve that property end to
   end (§6).
6. **Audit by default.** Every vault read is logged with node
   identity, secret name, and time. For a one-person fleet the log's
   value is leak forensics (§6), not compliance.

## 3. Vault placement and endpoint shape

### 3.1 Candidate hosts

Existing tailnet nodes, assessed as vault hosts:

| Host | Always-on? | Persistence | Reachability notes | Verdict |
|------|-----------|-------------|--------------------|---------|
| mio-hand (Altare, Helsinki) | Intended as the resident server; Yosuke designated it mio's hand/foot | Server-class, but boot/SSH path still partly unverified (start accepted 2026-11-22, boot not yet confirmed end to end) | Public host reachable over tailnet once joined; capacity is the shared Always Free pool | **Recommended primary, conditional on finishing reachability verification** — it is the only node whose *job* is to be a resident server |
| Mac (m1, 100.100.242.8) | No — sleeps, travels, tethered (~3 Mbps daytime) | Yes | Reliable when awake; SSH verified | Admin console and **warm standby / replica**, not primary |
| This VM (mio, 100.110.2.106) | While the runtime lives; VM replacements kill processes (home directory persists) | Files persist, processes do not | Always reachable from itself, obviously | Development **client**, not host. Could run a read-only replica later if VM-replacement recovery is automated |
| moto g05 (100.67.54.92) | Phone — reboots, battery, carrier NAT | Yes | Already runs allowlist+token services (Moka VPN proxy 8080, control 8091) | Not a vault host: it is the most physically exposed and most often rebooted node. It is a **client** (and the precedent for the auth pattern) |

### 3.2 Single point of failure — how it is handled

A single vault host *is* a single point of failure; the design accepts
that and bounds the blast radius instead of pretending otherwise:

- **Consumers cache appropriately** (§2.2, §5): end devices hold the
  key in Keychain/Keystore; CI needs the vault only at job start; VM
  tooling needs it only per run. A vault outage therefore stops *new
  fetches and rotations*, not running IMEs.
- **Encrypted replica on the Mac.** The vault's store is a single
  encrypted file (age / libsodium sealed to a vault key). A scheduled
  copy to the Mac gives a warm standby: if mio-hand dies, the standby
  can be promoted by pointing the tailnet DNS name (below) at the Mac.
  The replica is useless without the vault passphrase/key, which is
  held in the break-glass store (§7), not on the Mac.
- **Break-glass copy offline to the fleet:** one sealed copy of the
  current key set in Muse's Secure Vault (for the Gemini key, this
  already exists as the `custom.gemini-api` connector) — enough to
  rebuild a vault from zero on a new host.
- **What is explicitly not promised:** high availability. For a
  one-person fleet, restore-in-an-hour beats a replicated cluster
  that takes a weekend to build and silently rots.

### 3.3 Endpoint shape

- The vault is a small HTTP service bound **only to the node's
  tailnet interface** (its 100.x address), never to 0.0.0.0, and
  reachable under a stable tailnet name (MagicDNS, e.g.
  `vault.<tailnet>.ts.net`) so host promotion (§3.2) is a DNS/ACL
  change, not a client change.
- API surface, kept minimal:
  - `GET /v1/secret/<name>` — returns the value, subject to §4.
  - `PUT /v1/secret/<name>` — admin only (Mac + this VM), used for
    rotation; every write is logged and bumps a version counter.
  - `GET /v1/health` — no auth beyond tailnet reachability, so
    consumers can distinguish "vault down" from "I am unauthorised".
  - No listing endpoint for non-admin identities. A client that does
    not already know a secret's name learns nothing from the vault.
- Transport: HTTPS via the tailnet's own certificate machinery
  (Tailscale-issued cert for the MagicDNS name) *or* plain HTTP inside
  the WireGuard tunnel plus the per-device token (§4). Recommendation:
  do both cheaply — WireGuard already encrypts the hop; the token is
  the authorisation, TLS is defence in depth and can be phase 2.
- Alternative transport, tailcat: `tailcat` v0.7.0 is installed on
  this VM and a `tc…` address is itself a capability. It is a good
  fit for one-shot transfers (seeding a new host, break-glass
  recovery) but a poor primary API: no stable naming, no ACL story,
  and the capability *is* the credential, so it cannot express
  per-secret granularity. Recommendation: tailcat for bootstrap and
  recovery only, not the serving path.

### 3.4 What the vault is built from — options

| Option | Shape | Cost | Fit |
|--------|-------|------|-----|
| **A. Purpose-built tiny service** (Rust or Go, one binary, encrypted file store, token allowlist, append-only audit log) | ~a few hundred lines; the fleet's needs are exactly known | Build + own the code; security rests on our token/ACL logic | **Recommended for v1.** Matches the Moka VPN 8091 precedent (allowlist + token, already proven on this fleet), no new platform to operate |
| B. HashiCorp Vault (dev/prod server on tailnet) | Full secrets platform: policies, leases, dynamic secrets | Heavy to run and to keep upgraded on a 1.5-vCPU Always Free node; most features unused | Over-sized. Revisit only if the secret count or consumer count grows by an order of magnitude |
| C. Infisical / similar self-hosted platform | Web UI + API, project/environment model maps well to per-secret ACLs | Another database-backed service to keep alive on a small node | Reasonable middle option if a UI for rotation becomes the pain point; not needed to start |
| D. No server: `sops`/`age`-encrypted file in a private git repo, decrypted on clients that hold the age key | Zero running services; git is the distribution | The age key becomes the one master secret on every client — strictly worse granularity than §4, and revocation means re-encrypting for everyone | Good as the **backup/replica format** (§3.2), not as the serving mechanism |
| E. 1Password (Connect server or Service Accounts) over the tailnet | Mature vault, audit, rotation UI; Connect host would itself run on a tailnet node | Subscription; Connect is another always-on service; CLI/service-account tokens still need per-device scoping by hand | See §7 — credible alternative if Yosuke prefers buying over building; the tailnet precondition still applies to reach the Connect host |

## 4. Authorisation granularity

Tailnet membership is layer 1 of three. All three are needed; each
stops a different failure.

1. **Network layer — Tailscale ACLs and tags.** The vault host accepts
   tailnet traffic on its service port only from tagged nodes:
   `tag:vault-client` (may call `GET /v1/secret/...`),
   `tag:vault-admin` (may also `PUT`), and CI's ephemeral nodes join
   with `tag:ci` (§5b) via an auth key that is itself scoped and
   short-lived. A personal device that is on the tailnet for other
   reasons (e.g. a future tablet) gets no tag and cannot even open
   the port. Grants in the ACL are per-tag, per-port — never
   tailnet-wide.
2. **Application layer — per-device token + allowlist.** Exactly the
   Moka VPN 8091 pattern: each client presents a per-device token
   (header), the vault checks (device identity from the tailnet
   connection, token, secret name) against an allowlist table. The
   token is what makes revocation surgical: removing one line revokes
   one device without touching the tailnet.
3. **Per-secret ACL.** The allowlist is a matrix, not a flag.
   Illustrative initial matrix (names only, no values):

   | Secret | mio VM | Mac | moto g05 | CI (`tag:ci`) | GH-Secrets worker | Android (Yosuke's) | Mac IME (Yosuke's) |
   |--------|--------|-----|----------|---------------|-------------------|--------------------|--------------------|
   | `gemini-decision` (dev/bench use) | ✔ | ✔ | — | ✔ (IME repo CI only) | ✔ (to register it) | via §5c | via §5c |
   | `gemini-decision` (personal-device use) | — | — | — | — | — | ✔ | ✔ |
   | `amo-signing` pair | ✔ (local signing per existing rule: read from mokabox today) | — | — | ✔ (conductor repo only) | ✔ | — | — |
   | GitHub token for the secrets worker | — | — | — | — | ✔ (only the worker) | — | — |

   Two deliberate separations in that matrix:
   - **Dev key ≠ device key for Gemini.** Use two distinct AI Studio
     keys for the same underlying service: one for development/CI,
     one for Yosuke's own devices. A leak of the dev key (CI logs are
     the leakiest surface) then costs nothing on the devices, and the
     free-tier quota (10,000 RPD) is not shared between bench runs and
     daily typing.
   - **The worker's GitHub credential is visible to nothing else.**
     It is the highest-value secret in the system (it can write
     secrets into repos) and is therefore fetchable only by the
     worker's own device identity + token.

Device enrolment flow (new node): Yosuke approves the node in
Tailscale → node gets a tag → vault admin adds one allowlist line +
issues that device's token (delivered once, over the tailnet itself
or via tailcat) → device stores the token in its OS key store
alongside fetched keys. De-enrolment is the reverse, in any order;
removing the allowlist line alone is sufficient to cut access.

## 5. Consumption patterns

### 5a. This VM — development and verification

- A small client helper (shell function / tiny CLI, e.g.
  `vault-get gemini-decision`) fetches over the tailnet and injects
  the value into the child process's environment only
  (`GEMINI_API_KEY=...` for `ime-cli`, matching the README's existing
  invocation form). Nothing is written to disk, to shell history, or
  to logs; the helper itself holds the per-device token, read from a
  0600 file or the environment of the session.
- Relationship to today's connector flow: unchanged for Muse's own
  helper calls (§7). The vault path serves the *Rust* binaries and
  bench scripts, which are precisely the consumers the connector
  cannot serve (its surrogate only resolves inside Muse's approved
  requests). This closes the gap noted in the README ("the Rust
  client's own live call still awaits a device-side key") without
  pasting keys into the VM.

### 5b. GitHub Actions — ephemeral fetch, no standing GitHub Secret

- The workflow joins the tailnet with the official
  `tailscale/github-action`, using a Tailscale OAuth client / auth
  key that (i) is tagged `tag:ci`, (ii) is constrained by ACL to the
  vault port only, and (iii) creates an **ephemeral** node that is
  removed when the job ends.
- The job then fetches the key from the vault at runtime, exports it
  masked (`::add-mask::`) for the build/test steps that need it, and
  never writes it to a GitHub Secret, a cache, or an artefact.
- This replaces pattern #2 (§1) for Android CI: instead of embedding
  a standing secret into the APK, CI fetches at build time. Note the
  honest limit: a key embedded in a built APK is still extractable
  from that APK — runtime fetch fixes *storage and rotation*, not
  *embedding*. The end-state for Android is §5c (no key in the APK at
  all); CI-time fetch is the transitional form for personal test
  builds, and any APK built this way stays unshared, same as today.
- Failure posture: if the tailnet join or the vault fetch fails, the
  job fails loudly at that step rather than building a keyless APK
  that silently degrades — for CI, a red job is the correct signal.

### 5c. End devices — BYOK stays, personal distribution is separate

Two disjoint flows, never mixed:

- **Product form (other users): BYOK, unchanged.** The user supplies
  their own key; Keychain/Keystore storage; the Rust core receives it
  at engine creation and persists nothing. The vault plays no role.
- **Yosuke's own devices: vault-seeded BYOK.** The app is the same
  BYOK build — no special build, no embedded key. On first setup (or
  on rotation), the *shell* (not the core) fetches the personal-device
  Gemini key from the vault over the tailnet using the device's own
  token, and stores it in Keychain/Keystore through the exact code
  path a BYOK user typing the key would use. From then on the device
  is offline-capable and indistinguishable from a BYOK install.
  - Consequence: revoking a device = remove its allowlist line +
    rotate the device key; the cached copy dies with the rotation
    because the old key stops working at Google.
  - The fetch needs the device to be on the tailnet at setup time
    only. Both target devices already are (Mac permanently, moto g05
    via Moka VPN).
  - The core's contract is untouched: it still receives a key string
    at engine creation from the shell, whoever the shell got it from.

### 5d. Worker: GitHub Secrets registration and rotation

Some consumers cannot fetch at runtime (repos or services that only
accept standing secrets — e.g. the AMO pair already registered as
GitHub Secrets in `ysk-agent/conductor`). For those, a worker inverts
the flow:

- A small worker process on a tailnet node (same host as the vault,
  or the Mac) holds the only credential able to write GitHub Secrets
  (a fine-grained token scoped to the needed repos, `secrets:write`
  only, or a GitHub App installation token).
- It exposes a tailnet-only endpoint (same allowlist+token pattern):
  `POST /register {repo, secret_name, vault_secret_name}` — note it
  takes **names, never values**. It reads the value from the vault,
  fetches the repo's public key, encrypts with libsodium sealed box
  (as the GitHub API requires), and PUTs the secret.
- Rotation becomes one command: rotate the value in the vault (§3.3
  `PUT`), then call the worker for each registered consumer; the
  worker re-registers the new value everywhere. The worker keeps a
  small registry (repo, secret name, vault name, last-registered
  version) so a vault version bump can list what is stale.
- The worker never logs values, never returns a value in any
  response, and its endpoint is admin-tag only. Its own GitHub
  credential lives in the vault and is fetchable only by the worker
  (§4) — the worker is a client of the vault like everything else,
  which keeps exactly one store to audit.

## 6. Failure behaviour and leak response

### 6.1 Vault unavailable

| Consumer | Behaviour |
|----------|-----------|
| VM tooling | Fetch fails fast (short timeout, per the fail-fast convention); the command reports "vault unreachable" and stops. No retry loop. Bench runs are deferrable; nothing user-facing is running on this VM |
| CI | Job fails at the fetch step (§5b). No partial builds with stale keys — CI has no cache to fall back to, by design |
| Yosuke's devices | **No effect.** Keys are cached in Keychain/Keystore; the IME runs normally, including the decider. Only a *rotation* is postponed |
| Secrets worker | Registrations queue as "stale" in its registry and are retried when the vault returns; no other function is affected |
| IME product (BYOK users) | No effect, ever — no dependency exists |

Host loss (worse than a process crash): promote the Mac replica
(§3.2), repoint the MagicDNS name, consumers resume with no config
change. Rebuild-from-zero uses the break-glass copy (§7).

### 6.2 Suspected leak — rotation runbook

1. **Revoke at the provider first** (AI Studio for Gemini keys; the
   AMO pair via addons.mozilla.org; GitHub token via settings). The
   vault cannot un-leak a key; only the provider can kill it.
2. Issue the replacement and `PUT` it into the vault (version bump).
3. Runtime-fetch consumers (VM, CI) are done — next fetch gets the
   new value.
4. Standing-copy consumers: run the secrets worker for GitHub
   Secrets; on Yosuke's devices, the shell re-fetches on next tailnet
   contact (or Yosuke triggers a refresh in settings — a "refresh key
   from vault" button is a shell-level nicety to add when §5c is
   built, not core work).
5. Read the vault audit log for the leaked name: which device
   identities fetched it, and when. This is what decides whether the
   leak was a device (revoke its token + tag), a CI job (review that
   repo's workflow), or the APK (the embedded-key stopgap — the
   standing argument for finishing §5c).
6. If the worker's GitHub credential itself is suspect: revoke it at
   GitHub, and treat every secret it ever registered as suspect —
   this is why §4 scopes it to the minimum repos and why it is a
   separate credential from any personal token.

### 6.3 What does *not* need the vault

Muse's own Gemini calls through the `custom.gemini-api` connector
(§7), all BYOK installs, all offline IME use, and any bench run
willing to use the heuristic decider test double. The vault is on the
critical path only for *starting* a keyed VM/CI run and for rotations.

## 7. Relationship to existing mechanisms

- **Muse Secure Vault / `custom.gemini-api` connector — keep, as
  bootstrap and break-glass, not as the general mechanism.** Its
  surrogate model is stronger than anything in this memo (the real
  key never enters a helper process at all), but it is structurally
  Muse-only: no other node, shell, or CI job can consume it. Roles
  going forward:
  - Muse's own Decisions calls (bench probes via the helper) keep
    using the connector.
  - The connector's stored key doubles as the break-glass copy from
    which a destroyed vault is re-seeded (§3.2). Note this argues for
    keeping the connector's key and the vault's *dev* key the same
    value, while the *device* key (§4) is separate.
  - Everything that is not Muse uses the vault. No flow should route
    a key *through* Muse to another consumer — that would make a
    chat session part of the distribution path.
- **Scrapbox mokabox ("mozilla dev" page) — current source for the
  AMO pair; migrate, don't duplicate.** Today's rule is that local
  signing reads the pair from mokabox at signing time and the same
  pair sits write-only in conductor's GitHub Secrets. Under this
  design the vault becomes the source of truth, the secrets worker
  keeps the GitHub copy registered, and the mokabox page is retired
  (or left as a second break-glass copy, Yosuke's call — §8). Until
  migration, nothing changes.
- **1Password — the buy option.** 1Password already holds logins for
  this fleet (browser sign-in via the 1Password connector exists).
  Using it as *the* vault would mean either Service Accounts (tokens
  scoped per vault, CLI/`op` on each node — workable, and the tokens
  then need exactly the §4 treatment anyway) or a Connect server
  hosted on a tailnet node (the tailnet precondition still doing the
  network work). Gains: mature audit, UI, and rotation ergonomics;
  no code of ours to secure. Costs: subscription surface, another
  vendor in the path, and the per-device scoping problem is reduced
  but not eliminated. Verdict: credible, and the right choice if
  Yosuke would rather not own even a tiny service — but for two to
  five secrets and five nodes, the tiny service (§3.4 A) is less
  total machinery. Listed as decision D2 (§8).

## 8. Open decisions for Yosuke

- **D1. Vault host.** mio-hand as primary (after finishing its
  reachability verification) with the Mac as replica — recommended —
  or Mac as primary despite sleep/tethering, accepting that fetches
  fail when it is away?
- **D2. Build vs buy.** Tiny purpose-built service (§3.4 A,
  recommended) vs 1Password Service Accounts/Connect (§7) vs
  self-hosted Infisical (§3.4 C).
- **D3. Two Gemini keys (dev/CI vs personal devices) or one?**
  Recommended: two, for leak isolation and quota separation (§4).
  Cost: one extra key to issue in AI Studio.
- **D4. CI shape.** Adopt runtime fetch via `tailscale/github-action`
  and retire the build-time-embedded key for Android test builds —
  and accept that embedded-in-APK remains extractable until §5c
  lands, so such APKs stay unshared?
- **D5. Secrets worker scope.** Which repos/secret pairs it may write
  (initially: conductor's AMO pair; IME repo if D4 leaves anything
  standing), and whether its GitHub credential is a fine-grained PAT
  or a GitHub App (App is cleaner to scope and rotate; PAT is faster
  to set up).
- **D6. AMO pair migration.** Move source of truth from mokabox to
  the vault (§7), and if so, does the mokabox page remain as a second
  break-glass copy or get deleted?
- **D7. Token storage on clients.** Per-device vault tokens in a 0600
  file (VM), Keychain/Keystore (devices) — as assumed in §4/§5 — or
  does Yosuke want the token itself fetched via the existing Secure
  Vault / 1Password on the nodes that support it?
- **D8. Sequencing.** Suggested order if approved: (1) vault service +
  VM client (closes the Rust-client key gap), (2) CI runtime fetch,
  (3) device seeding (§5c) when the shells need it, (4) secrets
  worker. Or does the worker come earlier, because AMO rotation is
  the sharper current pain?

## Appendix — facts this design relies on

- Tailnet nodes and addresses: mio VM 100.110.2.106, Mac (m1)
  100.100.242.8, moto g05 100.67.54.92 (TOOLS.md). mio-hand: Altare
  Helsinki node, created 2026-11-21, boot/SSH verification incomplete.
- Auth precedent: Moka VPN control endpoint, moto g05 port 8091,
  allowlist + `X-Moka-Token` header (TOOLS.md).
- `tailcat` v0.7.0 at `~/.local/bin/tailcat`; `tc…` addresses are
  treated as capabilities/secrets (TOOLS.md).
- IME core contract: the shell supplies the API key at engine
  creation; the core never persists it (`shared_components_design.md`
  §Shared 4). Settings schema and degradation behaviour are already
  built in v0.0.1.
- Gemini free tier: 200 RPM / 50,000 TPM / 10,000 RPD for
  `gemini-decision-1`; the current key carries a spending cap
  (`custom.gemini-api` CONNECTOR.md).
- AMO pair: source today is the mokabox page "mozilla dev", read at
  signing time into `AMO_API_KEY`/`AMO_API_SECRET`; the same pair is
  registered (write-only) as GitHub Secrets in `ysk-agent/conductor`
  (MEMORY.md, 2026-11-28).
