//! The subscription-CLI engines (Claude Code, Codex) as capabilities other
//! modules use (Orkestr 2.0, stage 3).
//!
//! The `claudeCode` and `codex` modules live in their own crates
//! (`orkestr-mod-claude-code`, `orkestr-mod-codex`); neither the core nor
//! another module depends on them. While a module runs it publishes its
//! engine in the typed service map ([`ClaudeEngineHandle`],
//! [`CodexEngineHandle`]); the parallel engines of `codex` (`engines.*`) and
//! cursor mode of `computer` find them by type and treat a missing one as
//! "module turned off" ([`MODULE_OFF`]).
//!
//! Also here: what both engines share without a module dependency — the
//! `engines.json` file (`claudeEngine.setModel` keeps its Claude model in
//! step), routing helpers and the Dangerous Action Guard assessment of CLI
//! tool requests (both panels' permission policies).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use orkestr_domain::{Capability, ModelRef, ProviderId};
use orkestr_protocol::methods::claude_code::{ClaudeCodeStatus, ClaudePlanUsage, ClaudeRisk, ClaudeRiskLevel};
use orkestr_protocol::methods::claude_engine::ClaudeEngineStatus;
use orkestr_protocol::methods::codex::{CodexStatus, EnginesConfig};
use orkestr_security::{Action, DangerClass, Security, ShellKind};
use serde_json::Value;

use crate::services::Services;

/// Catalogue id of the Claude Code module.
pub const CLAUDE_MODULE: &str = "claudeCode";
/// Catalogue id of the Codex module.
pub const CODEX_MODULE: &str = "codex";
/// Status `reason` / detail when the engine's module is turned off.
pub const MODULE_OFF: &str = "moduleOff";
/// Role of templates mirroring Claude Code agents (also a routing purpose).
pub const CLAUDE_ROLE: &str = "Claude Code";
/// Role of the built-in Codex agent templates (also a routing purpose).
pub const CODEX_ROLE: &str = "Codex";
/// Configuration file of the parallel engines (inside the data dir).
pub const ENGINES_FILE: &str = "engines.json";

/// Claude Code as other modules see it (published by `claudeCode`).
#[async_trait]
pub trait ClaudeEngine: Send + Sync {
    /// The CLI (binary, login, live sessions); cached unless `refresh`.
    async fn cli_status(&self, refresh: bool) -> ClaudeCodeStatus;
    /// The binary found by the last status check (no new check).
    fn cached_binary(&self) -> Option<PathBuf>;
    /// The engine (`claudeEngine.status`; registers the provider when possible).
    async fn engine_status(&self, refresh: bool) -> ClaudeEngineStatus;
    /// Registers (or re-points) the Claude Code provider. `Err` = why not.
    async fn ensure_provider(&self, refresh: bool) -> Result<ProviderId, String>;
    /// Plan limits (cached; a short probe process otherwise).
    async fn plan_usage(&self) -> ClaudePlanUsage;
}

/// The published Claude Code engine (`ServiceMap` key).
#[derive(Clone)]
pub struct ClaudeEngineHandle(pub Arc<dyn ClaudeEngine>);

impl std::fmt::Debug for ClaudeEngineHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClaudeEngineHandle")
    }
}

/// Codex as other modules see it (published by `codex`).
#[async_trait]
pub trait CodexEngine: Send + Sync {
    /// Status with the provider id (registering it once signed in).
    async fn status(&self, refresh: bool) -> CodexStatus;
    /// The binary to run (pinned path → Orkestr's installation → `PATH`).
    fn locate(&self) -> Option<PathBuf>;
}

/// The published Codex engine (`ServiceMap` key).
#[derive(Clone)]
pub struct CodexEngineHandle(pub Arc<dyn CodexEngine>);

impl std::fmt::Debug for CodexEngineHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CodexEngineHandle")
    }
}

/// The running Claude Code engine (`None` while the module is off).
#[must_use]
pub fn claude(services: &Services) -> Option<Arc<dyn ClaudeEngine>> {
    services.module_service::<ClaudeEngineHandle>().map(|h| Arc::clone(&h.0))
}

