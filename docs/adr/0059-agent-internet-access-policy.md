# ADR-0059 — Agent internet access policy

Status: accepted (implemented) — wave 14

Related: ADR-0010 (pure permission engine), ADR-0012 (CLI coding agents),
ADR-0047 (Codex bridge), `docs/security/permission-model.md` §4–5.

## Context

A built-in **Researcher** agent ran through the Claude Code provider to study
go2rtc on GitHub. All six `WebFetch` calls were denied and the task came back
with unverified guesses. The user said "I allow network access", but there was
no way to grant it:

- every built-in template carried `Network: Deny`; at spawn template grants
  become **Agent-scope** rules, the narrowest scope a user rule can be written
  at, so no Project/Global `Allow` could ever override them (narrowest scope
  wins, Deny > Ask > Allow);
- bridged Claude Code runs ask Orkestr per tool (`bridge_decide`), the engine
  answered `Deny` and the model saw a bare "denied by permission rule";
- native Orkestr agents had no web tool at all;
- the AI manager had no tool to ask for access, could not send a task waiting
  for review back to work, and guessed (wrongly) that editing
  `~/.claude/settings.json` would help;
- Settings → Security & permissions only had the emergency "disable network
  tools" switch and the raw rules table.

## Decision

1. **A per-project policy, owned by the security subsystem.**
   `NetworkPolicy { mode: Off | Ask | Allowlist | All, domains: [host | *.suffix] }`
   is stored per project in the security database (`network_policies`,
   migration `security_0006_network_policies`), loaded into the engine's
   immutable snapshot like the rules, survives restarts, and every change is
   audited (`permissions.setNetworkPolicy`, with from / to / reason). Only a
   user principal (the local user, or a paired admin device with step-up)
   can change it — the service refuses agents, the Manager, modules
   (`Actor::System`). No project field changed: the policy lives next to the
   rules it competes with.

2. **The policy is the default for `Network`, rules keep precedence.** For an
   agent / Manager `Network` check with a project in context and **no explicit
   rule matching**, the policy decides instead of the approval-mode default:

   | target                          | Off  | Ask                            | Allowlist                     | All   |
   |---------------------------------|------|--------------------------------|-------------------------------|-------|
   | web page, public host           | Deny | Allow if remembered, else Ask  | Allow if listed, else **Deny** | Allow |
   | web page, local / private host  | Deny | Ask (Allow if remembered)      | Allow only if listed           | Ask   |
   | web search (query, no domain)   | Deny | Ask                            | **Deny**                       | Allow |
   | MCP tool / shell network use    | Deny | Ask                            | Ask                            | Ask   |

   - **Allowlist misses are denied, not asked**: the user chose a list so the
     agents do not interrupt them; the message names the domain and tells the
     manager to `request_network_access` it.
   - **Web search is denied in Allowlist** (a query has no domain to check);
     in Ask it is asked, in All allowed.
   - **Shell commands that use the network** (curl, `git push`, publish, ssh,
     …) and MCP tools are never auto-allowed by the policy — they can upload or
     change remote state. `Off` denies them (as the built-in templates did);
     otherwise they are asked. The dangerous-action guard still runs first, so
     `git push --force`, `curl … | sh`, publish stay dangerous asks or hard
     denies exactly as before.
   - Hosts that name this machine / the local network (`localhost`, private /
     link-local / CGNAT IP literals, `*.local`, single-label names) are never
     covered by `All`.
   - Explicit rules (any scope) still win — a user's own Network rule, or a
     **custom** template's `Network` rule installed at spawn. Emergency
     "disable network tools" still overrides everything.
   - Hosts are parsed with the WHATWG URL parser (`url` crate, the same one
     reqwest and Node use), so `https://github.com%2F@evil.com/` is `evil.com`.

3. **Actionable denials.** The model sees *why* and *what to do*:
   "Internet access for this project's agents is Off. The user can change it in
   Settings → Security & permissions → Agent internet access, or the AI manager
   can ask the user for it with request_network_access. Do not retry web tools
   in this task…" — and for an allowlist miss the domain and the current list.
   A denying explicit Network rule says that a rule overrides the policy and
   where to change it. Agents' system prompts state the project's current
   internet access (mode, domains) and that tool settings files cannot change
   it.

4. **Built-in templates defer to the policy.** The `Network: Deny` permission
   was removed from all 11 built-ins (version 1.1.0, refreshed on start);
   `web_fetch` was added to Researcher, Architect, Backend, Frontend, Security
   and DevOps. Migration at runtime start: Agent-scope `Network: Deny` rules
   noted `template grant: <name>` whose agent comes from a **built-in**
   template (or no longer exists) are deleted; custom templates' rules are
   kept. The template test asserts no built-in carries a Network rule.

