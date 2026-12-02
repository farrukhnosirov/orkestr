# Architecture Decision Records (§65 deliverable #20)

This folder records Orkestr's architecture decisions in the MADR format: Context, Decision drivers, Considered options, Decision, Consequences, Status. The engineering contract (`../ENGINEERING_CONTRACT.md`) is the summary these ADRs justify. The rules:

- To deviate from the contract, write a new ADR that **supersedes** the relevant one. Never edit an accepted ADR's decision. Only its status, links and errata may change.
- File name: `NNNN-kebab-title.md`. Numbers are never reused.
- Statuses: `Proposed`, `Accepted`, `Deprecated`, `Superseded by ADR-XXXX`.
- Every ADR names the spike(s) (`../spikes/README.md`) that validate it and the risks (`../risks.md`) it mitigates. If a spike fails, the ADR is reopened by a new superseding ADR. It is not edited.

## Index

Every ADR ends with **Implementation notes (Phase 0 foundation, 2026-10-02)**:
errata and status only, recording where the built code follows, partly
follows, or does not yet implement the decision. The **Impl.** column
summarises them: **Built** = implemented as decided (with listed deviations),
**Partial** = foundation exists with documented deviations or gaps,
**Not started** = only skeleton traits or nothing.

| # | Title | Status | Phase | Spike | Risk | Impl. (2026-10-02) |
|---|---|---|---|---|---|---|
| [0001](0001-monorepo-layout.md) | Monorepo layout: cargo + npm workspaces | Accepted | 0 | — | — | Built — erratum needed: as-built `events → storage` edge |
| [0002](0002-npm-workspaces-not-pnpm.md) | npm workspaces instead of pnpm | Accepted | 0 | — | — | Built |
| [0003](0003-tauri-2-desktop-shell.md) | Tauri 2 as the desktop shell | Accepted | 0–1 | SP-01, SP-04 | R-01 | Partial (shell, frameless window, `core_connection`; no plugins) |
| [0004](0004-embedded-core-and-orkestrd-daemon.md) | Embedded core + headless `orkestrd` daemon | Accepted | 1–4 | SP-13 | R-13 | Partial (embedded + daemon + discovery; no `core.lock`, discovery files always written) |
| [0005](0005-websocket-rpc-protocol.md) | WebSocket JSON RPC-like protocol shared by all clients | Accepted | 1 | SP-14 | R-02, R-09 | Partial (v1 frames; `hello`/`sinceSeq`/`lagged`/`ping`/idempotency planned) |
| [0006](0006-ts-rs-generated-types.md) | TS types generated from Rust with ts-rs | Accepted | 1 | SP-14 | R-17 | Built (generated `Methods` map; money is `f64`) |
| [0007](0007-sqlite-and-object-store.md) | SQLite (rusqlite) metadata + content-addressed object store | Accepted | 1 | SP-12 | R-16 | Partial (single connection; id-based migrations; bare-hex `ObjectId`) |
| [0008](0008-git-cli-over-libgit2.md) | Git through the `git` CLI, not libgit2 | Accepted | 1 | SP-10 | R-05 | Not started (skeleton trait) |
| [0009](0009-worktree-per-agent.md) | Branch + worktree per agent | Accepted | 1–2 | SP-10 | R-05, R-15 | Not started |
| [0010](0010-permission-engine-and-dangerous-action-guard.md) | Permission engine + Dangerous Action Guard | Accepted | 1 | SP-17 | R-11 | Not started (skeleton traits) |
| [0011](0011-secrets-keyring-and-encrypted-vault.md) | Secrets via OS keyring + encrypted fallback vault | Accepted | 1 | SP-18 | R-19 | Not started (platform `CredentialStore` only) |
| [0012](0012-official-only-provider-auth.md) | Official-only provider auth; CLI coding agents | Accepted | 1 | SP-06, SP-07, SP-08 | R-06, R-07, R-18 | Not started (skeleton trait) |
| [0013](0013-dockview-docking-layout.md) | dockview for docking layout | Accepted | 1–3 | SP-01 | — | Built for the shell (`dockview-react`) |
| [0014](0014-portable-pty-terminals.md) | Terminals on portable-pty (ConPTY on Windows) | Accepted | 1 | SP-03, SP-17 | R-02, R-11 | Not started (skeleton trait) |
| [0015](0015-ui-config-validated-schema.md) | UI config as a validated schema (AI-editable UI) | Accepted | 1–3 | — | R-20 | Partial (v1 schema validated in Rust + TS) |
| [0016](0016-floating-robots-transparent-windows.md) | Floating robots as separate transparent Tauri windows | Superseded by 0045 | 3 | SP-04 | R-01 | Removed (Wave 8) |
| [0017](0017-local-wake-word.md) | Local wake-word strategy | Accepted (pending SP-15) | 3 | SP-15 | R-08 | Not started |
| [0018](0018-event-sourcing-light.md) | Event sourcing light: event log + replay | Accepted | 1 | SP-14 | R-16 | Partial (persisted log + replay; no outbox, no retention) |
| [0019](0019-sync-deferred-behind-syncbackend.md) | Sync deferred to Phase 4 behind `SyncBackend` | Accepted | 1 (seam), 4 | SP-20 (Phase 4) | R-03, R-04, R-14 | Partial (minimal trait + `LocalOnlyBackend`) |
| [0020](0020-uuid-v7-ids.md) | UUID v7 identifiers | Accepted | 1 | — | — | Partial (v7 ids; `ProviderId` slug and `b3:` prefix not implemented) |
| [0021](0021-snapshots-content-manifests.md) | Snapshots as content manifests in the object store (not git commits) | Accepted | 1 | SP-16 | R-14, R-21 | Not started (object store ready) |
| [0022](0022-crash-recovery-and-interruption.md) | Crash recovery, interruption and child-process containment | Accepted | 1–2 | SP-13 | R-13 | Partial (crash detection via `session.lock`, hook runner; no hooks) |
| [0030](0030-remote-gateway-e2e.md) | Remote access: self-hosted gateway, `e2e-v1`, MethodPolicy enforcement | Accepted | 4 | — | R-08 | Implemented (Phase 4; mTLS/ACME/device-code deferred) |
| [0031](0031-encrypted-sync-engine.md) | Encrypted sync engine and where it deviates from `sync-protocol.md` | Accepted | 4 | — | — | Implemented (Phase 4; HPKE conformance, recovery key, rotation deferred) |
| [0036](0036-web-client-and-web-push.md) | Web client over the E2E channel, and Web Push | Accepted | 4 | — | R-08 | Implemented (Phase 4; PWA signature/SRI deferred) |
| [0032](0032-mobile-stack.md) | Mobile stack: Expo/React Native, pure-JS crypto provider, key storage, voice | Accepted | 5 | — | — | Implemented (Phase 5; see the ADR's "as built" notes) |
| [0037](0037-native-push.md) | Native push: FCM HTTP v1 and APNs with E2E-encrypted payloads | Accepted | 5 | — | R-08 | Implemented (Phase 5; see the ADR's "as built" notes) |
| [0038](0038-native-biometric-step-up.md) | Native biometric step-up credential (`orkestr-native-v1`) | Accepted | 5 | — | R-08 | Implemented (Phase 5; see the ADR's "as built" notes) |
| [0034](0034-plugin-and-widget-sandbox.md) | Plugin & widget sandbox: signed `.orkp`, wasmtime ABI v1 (fuel, epoch, memory caps), grants, kill switch, safe mode; widget iframe + CSP | Accepted | 7 | — | — | Implemented (Phase 7; see the ADR's "as built" notes) |
| [0040](0040-marketplace-registry-and-package-signing.md) | Marketplace: static signed registries (official / directory / gateway HTTP), publisher key TOFU + pinning + revocation | Accepted | 7 | — | — | Implemented (Phase 7; see the ADR's "as built" notes) |
| [0041](0041-environments-and-deployment-adapters.md) | Environments and `DeployAdapter`s: local targets live, cloud adapters request-shape verified, guarded production deploys | Accepted | 7 | — | — | Implemented (Phase 7; see the ADR's "as built" notes) |
| [0042](0042-infrastructure-monitor-and-bug-detective.md) | Infrastructure monitor (metrics, checks, logs, alerts) and the Bug Detective workflow with two human gates | Accepted | 7 | — | — | Implemented (Phase 7; see the ADR's "as built" notes) |
| [0048](0048-updates-and-installer.md) | App updates (signed, remote or local channel, backups, downgrade guard) and the Windows installer (per-user NSIS + MSI, in-place upgrades) | Accepted | W8 | — | — | Implemented (wave 8, task 9) |
| [0049](0049-jarvis-persona-and-conversation-mode.md) | Jarvis persona (form of address everywhere), 16 000+ phrasing local small-talk bank, conversation mode with streamed AI replies, memory and command hand-off | Accepted | W9 | — | — | Implemented (wave 9, package B) |
| [0051](0051-system-wide-provider-failover.md) | System-wide AI source failover (one priority list of subscriptions/API keys, classification, cooldown, per-purpose overrides) | Accepted | W9 | — | — | Implemented (wave 9, package D) |
| [0052](0052-orb-is-the-jarvis-reactor.md) | Orb = Jarvis reactor: one voice-reactive circle (modes command / chat / cursor) replaces the sphere and the «Слушаю…» box | Accepted | W9 | — | 0045 (sphere part) | Implemented (wave 9, package A) |
| [0053](0053-startup-animation.md) | Startup animation: Jarvis boot sequence over the splash, gated on core readiness (full / short / static), device-local settings | Accepted | W10 | — | — | Implemented (wave 10) |
| [0054](0054-voice-barge-in-and-continuous-conversation.md) | Voice barge-in (Vosk grammar stop-phrase spotter on the shared mic, hard / soft phrases, self-echo rejection) and continuous conversation without the wake word | Accepted | W10 | — | — | Implemented (wave 10) |
| [0055](0055-full-pc-control.md) | Full PC control: sound / windows / cursor / keyboard / display / radios / reports; planner prompt generated from the action registry; STT-robust matcher with «Вы имели в виду» | Accepted | W10 | 0035 | — | Implemented (wave 10) |
| [0056](0056-wake-reliability-phrases-bounded-follow-up.md) | Wake listener watchdog (stall / device / resume restarts, stuck-phase reset, chain timeouts), several wake phrases with per-phrase samples and STT spellings, bounded follow-up (6 s window, noise gate, turn cap) | Accepted | W11 | 0017, 0054 | — | Implemented (wave 11) |
| [0057](0057-fast-accurate-stt-and-noise-rejection.md) | Fast, accurate local STT (resident whisper-server, CUDA 12 runtime with cuBLAS, large-v3-turbo recommended per hardware, vocabulary prompt) and noise rejection (activity gate, Silero VAD, confidence, hallucination filter, router confidence gate) | Accepted | W11 | 0046, 0054 | — | Implemented (wave 11) |
| [0035](0035-computer-control.md) | Computer Control: personal computer assistant (`orkestr-computer`, Windows backend, 1035-command catalogue, user sets, AI plans, confirmations, Assistant mode) | Accepted | Wave 8 | — | — | Implemented (Wave 8; macOS/Linux backends `Unsupported`) |
| [0046](0046-switchable-speech-engines.md) | Switchable STT/TTS engines (whisper.cpp, Vosk, sherpa-onnx, Windows speech, Piper, Silero, cloud services), voice model manager, engine keys in the secret vault | Accepted | Wave 8 | — | — | Implemented (wave 8) |
| [0047](0047-codex-chatgpt-subscription-and-parallel-engines.md) | Codex (ChatGPT subscription) over `codex app-server`: bridged approvals, chat pool, panel, sign-in, limits; parallel engines routing | Accepted | wave 8 | 0012 (for Codex) | — | Implemented |
| [0050](0050-cursor-capture-mode.md) | Cursor capture mode: the AI drives mouse + keyboard (observe → decide → act loop, UIA + screenshots, subscriptions ↔ API keys with failover, overlay, Esc / mouse abort hooks, confirmations) | Accepted | wave 9 | — | — | Implemented (wave 9) |
| [0043](0043-vscode-workbench-embedded-in-orkestr.md) | VS Code workbench embedded in the Orkestr window (same-site `vscode.tauri.localhost` frame), theme sync, extension management, focus signals | Accepted | 8 | — | — | Implemented (Wave 8; see the ADR's "as built" notes) |
| [0058](0058-modules-and-extensions.md) | Modules and external extensions (Orkestr 2.0): built-in module catalog that can be turned off (no background work when off), `modules.*` RPC, installer modules page + seed, per-module crates, external modules (`.orkm`, separate process + sandboxed iframe UI) | Accepted | 2.0 | — | — | In progress (2.0) |
| [0059](0059-agent-internet-access-policy.md) | Agent internet access policy: per-project Off / Ask / Allowlist / All (security-owned, audited, user-only), built-in templates defer to it, actionable denials, native `web_fetch` (SSRF guard, size cap, per-hop checks), approvals remember a domain, manager `request_network_access` + `rework_task` | Accepted | W14 | 0010, 0012 | — | Implemented (wave 14) |

## Planned ADRs (to be written when their phase starts)

| Planned | Topic | Phase |
|---|---|---|
| ADR-0023 | Provider router scoring & fallback handoff format (§7, §57) | 2 |
| [ADR-0024](0024-context-optimizer.md) | Context optimizer (regex extraction, explainable packing) + execution benchmarks — written, Accepted | 2 |
| [ADR-0025](0025-vscode-extensions-native-editor.md) | VS Code extensions in the native editor: Open VSX, declarative contributions, approved language servers — written, Accepted | 3 |
| ADR-0025 | LSP bridge over RPC (RR-A6) | 2 |
| ADR-0026 | MCP client & capability mapping (CA-4) | 2 |
| ADR-0027 | Consensus / adversarial review protocol (§8) | 2 |
| ADR-0028 | Robot rendering: Rive vs Lottie vs Three.js budget (§30, §31) | 3 |
| ADR-0029 | STT/TTS provider abstraction and consent (§33) | 3 |
| ADR-0030 | Secure gateway / relay + device auth (WebAuthn) (§35–36) | 4 |
| ADR-0031 | Sync protocol: journal, chunks, conflict model (§41–44) | 4 |
| [ADR-0032](0032-mobile-stack.md) | Mobile stack (React Native) & push (§2, §37) — written, Accepted (push split into ADR-0037, step-up ADR-0038) | 5 |
| [ADR-0033](0033-node-protocol-task-migration.md) | Node protocol & task migration (§38–39): gateway + e2e-v1 core-to-core, P-256 CIK, pull heartbeat, leases/fencing, blob checkpoints — Implemented (Phase 6) | 6 |
| [ADR-0039](0039-local-model-distribution.md) | Local model distribution: content-addressed store, chunked verified transfer, Ollama adapter — Implemented (Phase 6) | 6 |
| [ADR-0034](0034-plugin-and-widget-sandbox.md) | Plugin/Widget sandbox (§48) — Implemented (Phase 7) | 7 |
| [ADR-0035](0035-computer-control.md) | Computer Control (§18) — Implemented (Wave 8) | 8 |
| [ADR-0040](0040-marketplace-registry-and-package-signing.md) | Marketplace registry & package signing (§6, §48) — Implemented (Phase 7) | 7 |
| [ADR-0041](0041-environments-and-deployment-adapters.md) | Environments & deployment adapters (§26) — Implemented (Phase 7) | 7 |
| [ADR-0042](0042-infrastructure-monitor-and-bug-detective.md) | Infrastructure monitor & Bug Detective (§27) — Implemented (Phase 7) | 7 |
| [ADR-0048](0048-updates-and-installer.md) | Updates & installer — Implemented (wave 8) | W8 |
| [ADR-0050](0050-cursor-capture-mode.md) | Cursor capture mode (AI computer use) — Implemented (wave 9) | W9 |
| [ADR-0046](0046-switchable-speech-engines.md) | Switchable speech engines + voice model manager (§33) — Implemented (wave 8) | 8 |
| [ADR-0052](0052-orb-is-the-jarvis-reactor.md) | Orb = Jarvis reactor (one circle; supersedes the sphere part of 0045) — Implemented (wave 9) | W9 |
| [ADR-0053](0053-startup-animation.md) | Startup animation (Jarvis boot sequence) — Implemented (wave 10) | W10 |
| [ADR-0054](0054-voice-barge-in-and-continuous-conversation.md) | Voice barge-in and continuous conversation — Implemented (wave 10) | W10 |
| [ADR-0055](0055-full-pc-control.md) | Full PC control + registry-generated planner vocabulary — Implemented (wave 10) | W10 |
| [ADR-0056](0056-wake-reliability-phrases-bounded-follow-up.md) | Wake reliability, several wake phrases, bounded follow-up — Implemented (wave 11) | W11 |
| [ADR-0057](0057-fast-accurate-stt-and-noise-rejection.md) | Fast, accurate local STT + noise rejection — Implemented (wave 11) | W11 |
| [ADR-0045](0045-floating-orb-agent-hub.md) | One floating orb + Agent Hub replaces per-agent robots (supersedes 0016) — Implemented (Wave 8) | W8 |
| [ADR-0058](0058-modules-and-extensions.md) | Modules and external extensions — In progress | 2.0 |
| [ADR-0059](0059-agent-internet-access-policy.md) | Agent internet access policy — Implemented (wave 14) | W14 |

## Decision map

```mermaid
flowchart TB
  A1[0001 Monorepo] --> A2[0002 npm ws]
  A1 --> A3[0003 Tauri 2]
  A3 --> A4["0004 Embedded core + orkestrd"]
  A4 --> A5[0005 WS RPC protocol]
  A5 --> A6[0006 ts-rs types]
  A5 --> A18[0018 Event log]
  A4 --> A7["0007 SQLite + objects"]
  A7 --> A18
  A7 --> A21[0021 Snapshots]
  A8[0008 git CLI] --> A9[0009 Worktree per agent]
  A9 --> A21
  A10["0010 Permissions + guard"] --> A14[0014 PTY terminals]
  A10 --> A12[0012 Official provider auth]
  A11[0011 Secrets] --> A12
  A3 --> A13[0013 dockview]
  A13 --> A15[0015 UI config schema]
  A3 --> A16[0016 Robot windows]
  A16 --> A17[0017 Wake word]
  A18 --> A19[0019 Sync seam]
  A19 --> A31[0031 Encrypted sync]
  A30[0030 Remote gateway + e2e-v1] --> A36[0036 Web client + Web Push]
  A30 --> A31
  A30 --> A32[0032 Mobile stack]
  A36 --> A37[0037 Native push]
  A32 --> A38[0038 Native step-up]
  A30 --> A33[0033 Node protocol + migration]
  A33 --> A39[0039 Local model distribution]
  A10 --> A34[0034 Plugin + widget sandbox]
  A34 --> A40[0040 Marketplace registry]
  A10 --> A41[0041 Deployment adapters]
  A41 --> A42[0042 Infra monitor + Bug Detective]
  A4 --> A48[0048 Updates + installer]
  A10 --> A35[0035 Computer control]
  A35 --> A50[0050 Cursor capture mode]
  A17 --> A35
  A17 --> A46[0046 Switchable speech engines]
  A16 --> A45[0045 Floating orb + Agent Hub]
  A45 --> A52[0052 Orb = Jarvis reactor]
  A52 --> A53[0053 Startup animation]
  A52 --> A54[0054 Barge-in + follow-up]
  A35 --> A55[0055 Full PC control]
  A54 --> A56[0056 Wake reliability + phrases]
  A54 --> A57[0057 Fast STT + noise rejection]
  A48 --> A58[0058 Modules + external extensions]
  A10 --> A59[0059 Agent internet access policy]
  A12 --> A59
  A34 --> A58
  A25[0025 VS Code extensions] --> A43[0043 VS Code embedded in Orkestr]
  A18 --> A22[0022 Crash recovery]
  A20[0020 UUID v7] --> A18
```
