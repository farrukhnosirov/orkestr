//! Manager tools for agent internet access and rework (ADR-0059).
//!
//! * `request_network_access` — proposes a change of a project's agent
//!   internet access policy as an approval card; the policy changes **only**
//!   when the user approves it (applied as the approving user, audited).
//! * `rework_task` — sends a task that waits for review (or was tested /
//!   failed) back for rework with a note, optionally starting an agent on it.

use orkestr_domain::{
    Actor, ApprovalStatus, Capability, NetworkAccessMode, NetworkPolicy, ProjectId, RiskLevel, TaskActor, TaskId,
    TaskStatus,
};
use orkestr_protocol::methods::tasks::TaskPatch;
use orkestr_providers::ToolSpec;
use orkestr_security::permissions::network::{normalize_policy, SETTINGS_PATH};
use orkestr_security::ApprovalRequest;
use serde_json::{json, Value};

use crate::service::Inner;
use crate::tools::{ToolOutcome, TurnCtx};
use crate::util::{cap, one_line, role_name};

/// `request_network_access`.
pub const REQUEST_NETWORK_ACCESS: &str = "request_network_access";
/// `rework_task`.
pub const REWORK_TASK: &str = "rework_task";

/// Manager system prompt lines describing the real setting (never guess).
pub const PROMPT_LINES: &str =
    "Agent internet access is a per-project setting decided by Orkestr, not by the agents' tools: \
Off (default: agents cannot use the web), Ask (each new domain needs the user's approval), Allowlist (only listed \
domains such as github.com or *.githubusercontent.com) or All (public websites). The user changes it in \
Settings → Security & permissions → Agent internet access. When agents' web requests are denied and the work needs the \
web, call request_network_access (it shows the user an approval card and changes the setting only if they approve) — \
never suggest editing the Claude Code settings in ~/.claude or other tool settings files, they cannot override Orkestr. After the user \
approves, re-run the blocked work with rework_task.\n\
A task waiting for review (or one that came back unsatisfactory) can be sent back for rework with rework_task and a \
note of what to fix; pass a role to start an agent on it right away.\n";

/// Tool specs.
#[must_use]
pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: REQUEST_NETWORK_ACCESS.into(),
            description: format!(
                "Ask the user to change this project's agent internet access ({SETTINGS_PATH}). Shows an approval \
                 card and waits; the setting changes only if the user approves. Give domains (e.g. github.com, \
                 *.githubusercontent.com) for an allowlist, or a mode. Listed domains are added to the current list."
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "mode": {"type": "string", "enum": ["Ask", "Allowlist", "All", "Off"], "description": "Requested mode (default: keep Ask / Allowlist / All, Allowlist when the project is Off)"},
                    "domains": {"type": "array", "items": {"type": "string"}, "maxItems": 50, "description": "Hosts to allow, e.g. github.com, *.githubusercontent.com"},
                    "reason": {"type": "string", "description": "Why the agents need it (shown to the user)"},
                    "project_id": {"type": "string", "description": "Project (default: the current one)"}
                },
                "required": ["reason"],
                "additionalProperties": false
            }),
        },
        ToolSpec {
            name: REWORK_TASK.into(),
            description:
                "Send a task that is waiting for review (Review / Testing) or failed back for rework: the note \
                          is added to the task description for the next agent, the task becomes Ready again. With a \
                          role, an agent is started on it at once (the same approval rules as spawn_agent)."
                    .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "task_id": {"type": "string"},
                    "note": {"type": "string", "description": "What to fix or redo"},
                    "role": {"type": "string", "description": "Start an agent with this role (e.g. Researcher, Backend)"}
                },
                "required": ["task_id", "note"],
                "additionalProperties": false
            }),
        },
    ]
}

fn arg<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn parse_mode(s: &str) -> Option<NetworkAccessMode> {
    match s.to_ascii_lowercase().as_str() {
        "off" => Some(NetworkAccessMode::Off),
        "ask" => Some(NetworkAccessMode::Ask),
        "allowlist" | "allow_list" | "allow-list" => Some(NetworkAccessMode::Allowlist),
        "all" => Some(NetworkAccessMode::All),
        _ => None,
    }
}

/// The policy a request proposes (current domains plus the requested ones).
pub fn proposed_policy(
    current: &NetworkPolicy,
    mode: Option<NetworkAccessMode>,
    domains: &[String],
) -> Result<NetworkPolicy, String> {
    if mode.is_none() && domains.is_empty() {
        return Err("give a mode or at least one domain".into());
    }
    let mode = mode.unwrap_or(match current.mode {
        NetworkAccessMode::Off => NetworkAccessMode::Allowlist,
        m => m,
    });
    let mut all = current.domains.clone();
    all.extend(domains.iter().cloned());
    normalize_policy(NetworkPolicy { mode, domains: all })
}