5. **Enforcement everywhere.**
   - *Bridged Claude Code / Codex*: `WebFetch` → `Resource::Url`, `WebSearch`
     → `Resource::Other { "websearch:<query>" }`, `mcp__*` → `Other(tool)`;
     each call goes through the engine (policy) and, when asked, an approval
     card naming the domain. With the policy `Off` (or the emergency switch)
     `WebFetch`/`WebSearch` are passed in `--disallowedTools` and the prompt
     explains why, so the model does not burn turns on denials.
   - *Unbridged CLIs* (nothing can ask per call): web tools stay disallowed
     unless the policy is `All`.
   - *Native agents*: a new `web_fetch` tool — HTTP(S) `GET` only, 2 MB body
     cap, 30 s per hop, no cookies, no proxy, URLs with credentials refused,
     binary content refused, HTML reduced to readable text (scripts / styles
     dropped, links kept as `text [href]`). Redirects (max 5) are **not**
     followed by the HTTP client: every hop goes back through the permission
     check (policy + approvals) before it is fetched. SSRF guard: the host is
     resolved first, every address must be public (no loopback / private /
     link-local / CGNAT / ULA / mapped / NAT64), and the connection is pinned
     to the checked address. Tests may allow loopback on their own thread
     only (`#[cfg(test)]`). Logged URLs drop query and fragment and are
     redacted.

6. **Approvals can remember a domain.** `Approval.networkDomain` carries the
   host of an agent's web request; `approvals.resolve { allowDomain: true }`
   approves it *and* adds the domain to the project's policy (Off → Ask),
   audited as the approving user.

7. **The AI manager can ask, never grant.**
   - `request_network_access(mode?, domains[], reason, project_id?)` shows an
     approval card ("Agent internet access: Off → Allowlist (github.com, …)")
     and waits; the policy is applied **only** if the user approves, as the
     approving user. Domains are merged with the current list; without a mode,
     an `Off` project gets `Allowlist`.
   - `rework_task(task_id, note, role?)` sends a task in Review / Testing (or
     Failed / Interrupted) back: the note is appended to the task description
     for the next agent, the task goes Review → Failed → Ready (existing
     transitions, reason recorded), and with a role an agent is started at
     once (same `Ask` gate as `spawn_agent`). No new review RPC was needed.
   - The manager's system prompt describes the real setting and forbids
     suggesting tool settings files.

8. **RPC** (core-owned, `permissions.*`): `permissions.getNetworkPolicy`
   (read) and `permissions.setNetworkPolicy` (admin + step-up for remote
   devices, like `permissions.set`); `approvals.resolve` gained the optional
   `allowDomain`.

## Consequences

- Default behaviour is unchanged for built-in agents (no internet), now with
  an explanation and a way out. For **custom** agents without their own
  Network rule, `Off` turns previously *asked* network use (WebFetch, `curl`,
  `git fetch`/`push`) into a denial; setting the project to `Ask` restores the
  old "ask every time" behaviour.
- Claude Code's web tool availability is fixed when the CLI starts; after a
  policy change, running CLI agents keep their tool list (each call is still
  checked) — the manager re-runs blocked work with `rework_task`.
- The engine can only see host *names*; DNS names that resolve to private
  addresses are caught by the native `web_fetch` (after resolution), not for
  CLI tools, whose fetchers Orkestr does not control. `All` therefore means
  "public websites as named"; LAN access by IP literal or local names is
  asked.
- `web_fetch` does not use system proxies (SSRF pinning); behind a mandatory
  corporate proxy it cannot reach the web.

## Considered options

- *Project-scope rules managed by a dedicated RPC* (e.g. `Network Allow
  https://github.com/**` at Project scope): would not beat existing
  Agent-scope template denies, mixes user rules with managed ones, cannot
  express "search allowed / denied" or "local network asked", and glob URL
  matching is weaker than host parsing. Rejected in favour of a typed policy.
- *A field on `Project`*: touches every project literal and the projects RPC
  surface; the policy belongs to the security subsystem (audit, principals,
  engine snapshot). Rejected.
- *Allowlist misses ask instead of deny*: noisier for users who picked an
  allowlist; `Ask` mode already offers that. Rejected.

## Tests

- `orkestr-security`: policy table, host parsing / normalization / matching,
  local hosts, engine modes × resources (incl. explicit rules win, emergency
  switch wins, guard intact), persistence across a reopen, audit, user-only.
- `orkestr-agent-runtime`: built-ins have no Network rule (Researcher has
  `web_fetch`); migration removes built-in denies and keeps custom ones;
  native `web_fetch` Off / Allowlist (redirect re-checked, out-of-list
  redirect denied) / Ask (approval names the domain); bridged Claude Code
  Allowlist / All / Off (tools disallowed, actionable text); local HTTP server
  tests for the SSRF guard, the 2 MB cap and binary refusal.
- `orkestr-orchestrator`: `request_network_access` rejected → unchanged,
  approved → applied as the user and audited; `rework_task`.
- `orkestr-core` (`security_integration`): RPC get / set / validation / audit,
  `approvals.resolve { allowDomain }`.
- Desktop (vitest): settings section modes / domains / errors / emergency
  notice / Russian, approval card "allow this domain".
