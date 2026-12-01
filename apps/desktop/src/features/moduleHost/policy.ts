/**
 * Method classes for the external module bridge.
 *
 * The desktop's own RPC client is a Local principal, which the core does not
 * restrict by method policy, so for calls from a module page this bridge is
 * the gate until the core takes module UI calls itself (`modules.call`, wave
 * 2 — it runs the authoritative `orkestr_module_host::ModuleGrant` check).
 * The lists mirror `orkestr_protocol::policy` (local-only areas and the
 * explicit local / admin / step-up / dangerous / worker methods); they only
 * ever narrow what a module may call.
 */
import type { MethodClassifier } from "@orkestr/module-sdk";

import { isBindableMethod } from "../dashboards/policy";

/** Areas whose methods are local-only or worker-only (area defaults in policy.rs). */
const LOCAL_AREAS: ReadonlySet<string> = new Set([
  "secrets", "vscode", "extensions", "lsp", "claudeEngine", "computer", "jarvis", "node",
]);

/** Explicit privileged methods of policy.rs (local, admin + step-up, dangerous, worker, admin-only reads). */
const PRIVILEGED_METHODS: ReadonlySet<string> = new Set([
  "approvals.resolve", "audit.list", "claudeCode.loginInTerminal", "claudeCode.openInTerminal",
  "claudeCode.setBinaryPath", "codex.install", "codex.login", "codex.loginCancel", "codex.logout",
  "codex.openInTerminal", "deploy.rollback", "deploy.start", "detective.approveMerge", "detective.setSettings",
  "devices.approve", "devices.revoke", "devices.startPairing", "emergency.reset", "engines.setConfig",
  "environments.delete", "environments.update", "files.delete", "files.openExternal", "jobs.drain", "jobs.offer",
  "merge.execute", "monitor.sourceAdd", "monitor.sourceRemove", "nodes.enroll", "nodes.power", "nodes.revoke",
  "projects.create", "projects.delete", "providers.clearCredential", "providers.create", "providers.delete",
  "providers.setCredential", "providers.update", "remote.enable", "settings.update", "snapshots.delete",
  "snapshots.restoreFile", "snapshots.rollbackTask", "snapshots.rollbackWorkspace", "sync.configure",
  "sync.rotateKeys", "tasks.delete", "vcs.clone", "vcs.deleteBranch", "vcs.discard", "vcs.merge",
  "vcs.removeWorktree", "voice.bargeFeed", "voice.bargeStart", "voice.bargeStop", "voice.cancelDownload",
  "voice.downloadModel", "voice.removeModel", "voice.setEngineKey",
]);

/** Classifies a method for module permission checks. */
export const classifyModuleMethod: MethodClassifier = (method) => {
  const area = method.slice(0, Math.max(0, method.indexOf(".")));
  if (LOCAL_AREAS.has(area) || PRIVILEGED_METHODS.has(method)) return "denied";
  return isBindableMethod(method) ? "read" : "write";
};