/// The running Codex engine (`None` while the module is off).
#[must_use]
pub fn codex(services: &Services) -> Option<Arc<dyn CodexEngine>> {
    services.module_service::<CodexEngineHandle>().map(|h| Arc::clone(&h.0))
}

/// "Module `id` is turned off" (status reasons of a missing engine).
#[must_use]
pub fn module_off(id: &str) -> String {
    format!("the `{id}` module is turned off (Settings → Modules)")
}

// ---------------------------------------------------------------------------
// engines.json (parallel engines, ADR-0047)
// ---------------------------------------------------------------------------

/// Loads the parallel-engines configuration (defaults when missing).
#[must_use]
pub fn load_engines(data_dir: &Path) -> EnginesConfig {
    std::fs::read_to_string(data_dir.join(ENGINES_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Saves the parallel-engines configuration (atomic rename).
///
/// # Errors
/// The file cannot be written.
pub fn save_engines(data_dir: &Path, cfg: &EnginesConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let path = data_dir.join(ENGINES_FILE);
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot save the engines settings: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("cannot save the engines settings: {e}"))
}

/// Puts `model` first in a (model, fallbacks) pair, keeping the previous
/// model as the first fallback (pure; tested).
pub fn promote(current: &mut ModelRef, fallback: &mut Vec<ModelRef>, model: &ModelRef) {
    if current != model {
        let old = std::mem::replace(current, model.clone());
        if old.provider_id != model.provider_id && !fallback.contains(&old) {
            fallback.insert(0, old);
        }
    }
    fallback.retain(|m| m != model);
    fallback.truncate(8);
}

// ---------------------------------------------------------------------------
// Tool requests of the CLIs through the Dangerous Action Guard
// ---------------------------------------------------------------------------

fn risk_of(class: DangerClass) -> Option<ClaudeRisk> {
    match class {
        DangerClass::Safe => None,
        DangerClass::Dangerous { category, reason } => {
            Some(ClaudeRisk { level: ClaudeRiskLevel::Dangerous, category, reason })
        }
        DangerClass::Forbidden { category, reason } => {
            Some(ClaudeRisk { level: ClaudeRiskLevel::Forbidden, category, reason })
        }
    }
}

/// The first string field of `input` among `keys`.
#[must_use]
pub fn str_field<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| input.get(*k).and_then(Value::as_str))
}

/// Capability a CLI tool exercises (audit).
#[must_use]
pub fn tool_capability(tool: &str) -> Capability {
    match tool {
        "Bash" | "PowerShell" | "BashOutput" | "KillShell" | "KillBash" => Capability::Terminal,
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => Capability::Write,
        "WebFetch" | "WebSearch" => Capability::Network,
        _ => Capability::Read,
    }
}

/// Classifies one tool request with the guard (pure; tested).
#[must_use]
pub fn assess_tool(security: &Security, cwd: &Path, tool: &str, input: &Value) -> Option<ClaudeRisk> {
    let guard = &security.guard;
    let class = match tool {
        "Bash" => str_field(input, &["command"]).map(|c| guard.classify_in(c, ShellKind::Bash, Some(cwd))),
        "PowerShell" => str_field(input, &["command"]).map(|c| guard.classify_in(c, ShellKind::PowerShell, Some(cwd))),
        "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => str_field(input, &["file_path", "notebook_path"])
            .map(|p| guard.classify_action(&Action::WriteFile { path: p.to_owned() })),
        "Read" => {
            str_field(input, &["file_path"]).map(|p| guard.classify_action(&Action::ReadFile { path: p.to_owned() }))
        }
        _ => None,
    };
    class.and_then(risk_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promote_keeps_the_old_model_as_fallback() {
        let a = ModelRef { provider_id: ProviderId::new(), model: "a".into() };
        let b = ModelRef { provider_id: ProviderId::new(), model: "b".into() };
        let mut cur = a.clone();
        let mut fb = vec![b.clone()];
        promote(&mut cur, &mut fb, &b);
        assert_eq!(cur, b);
        assert_eq!(fb, vec![a]);
    }

    #[test]
    fn engines_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = load_engines(dir.path());
        cfg.claude_model = "opus".into();
        save_engines(dir.path(), &cfg).unwrap();
        assert_eq!(load_engines(dir.path()).claude_model, "opus");
    }
}