fn describe(p: &NetworkPolicy) -> String {
    if p.domains.is_empty() {
        format!("{:?}", p.mode)
    } else {
        format!("{:?} ({})", p.mode, p.domains.join(", "))
    }
}

impl Inner {
    pub(crate) async fn request_network_access_tool(&self, ctx: &TurnCtx, args: &Value) -> ToolOutcome {
        let sec = &self.deps.security;
        if sec.emergency.flags().all_stopped {
            return ToolOutcome::err("Stop All AI is active");
        }
        let project = match arg(args, "project_id") {
            None => ctx.project.clone(),
            Some(id) => match ProjectId::parse(id) {
                Ok(pid) if pid == ctx.project.id => ctx.project.clone(),
                Ok(pid) => match self.deps.projects.get(pid).await {
                    Ok(Some(p)) => p,
                    _ => return ToolOutcome::err(format!("project {id} not found")),
                },
                Err(_) => return ToolOutcome::err("project_id must be a project id"),
            },
        };
        let mode = match arg(args, "mode") {
            None => None,
            Some(m) => match parse_mode(m) {
                Some(m) => Some(m),
                None => return ToolOutcome::err("mode must be one of Off, Ask, Allowlist, All"),
            },
        };
        let domains: Vec<String> = args
            .get("domains")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).take(50).map(|s| cap(s, 260)).collect())
            .unwrap_or_default();
        let reason = cap(arg(args, "reason").unwrap_or("the AI Manager asks for internet access for the agents"), 1000);
        let current = sec.permissions.network_policy(project.id);
        let proposed = match proposed_policy(&current, mode, &domains) {
            Ok(p) => p,
            Err(e) => return ToolOutcome::err(e),
        };
        if proposed == current {
            return ToolOutcome::ok(
                format!("Agent internet access of \"{}\" is already {}.", project.name, describe(&current)),
                "already in effect",
            );
        }
        let risk = match proposed.mode {
            NetworkAccessMode::All => RiskLevel::High,
            _ => RiskLevel::Medium,
        };
        let mut req = ApprovalRequest::new(
            Capability::Network,
            cap(&format!("Change agent internet access of \"{}\" to {}", project.name, describe(&proposed)), 300),
            reason.clone(),
            risk,
        );
        req.project_id = Some(project.id);
        req.command_preview = Some(format!(
            "Agent internet access: {} → {}\nReason: {reason}\nRequested by the AI Manager; nothing changes unless you approve.",
            describe(&current),
            describe(&proposed)
        ));
        let (approval, status) =
            match sec.approvals.request_and_wait(req, self.deps.config.approval_timeout, &ctx.cancel).await {
                Ok(r) => r,
                Err(e) => return ToolOutcome::err(format!("approval failed: {e}")),
            };
        let resolved = sec.approvals.get(approval.id).await.ok().flatten();
        let note = resolved
            .as_ref()
            .and_then(|a| a.resolution_note.clone())
            .map(|n| format!(" Note: {n}"))
            .unwrap_or_default();
        match status {
            ApprovalStatus::Approved => {
                // Applied as the user who approved it (agents and the Manager never can).
                let by = resolved.and_then(|a| a.resolved_by).unwrap_or_else(|| sec.user());
                if !matches!(by, Actor::User(_) | Actor::RemoteDevice(_)) {
                    return ToolOutcome::err("the approval was not resolved by the user");
                }
                match sec.permissions.set_network_policy(project.id, proposed.clone(), Some(&reason), by).await {
                    Ok(p) => ToolOutcome::ok(
                        format!(
                            "The user approved. Agent internet access of \"{}\" is now {}.{note} Agents check it on \
                             every request; CLI agents (Claude Code) pick up their web tools when they start — re-run \
                             blocked work with rework_task.",
                            project.name,
                            describe(&p)
                        ),
                        format!("internet access {}", describe(&p)),
                    ),
                    Err(e) => ToolOutcome::err(format!("the setting could not be applied: {e}")),
                }
            }
            ApprovalStatus::Rejected => ToolOutcome::ok(
                format!("The user rejected the change; agent internet access stays {}.{note}", describe(&current)),
                "rejected",
            ),
            s => ToolOutcome::ok(format!("No decision ({s:?}); nothing changed."), format!("{s:?}")),
        }
    }

    pub(crate) async fn rework_task_tool(&self, ctx: &TurnCtx, args: &Value) -> ToolOutcome {
        let Some(task_id) = arg(args, "task_id").and_then(|s| TaskId::parse(s).ok()) else {
            return ToolOutcome::err("task_id must be a task id");
        };
        let Some(note) = arg(args, "note").map(|n| cap(n, 4_000)) else { return ToolOutcome::err("note is required") };
        let task = match self.deps.tasks.get(task_id).await {
            Ok(t) if t.project_id == ctx.project.id => t,
            Ok(_) => return ToolOutcome::err("the task belongs to another project"),
            Err(e) => return ToolOutcome::err(e.to_string()),
        };
        if !matches!(
            task.status,
            TaskStatus::Review | TaskStatus::Testing | TaskStatus::Failed | TaskStatus::Interrupted
        ) {
            return ToolOutcome::err(format!(
                "only tasks in Review, Testing, Failed or Interrupted can be sent back for rework (task is {:?})",
                task.status
            ));
        }
        if task.agent_id.is_some_and(|a| self.deps.agents.is_live(a)) {
            return ToolOutcome::err("an agent is still working on this task; stop it first (stop_agent)");
        }
        let role = arg(args, "role").map(|r| crate::plan::parse_role(r).unwrap_or(orkestr_domain::AgentRole::Backend));
        let summary = format!("Send \"{}\" back for rework", one_line(&task.title, 80));
        if let Err(e) = self.gate(ctx, &summary, Some(note.clone())).await {
            return ToolOutcome::err(e);
        }
        // The note reaches the next agent through the task description.
        let description = format!("{}\n\n## Rework requested by the AI Manager\n{note}", task.description.trim_end());
        let patch = TaskPatch { description: Some(cap(&description, 20_000)), ..TaskPatch::default() };
        if let Err(e) = self.deps.tasks.update(task.id, None, patch).await {
            return ToolOutcome::err(format!("could not add the note: {e}"));
        }
        if matches!(task.status, TaskStatus::Review | TaskStatus::Testing) {
            let reason = cap(&format!("sent back for rework: {}", one_line(&note, 200)), 400);
            if let Err(e) =
                self.deps.tasks.transition(task.id, TaskStatus::Failed, TaskActor::Manager, Some(reason), None).await
            {
                return ToolOutcome::err(format!("could not send the task back: {e}"));
            }
        }
        let Some(role) = role else {
            return match self.deps.tasks.retry(task.id, TaskActor::Manager).await {
                Ok(c) => ToolOutcome::ok(
                    format!(
                        "\"{}\" is back to {:?} with the rework note. Start an agent with spawn_agent when ready.",
                        task.title, c.task.status
                    ),
                    "sent back for rework",
                ),
                Err(e) => ToolOutcome::err(format!("could not reopen the task: {e}")),
            };
        };
        // `spawn` reopens a Failed task itself.
        match self.spawn_on_task(ctx, task.id, &role).await {
            Ok(msg) => {
                ToolOutcome::ok(format!("Sent back for rework. {msg}"), format!("rework by {}", role_name(&role)))
            }
            Err(e) => ToolOutcome::err(format!("the task was sent back for rework, but no agent started: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposals_merge_domains_and_pick_a_sensible_mode() {
        let off = NetworkPolicy::default();
        let p = proposed_policy(&off, None, &["GitHub.com".into(), "*.githubusercontent.com".into()]).unwrap();
        assert_eq!(p.mode, NetworkAccessMode::Allowlist);
        assert_eq!(p.domains, vec!["github.com".to_owned(), "*.githubusercontent.com".to_owned()]);
        let more = proposed_policy(&p, None, &["go2rtc.org".into(), "github.com".into()]).unwrap();
        assert_eq!(more.domains.len(), 3);
        assert_eq!(more.mode, NetworkAccessMode::Allowlist);
        assert_eq!(proposed_policy(&p, Some(NetworkAccessMode::All), &[]).unwrap().mode, NetworkAccessMode::All);
        assert!(proposed_policy(&off, None, &[]).is_err());
        assert!(proposed_policy(&off, None, &["a.*.b".into()]).is_err());
        assert_eq!(parse_mode("ALLOWLIST"), Some(NetworkAccessMode::Allowlist));
        assert_eq!(parse_mode("nope"), None);
        let names: Vec<String> = specs().into_iter().map(|s| s.name).collect();
        assert_eq!(names, vec![REQUEST_NETWORK_ACCESS.to_owned(), REWORK_TASK.to_owned()]);
    }
}
