//! One agent run: an isolated tokio task with its own cancellation token
//! (registered in the `EmergencyController`), its own worktree, conversation
//! state and budget/turn/time limits (§64 "no fake agents").
//!
//! Chat-style providers go through the tool loop below; official CLI coding
//! agents (Claude Code / Codex) are supervised by [`crate::cli`].

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::StreamExt;
use orkestr_domain::{
    now, Actor, AgentInstance, AgentState, AgentTemplate, ApprovalId, ApprovalMode, ApprovalStatus, Capability,
    Execution, ExecutionStatus, ModelRef, Project, QualityGate, RiskLevel, SnapshotReason, Task, TaskActor, TaskResult,
    TaskSnapshotPhase, TaskStatus, ToolCall, ToolCallId, ToolCallStatus, UsageRecord, UsageRecordId, UsageSummary,
};
use orkestr_protocol::event::{
    AgentStartedPayload, AgentStateChangedPayload, AgentStoppedPayload, AgentUpdatedPayload, BudgetThresholdPayload,
    EventKind, MessageDeltaPayload, MessageRole, StopReason as WireStopReason, ToolCallFinishedPayload,
    ToolCallStartedPayload,
};
use orkestr_protocol::methods::agents::{AgentStopMode, HandoffDecision, HandoffReason, HandoffTestState};
use orkestr_protocol::NewEvent;
use orkestr_providers::{
    ChatEvent, ChatMessage, ChatRequest, HandoffContext, HandoffHook, ToolCallPart, ToolChoice, ToolSpec, Usage,
};
use orkestr_security::{ApprovalRequest, CheckContext, Decision, PermissionEngine};
use orkestr_task_engine::AgentRunUpdate;
use orkestr_terminal::{RunRequest, ShellSpec, TerminalError, TerminalOwner};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::deps::RuntimeDeps;
use crate::handoff::{self, HandoffInput, Progress};
use crate::state::check_transition;
use crate::store::AgentStore;
use crate::tools::external::{ExternalToolDecl, ToolCallCtx, EXTERNAL_TOOL_PREFIX};
use crate::tools::{self, descriptor, one_line, truncate_middle, ToolClass, ToolEnv, ToolOutput};

/// Outer wall-clock cap of one plugin tool call (the plugin host enforces the plugin's own limits).
const EXTERNAL_TOOL_TIMEOUT: Duration = Duration::from_secs(120);

/// Reason recorded on the task's move to `Interrupted` when the user stopped
/// the agent: restart recovery never resumes such a task on its own.
pub const USER_STOP_REASON: &str = "stopped by the user";

/// Why a run was asked to stop (absent ⇒ emergency stop).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopCause {
    /// `agents.stop`.
    User(AgentStopMode),
    /// Core shutdown.
    Shutdown,
    /// Wall-clock limit.
    Timeout,
}

/// Shared control block of a live run.
#[derive(Debug)]
pub struct RunControl {
    /// The agent token (child of the project token in the emergency registry).
    pub cancel: CancellationToken,
    cause: Mutex<Option<StopCause>>,
    /// Pause flag (`agents.pause` / `agents.resume`).
    pub paused: tokio::sync::watch::Sender<bool>,
    /// Becomes true when the run has fully finished.
    pub finished: tokio::sync::watch::Sender<bool>,
}

impl RunControl {
    /// New control block.
    #[must_use]
    pub fn new(cancel: CancellationToken) -> Self {
        Self {
            cancel,
            cause: Mutex::new(None),
            paused: tokio::sync::watch::channel(false).0,
            finished: tokio::sync::watch::channel(false).0,
        }
    }

    /// Records the cause (first wins) and cancels the run.
    pub fn request_stop(&self, cause: StopCause) {
        {
            let mut c = self.cause.lock();
            if c.is_none() {
                *c = Some(cause);
            }
        }
        self.cancel.cancel();
    }

    /// The recorded cause.
    #[must_use]
    pub fn cause(&self) -> Option<StopCause> {
        *self.cause.lock()
    }

    /// Sets the pause flag. Uses `send_replace`: a plain `send` is a no-op
    /// while nobody is subscribed, so the flag would be lost.
    pub fn set_paused(&self, paused: bool) {
        self.paused.send_replace(paused);
    }

    /// Marks the run fully finished (kept even with no subscriber yet).
    pub fn mark_finished(&self) {
        self.finished.send_replace(true);
    }
}

/// `submit_result` arguments.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SubmitResult {
    /// Status.
    #[serde(default)]
    pub status: SubmitStatus,
    /// Summary.
    pub summary: String,
    /// Files changed.
    #[serde(default)]
    pub files_changed: Vec<String>,
    /// Tests run.
    #[serde(default)]
    pub tests_run: Vec<TestRun>,
    /// Open issues.
    #[serde(default)]
    pub open_issues: Vec<String>,
}

/// Status of a submitted result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubmitStatus {
    /// Finished.
    #[default]
    Done,
    /// Partially done (needs review).
    Partial,
    /// Blocked.
    Blocked,
    /// Failed.
    Failed,
}

/// A test run reported in `submit_result`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TestRun {
    /// Command.
    pub command: String,
    /// Passed.
    #[serde(default)]
    pub passed: Option<bool>,
    /// Summary.
    #[serde(default)]
    pub summary: Option<String>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// `submit_result` (explicit or implicit).
    Submitted(SubmitResult),
    /// Unrecoverable error.
    Failed(String),
    /// Turn / budget / time limit.
    Limit {
        /// `max_turns`, `time_limit`, `run_budget_exceeded` (the caller's
        /// cost cap), `budget_exceeded` (template limits),
        /// `project_budget_exceeded` (cost-engine budgets). Stored on the
        /// task result as `stopCode`.
        code: &'static str,
        /// Human message.
        message: String,
    },
    /// The token was cancelled (see [`RunControl::cause`]).
    Cancelled,
}

enum ToolExec {
    Result { content: String, is_error: bool },
    Submitted(SubmitResult),
    Cancelled,
}

pub(crate) enum ApprovalOutcome {
    Approved(Option<String>),
    Rejected(Option<String>),
    Expired,
    Cancelled,
}

/// Classifies a command line: build/test/lint/typecheck commands are `Verify`.
#[must_use]
pub fn classify_command(command: &str) -> ToolClass {
    let c = command.to_ascii_lowercase();
    let verify = [
        "cargo test",
        "cargo build",
        "cargo check",
        "cargo clippy",
        "cargo fmt --check",
        "cargo nextest",
        "npm test",
        "npm run test",
        "npm run build",
        "npm run lint",
        "npm run typecheck",
        "pnpm test",
        "yarn test",
        "npx vitest",
        "npx jest",
        "vitest",
        "jest",
        "tsc",
        "eslint",
        "pytest",
        "python -m pytest",
        "go test",
        "go build",
        "go vet",
        "dotnet test",
        "dotnet build",
        "mvn test",
        "gradle test",
        "./gradlew test",
        "make test",
        "ruff",
        "mypy",
    ];
    if verify.iter().any(|v| c.trim_start().starts_with(v)) {
        ToolClass::Verify
    } else {
        ToolClass::Mutate
    }
}

fn redact(text: &str) -> String {
    orkestr_security::redact::redact(text)
}

/// A running agent.
pub struct Run {
    /// Services.
    pub deps: Arc<RuntimeDeps>,
    /// Persistence.
    pub store: AgentStore,
    /// Control block.
    pub control: Arc<RunControl>,
    /// The instance (owned by this run while it is live).
    pub agent: AgentInstance,
    /// Template snapshot.
    pub template: AgentTemplate,
    /// Project.
    pub project: Project,
    /// Task (refreshed after transitions).
    pub task: Task,
    /// Models to try (head first).
    pub chain: Vec<ModelRef>,
    /// The head is an official CLI coding agent.
    pub cli: bool,
    /// Tool environment.
    pub env: ToolEnv,
    /// Effective approval mode at spawn.
    pub approval_mode: ApprovalMode,
    /// Tools offered to the model.
    pub tools: Vec<String>,
    /// Progress (shared with the fallback hook).
    pub progress: Arc<Mutex<Progress>>,
    /// Execution record.
    pub execution: Execution,
    /// Usage of this run.
    pub run_usage: UsageSummary,
    /// Extra instructions after the task header (pipeline fix attempts).
    pub briefing: Option<String>,
    /// A quality-pipeline fix attempt: a `done` result goes to `Testing` so
    /// the pipeline checks it (never straight to `Completed`).
    pub fix_loop: bool,
    /// Cost cap handed in by the caller at spawn (the Manager's share of the
    /// run budget) — tells a run-budget stop from a template-budget stop.
    pub spawn_cost_cap: Option<f64>,
    /// Usage not yet written to the task (a failed per-call write).
    pending_usage: UsageSummary,
    /// The estimate of the call in flight, held against the cost engine's
    /// budgets until its usage is recorded (parallel agents see it).
    budget_hold: Option<orkestr_cost::BudgetReservation>,
    checkpoint_taken: bool,
    /// The task's `Before` checkpoint of this run (shared-workspace change
    /// attribution of commands).
    before_checkpoint: Option<orkestr_domain::SnapshotId>,
    budget_warned: bool,
    /// The "model has no known price" warning was emitted for this run.
    unpriced_warned: bool,
    budget_note: Option<String>,
    /// The provider error that ended the last CLI attempt (usage-limit
    /// fallback, [`Run::cli_limit_fallback`]).
    pub(crate) cli_error: Option<orkestr_providers::ProviderError>,
    started: Instant,
}

impl Run {
    /// Creates a run (nothing happens until [`Run::drive`]).
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        deps: Arc<RuntimeDeps>,
        store: AgentStore,
        control: Arc<RunControl>,
        agent: AgentInstance,
        template: AgentTemplate,
        project: Project,
        task: Task,
        chain: Vec<ModelRef>,
        cli: bool,
        env: ToolEnv,
        approval_mode: ApprovalMode,
        tools: Vec<String>,
    ) -> Self {
        let execution = Execution {
            id: env.execution_id,
            task_id: task.id,
            agent_id: agent.id,
            attempt: task.attempts.saturating_add(1),
            status: ExecutionStatus::Running,
            model: agent.model.clone(),
            usage: UsageSummary::default(),
            summary: None,
            error: None,
            started_at: now(),
            finished_at: None,
        };
        Self {
            deps,
            store,
            control,
            agent,
            template,
            project,
            task,
            chain,
            cli,
            env,
            approval_mode,
            tools,
            progress: Arc::new(Mutex::new(Progress::default())),
            execution,
            run_usage: UsageSummary::default(),
            briefing: None,
            fix_loop: false,
            spawn_cost_cap: None,
            pending_usage: UsageSummary::default(),
            budget_hold: None,
            checkpoint_taken: false,
            before_checkpoint: None,
            budget_warned: false,
            unpriced_warned: false,
            budget_note: None,
            cli_error: None,
            started: Instant::now(),
        }
    }

    // ------------------------------------------------------------------
    // state / events
    // ------------------------------------------------------------------

    async fn publish(&self, kind: EventKind) {
        let ev = NewEvent::new(kind).project(self.agent.project_id).task(self.task.id).agent(self.agent.id);
        self.deps.publish(ev).await;
    }

    /// Emits what a [`orkestr_security::StreamRedactor`] still holds back
    /// (before the message's `done` event).
    pub(crate) async fn publish_stream_end(&self, message_id: &str, live: &mut orkestr_security::StreamRedactor) {
        let rest = live.flush();
        if rest.is_empty() {
            return;
        }
        self.publish(EventKind::AgentMessage(MessageDeltaPayload {
            agent_id: Some(self.agent.id),
            message_id: message_id.to_owned(),
            role: MessageRole::Assistant,
            delta: rest,
            done: false,
        }))
        .await;
    }

    /// Persists the agent and publishes `AgentUpdated`.
    pub async fn persist(&mut self) {
        self.agent.last_activity_at = Some(now());
        if let Err(e) = self.store.save(&self.agent).await {
            tracing::error!(agent_id = %self.agent.id, error = %e, "failed to persist agent");
        }
        self.publish(EventKind::AgentUpdated(AgentUpdatedPayload { agent: self.agent.clone() })).await;
    }

    /// Transitions the agent state (validated by the state machine).
    pub async fn set_state(&mut self, to: AgentState, activity: Option<String>) {
        let from = self.agent.state;
        if let Err(e) = check_transition(from, to) {
            tracing::warn!(agent_id = %self.agent.id, error = %e, "ignored invalid agent transition");
            return;
        }
        self.agent.activity.clone_from(&activity);
        if from == to {
            self.persist().await;
            return;
        }
        self.agent.state = to;
        self.persist().await;
        self.publish(EventKind::AgentStateChanged(AgentStateChangedPayload {
            agent_id: self.agent.id,
            from,
            to,
            activity,
        }))
        .await;
        tracing::debug!(agent_id = %self.agent.id, ?from, ?to, "agent state");
    }

    /// Reaches `to` from any state, passing through `Thinking` when the
    /// direct edge does not exist (e.g. `Waiting → Completed`).
    async fn force_state(&mut self, to: AgentState, activity: Option<String>) {
        if !crate::state::can_transition(self.agent.state, to) {
            if self.agent.state == AgentState::Idle {
                self.set_state(AgentState::Listening, None).await;
            }
            if crate::state::can_transition(self.agent.state, AgentState::Thinking) {
                self.set_state(AgentState::Thinking, None).await;
            }
        }
        self.set_state(to, activity).await;
    }

    async fn task_to(&mut self, to: TaskStatus, reason: &str) -> bool {
        if self.task.status == to {
            return true;
        }
        match self
            .deps
            .tasks
            .transition(self.task.id, to, TaskActor::Agent(self.agent.id), Some(reason.to_owned()), None)
            .await
        {
            Ok(change) => {
                self.task = change.task;
                true
            }
            Err(e) => {
                tracing::warn!(task_id = %self.task.id, ?to, error = %e, "agent could not transition its task");
                if let Ok(t) = self.deps.tasks.get(self.task.id).await {
                    self.task = t;
                }
                false
            }
        }
    }

    async fn message(&mut self, role: MessageRole, text: &str, calls: &[ToolCallId]) -> String {
        let id = uuid::Uuid::now_v7().to_string();
        let text = redact(&truncate_middle(text, 64_000));
        if let Err(e) = self.store.add_message(&id, self.agent.id, Some(self.execution.id), role, &text, calls).await {
            tracing::warn!(error = %e, "failed to persist agent message");
        }
        id
    }

    /// A system line in the transcript, also streamed.
    async fn note(&mut self, text: &str) {
        let id = self.message(MessageRole::System, text, &[]).await;
        self.publish(EventKind::AgentMessage(MessageDeltaPayload {
            agent_id: Some(self.agent.id),
            message_id: id,
            role: MessageRole::System,
            delta: redact(text),
            done: true,
        }))
        .await;
    }

    pub(crate) fn check_ctx(&self) -> CheckContext {
        CheckContext {
            project_id: Some(self.agent.project_id),
            agent_id: Some(self.agent.id),
            task_id: Some(self.task.id),
            approval_mode: self.approval_mode,
            worktree_root: self.env.root.clone(),
            protected_environment: false,
        }
    }

    // ------------------------------------------------------------------
    // lifecycle
    // ------------------------------------------------------------------

    /// Runs to completion (start → loop → finish).
    pub async fn drive(mut self) {
        let control = Arc::clone(&self.control);
        let limit = self
            .agent
            .budget
            .as_ref()
            .and_then(|b| b.max_duration_secs)
            .map_or(self.deps.config.default_max_wall_clock, Duration::from_secs);
        let outcome = {
            let fut = self.work();
            tokio::pin!(fut);
            tokio::select! {
                o = &mut fut => o,
                () = tokio::time::sleep(limit) => {
                    control.request_stop(StopCause::Timeout);
                    fut.await
                }
            }
        };
        self.finish(outcome).await;
        control.mark_finished();
    }

    async fn work(&mut self) -> Outcome {
        if let Err(o) = self.start().await {
            return o;
        }
        while self.cli {
            self.cli_error = None;
            let outcome = crate::cli::run_cli(self).await;
            match self.cli_limit_fallback().await {
                Some(true) => {}
                Some(false) => self.cli = false,
                None => return outcome,
            }
        }
        self.chat_loop().await
    }

    /// A CLI coding agent (Claude Code subscription, Codex) failed with a
    /// failover-worthy error (usage limit, rate limit, quota, auth, CLI
    /// missing / crashed, network, 5xx — `orkestr_providers::classify`,
    /// ADR-0051): the task continues on the next model of the agent's chain
    /// (template fallback models, then the AI source priority), with a
    /// structured handoff — the same chain and handoff the chat executor uses.
    /// `Some(true)` = the next model is a CLI agent too, `Some(false)` = a
    /// chat model, `None` = no fallback (the outcome stands).
    async fn cli_limit_fallback(&mut self) -> Option<bool> {
        let error = self.cli_error.take()?;
        if self.control.cancel.is_cancelled() {
            return None;
        }
        let from = self.head_model()?;
        let models = Arc::clone(&self.deps.models);
        // Cooldown / limit window / health of the failed source.
        models.observe(&from, &orkestr_providers::AttemptOutcome::Failure(error.clone()));
        let to = next_after_cli_failure(&self.chain, &from, &error, |m| {
            models.provider(m.provider_id).is_some_and(|i| i.enabled)
        })?;
        let to_cli = models.provider(to.provider_id).is_some_and(|i| i.is_cli_agent());
        let progress = self.progress.lock().clone();
        let h = handoff::build(&HandoffInput {
            agent: &self.agent,
            task: &self.task,
            reason: HandoffReason::ProviderFallback,
            to_model: Some(to.clone()),
            progress: &progress,
            note: Some(format!("{} stopped ({}): {error}", from.model, orkestr_providers::classify(&error).slug())),
            turns_left: self.agent.max_turns.saturating_sub(self.agent.turns_used),
            cost_left: None,
        });
        if let Err(e) = self.store.add_handoff(self.agent.id, &h).await {
            tracing::warn!(error = %e, "could not persist the usage-limit handoff");
        }
        if let Some(pos) = self.chain.iter().position(|m| *m == to) {
            self.chain.drain(..pos);
        }
        if !to_cli {
            // The chat executor cannot drive CLI agents.
            self.chain.retain(|m| models.provider(m.provider_id).is_some_and(|i| !i.is_cli_agent()));
            self.agent.execution_style = Some("chat".into());
        }
        self.agent.model = Some(to.clone());
        self.execution.model = Some(to.clone());
        self.persist().await;
        let _ = self
            .deps
            .tasks
            .record_agent_run(self.task.id, AgentRunUpdate { model: Some(to.clone()), ..Default::default() })
            .await;
        let reason = orkestr_providers::classify(&error).slug().to_owned();
        models.record_failover(&from, &to, &reason);
        self.publish(EventKind::ProviderFallback(orkestr_protocol::event::ProviderFallbackPayload {
            from: from.clone(),
            to: to.clone(),
            reason: reason.clone(),
            from_name: models.provider_name(from.provider_id),
            to_name: models.provider_name(to.provider_id),
        }))
        .await;
        self.note(&format!(
            "Provider fallback: {} → {} ({reason}). A structured handoff was created.",
            from.model, to.model
        ))
        .await;
        Some(to_cli)
    }

    async fn start(&mut self) -> Result<(), Outcome> {
        self.agent.started_at = Some(now());
        self.agent.execution_id = Some(self.execution.id);
        self.set_state(AgentState::Listening, Some("Reading the task".into())).await;
        self.publish(EventKind::AgentStarted(AgentStartedPayload {
            agent_id: self.agent.id,
            task_id: Some(self.task.id),
        }))
        .await;
        if let Err(e) = self.store.save_execution(&self.execution).await {
            return Err(Outcome::Failed(format!("could not record the execution: {e}")));
        }
        if self.task.status != TaskStatus::Running && !self.task_to(TaskStatus::Running, "agent_started").await {
            return Err(Outcome::Failed(format!(
                "the task could not be started (it is {:?}); it must be Ready",
                self.task.status
            )));
        }
        let model = self.agent.model.as_ref().map_or_else(|| "?".to_owned(), |m| m.model.clone());
        let place = self.agent.worktree.as_ref().map_or_else(
            || "no workspace".to_owned(),
            |w| {
                if w.branch.is_empty() {
                    w.path.clone()
                } else {
                    format!("{} ({})", w.path, w.branch)
                }
            },
        );
        self.note(&format!("Started on “{}” with {model} — {place}.", self.task.title)).await;
        Ok(())
    }

    /// Waits while paused. Returns false when cancelled meanwhile.
    pub async fn wait_if_paused(&mut self) -> bool {
        let mut rx = self.control.paused.subscribe();
        if !*rx.borrow() {
            return !self.control.cancel.is_cancelled();
        }
        self.set_state(AgentState::Waiting, Some("Paused by the user".into())).await;
        self.task_to(TaskStatus::Waiting, "agent_paused").await;
        let cancelled = loop {
            if !*rx.borrow() {
                break false;
            }
            tokio::select! {
                r = rx.changed() => if r.is_err() { break false },
                () = self.control.cancel.cancelled() => break true,
            }
        };
        if cancelled {
            return false;
        }
        self.task_to(TaskStatus::Running, "agent_resumed").await;
        self.set_state(AgentState::Thinking, Some("Resumed".into())).await;
        true
    }

    // ------------------------------------------------------------------
    // budget / usage
    // ------------------------------------------------------------------

    fn head_model(&self) -> Option<ModelRef> {
        self.agent.model.clone().or_else(|| self.chain.first().cloned())
    }

    /// Pre-flight budget check (agent limits + cost engine budgets).
    pub async fn check_budget(&mut self, est_input_tokens: u64) -> Result<(), Outcome> {
        let usage = self.agent.usage;
        let model = self.head_model();
        if let Some(m) = &model {
            self.warn_if_unpriced(m).await;
        }
        let estimate = model
            .as_ref()
            .and_then(|m| crate::gateway::metered_pricing(self.deps.models.as_ref(), m))
            .map_or(0.0, |p| {
                orkestr_providers::pricing::preflight_estimate(
                    &p,
                    est_input_tokens,
                    u64::from(self.deps.config.max_output_tokens),
                )
            });
        if let Some(b) = self.agent.budget.clone() {
            if let Some(max) = b.max_tokens {
                if usage.total_tokens() >= max {
                    return Err(Outcome::Limit {
                        code: "budget_exceeded",
                        message: format!("token budget exhausted ({} of {max} tokens used)", usage.total_tokens()),
                    });
                }
                self.maybe_warn("tokens", usage.total_tokens() as f64, max as f64, b.warn_at).await;
            }
            if let Some(max) = b.max_cost_usd {
                if cost_budget_exhausted(usage.cost_usd, estimate, max) {
                    // The binding cap is the caller's (run budget share) when
                    // it is not looser than the effective one.
                    let run_cap = self.spawn_cost_cap.is_some_and(|c| c <= max + 1e-9);
                    return Err(Outcome::Limit {
                        code: if run_cap { "run_budget_exceeded" } else { "budget_exceeded" },
                        message: format!("cost budget exhausted (${:.4} spent of ${max:.2})", usage.cost_usd),
                    });
                }
                self.maybe_warn("cost", usage.cost_usd, max, b.warn_at).await;
            }
        }
        let ctx = orkestr_cost::BudgetContext {
            project_id: Some(self.agent.project_id),
            task_id: Some(self.task.id),
            provider_id: model.as_ref().map(|m| m.provider_id),
            agent_id: Some(self.agent.id),
        };
        // The previous call's hold (if its usage was never recorded) ends here.
        self.budget_hold = None;
        match self.deps.cost.reserve(ctx, estimate).await {
            Ok((r, _)) if r.outcome == orkestr_protocol::methods::cost::BudgetOutcome::Exceeded => {
                return Err(Outcome::Limit {
                    code: "project_budget_exceeded",
                    message: "a project/global spending budget would be exceeded".into(),
                });
            }
            Ok((_, hold)) => self.budget_hold = hold,
            Err(e) => tracing::warn!(error = %e, "budget check failed; continuing"),
        }
        Ok(())
    }

    /// Budget rule (§22, provider spec §8): spend is never silently counted as
    /// $0. When the model bills per token (or its billing is unknown) but has
    /// no known price, cost budgets — the agent's cap and project/global
    /// budgets — cannot be enforced from estimates; only token, turn and time
    /// limits (and a provider-reported cost) apply. Warned once per run.
    async fn warn_if_unpriced(&mut self, model: &ModelRef) {
        if self.unpriced_warned || orkestr_providers::pricing_for(&model.model).is_some() {
            return;
        }
        let billed = self.deps.models.adapter(model.provider_id).is_some_and(|a| {
            matches!(
                a.descriptor().cost_model,
                orkestr_providers::CostModelKind::PerToken | orkestr_providers::CostModelKind::Unknown
            )
        });
        if !billed {
            return;
        }
        self.unpriced_warned = true;
        let cap = self.agent.budget.as_ref().and_then(|b| b.max_cost_usd);
        tracing::warn!(model = %model.model, ?cap, agent_id = %self.agent.id, "model price unknown; cost budgets cannot be enforced");
        self.publish(EventKind::Log(orkestr_protocol::event::LogPayload {
            level: orkestr_protocol::event::LogLevel::Warn,
            target: "orkestr_agent_runtime::budget".into(),
            message: format!(
                "The price of model {} is unknown: its spend is counted only when the provider reports it, so cost budgets cannot be enforced for it (token, turn and time limits still apply).",
                model.model
            ),
            fields: json!({ "model": model.model, "providerId": model.provider_id, "maxCostUsd": cap, "code": "model_price_unknown" }),
        }))
        .await;
    }

    async fn maybe_warn(&mut self, what: &str, spent: f64, limit: f64, warn_at: f64) {
        if self.budget_warned || limit <= 0.0 {
            return;
        }
        let fraction = spent / limit;
        if fraction >= warn_at {
            self.budget_warned = true;
            let left = self.agent.max_turns.saturating_sub(self.agent.turns_used);
            self.budget_note = Some(format!(
                "Budget notice: {:.0}% of your {what} budget is used and {left} turns remain — prioritise finishing and call submit_result.",
                fraction * 100.0
            ));
            if what == "cost" {
                self.publish(EventKind::BudgetThreshold(BudgetThresholdPayload {
                    scope: format!("agent:{}", self.agent.id),
                    spent_usd: spent,
                    limit_usd: limit,
                    fraction,
                }))
                .await;
            }
        }
    }

    /// Records one call's usage: cost engine + agent + run totals.
    pub async fn record_usage(&mut self, model: &ModelRef, usage: Usage, latency_ms: Option<u64>, success: bool) {
        // Spend only: a subscription CLI's reported cost is API-equivalent
        // and never counts against budgets, caps or the run's spend.
        let priced = crate::gateway::call_cost(self.deps.models.as_ref(), model, &usage);
        let cost = priced.spend_usd;
        let rec = UsageRecord {
            id: UsageRecordId::new(),
            ts: now(),
            provider_id: model.provider_id,
            model: model.model.clone(),
            project_id: Some(self.agent.project_id),
            task_id: Some(self.task.id),
            agent_id: Some(self.agent.id),
            execution_id: Some(self.execution.id),
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cached_input_tokens: usage.cached_input_tokens,
            reasoning_tokens: usage.reasoning_tokens,
            cost_usd: cost,
            api_equivalent_usd: priced.api_equivalent_usd,
            estimated: usage.estimated || usage.reported_cost_usd.is_none(),
            latency_ms,
            success,
        };
        if let Err(e) = self.deps.cost.ingest(&rec).await {
            tracing::warn!(error = %e, "usage ingest failed");
        }
        // The actual spend is recorded: release the call's estimate.
        self.budget_hold = None;
        let s = UsageSummary { input_tokens: usage.input_tokens, output_tokens: usage.output_tokens, cost_usd: cost };
        self.agent.usage.add(&s);
        self.run_usage.add(&s);
        self.execution.usage.add(&s);
        // The task's usage is the run-level spend ledger the Manager reads
        // while agents work (shared run budget): written per call, not only
        // when the agent ends.
        self.pending_usage.add(&s);
        let delta = self.pending_usage;
        match self
            .deps
            .tasks
            .record_agent_run(self.task.id, AgentRunUpdate { usage_delta: Some(delta), ..AgentRunUpdate::default() })
            .await
        {
            Ok(_) => self.pending_usage = UsageSummary::default(),
            Err(e) => tracing::warn!(error = %e, "could not record usage on the task; retried later"),
        }
    }

    // ------------------------------------------------------------------
    // chat tool loop
    // ------------------------------------------------------------------

    fn tool_specs(&self) -> Vec<ToolSpec> {
        let mut specs: Vec<ToolSpec> = self
            .tools
            .iter()
            .filter_map(|n| descriptor(n))
            .map(|d| ToolSpec { name: d.name.into(), description: d.description.into(), parameters: d.input_schema })
            .collect();
        // Plugin tools (Phase 7, ADR-0034): enabled `Tool` plugins of this project.
        for d in self.external_tools() {
            if !specs.iter().any(|s| s.name == d.name) {
                specs.push(ToolSpec { name: d.name, description: d.description, parameters: d.input_schema });
            }
        }
        specs
    }

    /// External (plugin) tools currently offered to this agent.
    fn external_tools(&self) -> Vec<ExternalToolDecl> {
        self.deps.config.external_tools.get().map(|e| e.list(&self.agent.project_id)).unwrap_or_default()
    }

    /// Executes an external (plugin) tool call: schema validation, the agent's
    /// own permission check for the declared capability, then the plugin host
    /// (which enforces the plugin's grants).
    async fn execute_external(
        &mut self,
        decl: ExternalToolDecl,
        args: &Value,
        mut call: ToolCall,
        started: Instant,
    ) -> ToolExec {
        let name = decl.name.clone();
        if let Some(cap) = decl.capability {
            call.capability = cap;
        }
        if let Err(e) = tools::schema::validate(&decl.input_schema, args) {
            let msg = format!("invalid arguments: {e}");
            self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        }
        if let Some(cap) = decl.capability {
            let resource = orkestr_security::Resource::Other { value: name.clone() };
            if let Some(exec) = self.authorize(cap, &resource, &name, &mut call, started).await {
                return exec;
            }
        }
        let Some(ext) = self.deps.config.external_tools.get() else {
            let msg = format!("tool `{name}` is no longer available");
            self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        };
        self.class_state(ToolClass::Inspect, &name).await;
        let cancel = self.control.cancel.child_token();
        let ctx = ToolCallCtx {
            project_id: self.agent.project_id,
            agent_id: self.agent.id,
            task_id: Some(self.task.id),
            cancel: cancel.clone(),
        };
        let result = tokio::select! {
            r = ext.call(&name, args.clone(), ctx) => Some(r),
            () = self.control.cancel.cancelled() => None,
            () = tokio::time::sleep(EXTERNAL_TOOL_TIMEOUT) => Some(Err(format!("tool timed out after {}s", EXTERNAL_TOOL_TIMEOUT.as_secs()))),
        };
        cancel.cancel();
        let exec = match result {
            None => {
                self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                return ToolExec::Cancelled;
            }
            Some(Ok(v)) => {
                let content = serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string());
                let summary = format!("{name}: {}", one_line(&content, 120));
                self.finish_call(&mut call, ToolCallStatus::Succeeded, &summary, Some(&content), started).await;
                ToolExec::Result { content: self.result_text(&content), is_error: false }
            }
            Some(Err(e)) => {
                self.finish_call(&mut call, ToolCallStatus::Failed, &e, Some(&e), started).await;
                ToolExec::Result { content: format!("error: {e}"), is_error: true }
            }
        };
        self.set_state(AgentState::Thinking, None).await;
        exec
    }

    #[allow(clippy::too_many_lines)]
    async fn chat_loop(&mut self) -> Outcome {
        let mut system = crate::prompt::system_prompt(
            &self.template,
            &self.project,
            &self.task,
            &self.agent,
            &self.tools,
            &self.deps.config.ui_language.get(),
        );
        if self.tools.iter().any(|t| t == "web_fetch") {
            system.push_str(&crate::prompt::network_note(&self.deps, self.agent.project_id, false));
        }
        let previous = self.store.latest_task_handoff(self.task.id).await.ok().flatten().map(|h| handoff::render(&h));
        let initial = crate::prompt::initial_message(
            &self.deps,
            &self.template,
            &self.project,
            &self.task,
            self.env.root.as_deref(),
            previous,
        )
        .await;
        let initial = crate::prompt::with_briefing(initial, self.briefing.as_deref());
        self.message(MessageRole::User, &initial, &[]).await;
        let mut messages = vec![ChatMessage::user(initial)];
        let specs = self.tool_specs();
        let mut nudged = false;
        loop {
            if self.control.cancel.is_cancelled() || !self.wait_if_paused().await {
                return Outcome::Cancelled;
            }
            if self.agent.turns_used >= self.agent.max_turns {
                return Outcome::Limit {
                    code: "max_turns",
                    message: format!("turn limit of {} reached without submit_result", self.agent.max_turns),
                };
            }
            // Keep the conversation inside the model's context window: older
            // tool results / long replies are compacted (the system prompt,
            // the task message and the recent turns stay), so the provider
            // neither drops the task silently nor refuses the request.
            if let Some(window) = self.head_model().and_then(|m| self.deps.models.context_window(&m)) {
                let reserve = u64::from(self.deps.config.max_output_tokens)
                    + u64::try_from((system.len() + serde_json::to_string(&specs).map_or(0, |s| s.len())) / 4)
                        .unwrap_or(u64::MAX);
                let budget_tokens = u64::from(window).saturating_sub(reserve);
                let budget_chars = usize::try_from(budget_tokens.saturating_mul(4) * 9 / 10).unwrap_or(usize::MAX);
                let n = compact_history(&mut messages, budget_chars, KEEP_RECENT_MESSAGES);
                if n > 0 {
                    tracing::info!(agent_id = %self.agent.id, compacted = n, window, "agent history compacted to the context window");
                }
            }
            let mut req = ChatRequest::new(self.head_model().map(|m| m.model).unwrap_or_default(), messages.clone());
            req.system = Some(match &self.budget_note {
                Some(n) => format!("{system}\n\n{n}"),
                None => system.clone(),
            });
            req.tools = specs.clone();
            req.tool_choice = ToolChoice::Auto;
            req.max_output_tokens = Some(self.deps.config.max_output_tokens);
            if let Err(o) = self.check_budget(u64::try_from(req.prompt_chars() / 4).unwrap_or(u64::MAX)).await {
                return o;
            }
            self.set_state(AgentState::Thinking, Some("Waiting for the model".into())).await;

            let hook: Arc<dyn HandoffHook> = Arc::new(FallbackHook {
                deps: Arc::clone(&self.deps),
                store: self.store.clone(),
                agent: self.agent.clone(),
                task: self.task.clone(),
                progress: Arc::clone(&self.progress),
                turns_left: self.agent.max_turns.saturating_sub(self.agent.turns_used),
            });
            let chain = self.chain.clone();
            let mut stream = self.deps.models.chat(chain, req, Some(hook), self.control.cancel.child_token());
            let started = Instant::now();
            let mut first: Option<u64> = None;
            let mut message_id = uuid::Uuid::now_v7().to_string();
            let mut text = String::new();
            let mut live = orkestr_security::StreamRedactor::new();
            let mut calls: Vec<ToolCallPart> = Vec::new();
            let mut usage: Option<Usage> = None;
            let mut model = self.head_model().unwrap_or_else(|| self.chain[0].clone());
            let mut ended = false;
            while let Some(ev) = stream.next().await {
                first.get_or_insert_with(|| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX));
                match ev {
                    ChatEvent::TextDelta(t) => {
                        text.push_str(&t);
                        // Redacted over the stream, not per chunk: a secret
                        // split across chunks would pass a per-chunk check.
                        let delta = live.push(&t);
                        if !delta.is_empty() {
                            self.publish(EventKind::AgentMessage(MessageDeltaPayload {
                                agent_id: Some(self.agent.id),
                                message_id: message_id.clone(),
                                role: MessageRole::Assistant,
                                delta,
                                done: false,
                            }))
                            .await;
                        }
                    }
                    ChatEvent::ToolCall { id, name, arguments } => calls.push(ToolCallPart { id, name, arguments }),
                    ChatEvent::Usage(u) => usage = Some(u),
                    ChatEvent::Switched { from, to, reason } => {
                        // The failed attempt's output is discarded by the executor.
                        if let Some(u) = usage.take() {
                            self.record_usage(&from, u, first, false).await;
                        }
                        self.publish_stream_end(&message_id, &mut live).await;
                        self.publish(EventKind::AgentMessage(MessageDeltaPayload {
                            agent_id: Some(self.agent.id),
                            message_id: message_id.clone(),
                            role: MessageRole::Assistant,
                            delta: String::new(),
                            done: true,
                        }))
                        .await;
                        message_id = uuid::Uuid::now_v7().to_string();
                        text.clear();
                        calls.clear();
                        self.agent.model = Some(to.clone());
                        self.execution.model = Some(to.clone());
                        // The rest of the task stays on the fallback model:
                        // the models before it in the chain just failed
                        // (limit, quota, outage), so later turns do not
                        // re-probe them with a new handoff each time.
                        if let Some(pos) = self.chain.iter().position(|m| *m == to) {
                            self.chain.drain(..pos);
                        }
                        model = to.clone();
                        self.persist().await;
                        let _ = self
                            .deps
                            .tasks
                            .record_agent_run(
                                self.task.id,
                                AgentRunUpdate { model: Some(to.clone()), ..Default::default() },
                            )
                            .await;
                        self.note(&format!(
                            "Provider fallback: {} → {} ({reason}). A structured handoff was created.",
                            from.model, to.model
                        ))
                        .await;
                    }
                    ChatEvent::Done { .. } => {
                        ended = true;
                        break;
                    }
                    ChatEvent::Error(e) => {
                        if let Some(u) = usage.take() {
                            self.record_usage(&model, u, first, false).await;
                        }
                        self.persist().await;
                        if self.control.cancel.is_cancelled() || e == orkestr_providers::ProviderError::Cancelled {
                            return Outcome::Cancelled;
                        }
                        return Outcome::Failed(format!("model call failed: {}", redact(&e.to_string())));
                    }
                }
            }
            if !ended {
                if self.control.cancel.is_cancelled() {
                    return Outcome::Cancelled;
                }
                return Outcome::Failed("the model stream ended unexpectedly".into());
            }
            self.publish_stream_end(&message_id, &mut live).await;
            self.publish(EventKind::AgentMessage(MessageDeltaPayload {
                agent_id: Some(self.agent.id),
                message_id: message_id.clone(),
                role: MessageRole::Assistant,
                delta: String::new(),
                done: true,
            }))
            .await;
            let u =
                usage.unwrap_or_else(|| Usage::estimate(messages.iter().map(|m| m.content.len()).sum(), text.len()));
            self.record_usage(&model, u, first, true).await;
            self.agent.turns_used += 1;
            if !text.trim().is_empty() {
                self.progress.lock().last_text = one_line(&text, 600);
            }
            let ids: Vec<ToolCallId> = calls.iter().map(|_| ToolCallId::new()).collect();
            // Persist the visible assistant text with its tool-call refs (no reasoning exists in ChatEvent).
            let mid = message_id.clone();
            let stored = redact(&truncate_middle(&text, 64_000));
            if let Err(e) = self
                .store
                .add_message(&mid, self.agent.id, Some(self.execution.id), MessageRole::Assistant, &stored, &ids)
                .await
            {
                tracing::warn!(error = %e, "failed to persist assistant message");
            }
            self.persist().await;
            messages.push(ChatMessage::assistant_tool_calls(text.clone(), calls.clone()));

            if calls.is_empty() {
                if nudged {
                    return Outcome::Submitted(SubmitResult {
                        status: SubmitStatus::Partial,
                        summary: if text.trim().is_empty() {
                            "The agent stopped without a result.".into()
                        } else {
                            text
                        },
                        files_changed: Vec::new(),
                        tests_run: Vec::new(),
                        open_issues: vec!["the agent finished without calling submit_result".into()],
                    });
                }
                nudged = true;
                let nudge = "You replied without calling a tool. Continue the task with the tools, or call submit_result now if you are finished or blocked.";
                self.message(MessageRole::System, nudge, &[]).await;
                messages.push(ChatMessage::user(nudge));
                continue;
            }
            for (call, id) in calls.into_iter().zip(ids) {
                match self.execute_call(&call, id).await {
                    ToolExec::Result { content, is_error } => {
                        messages.push(ChatMessage::tool_result(call.id.clone(), content, is_error));
                    }
                    ToolExec::Submitted(r) => return Outcome::Submitted(r),
                    ToolExec::Cancelled => return Outcome::Cancelled,
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // tool execution
    // ------------------------------------------------------------------

    async fn finish_call(
        &mut self,
        call: &mut ToolCall,
        status: ToolCallStatus,
        summary: &str,
        result: Option<&str>,
        started: Instant,
    ) {
        call.status = status;
        call.output_summary = Some(redact(&one_line(summary, 200)));
        call.finished_at = Some(now());
        let duration = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let preview = result.map(|r| redact(&truncate_middle(r, 8_000)));
        if let Err(e) = self.store.save_tool_call(call, preview.as_deref(), Some(duration)).await {
            tracing::warn!(error = %e, "failed to persist tool call");
        }
        self.publish(EventKind::ToolCallFinished(ToolCallFinishedPayload {
            tool_call_id: call.id,
            status,
            output_summary: call.output_summary.clone(),
            duration_ms: duration,
        }))
        .await;
    }

    fn result_text(&self, content: &str) -> String {
        redact(&truncate_middle(content, self.deps.config.tool_result_chars))
    }

    /// Asks the user and waits; the agent (and its task) are `Waiting` meanwhile.
    pub(crate) async fn await_approval(
        &mut self,
        id: ApprovalId,
        call: &mut ToolCall,
        activity: String,
    ) -> ApprovalOutcome {
        call.status = ToolCallStatus::AwaitingApproval;
        call.approval_id = Some(id);
        if let Err(e) = self.store.save_tool_call(call, None, None).await {
            tracing::warn!(error = %e, "failed to persist tool call");
        }
        // Task first: observers that see the agent `Waiting` see its task
        // `Waiting` too.
        self.task_to(TaskStatus::Waiting, "awaiting_approval").await;
        self.set_state(AgentState::Waiting, Some(activity)).await;
        let status =
            self.deps.security.approvals.wait(id, self.deps.config.approval_timeout, &self.control.cancel).await;
        let note = self.deps.security.approvals.get(id).await.ok().flatten().and_then(|a| a.resolution_note);
        if self.control.cancel.is_cancelled() {
            return ApprovalOutcome::Cancelled;
        }
        self.task_to(TaskStatus::Running, "approval_resolved").await;
        self.set_state(AgentState::Thinking, None).await;
        match status {
            Ok(ApprovalStatus::Approved) => ApprovalOutcome::Approved(note),
            Ok(ApprovalStatus::Rejected) => ApprovalOutcome::Rejected(note),
            Ok(ApprovalStatus::Cancelled) => ApprovalOutcome::Cancelled,
            Ok(ApprovalStatus::Expired | ApprovalStatus::Pending) => ApprovalOutcome::Expired,
            Err(e) => {
                tracing::warn!(error = %e, "approval wait failed");
                ApprovalOutcome::Expired
            }
        }
    }

    async fn class_state(&mut self, class: ToolClass, summary: &str) {
        let reviewer = matches!(
            self.agent.role,
            orkestr_domain::AgentRole::Reviewer | orkestr_domain::AgentRole::Security | orkestr_domain::AgentRole::Qa
        );
        let to = match class {
            ToolClass::Mutate => AgentState::Coding,
            ToolClass::Verify => AgentState::Testing,
            ToolClass::Inspect if reviewer => AgentState::Reviewing,
            _ => AgentState::Thinking,
        };
        self.set_state(to, Some(summary.to_owned())).await;
    }

    /// Takes the task's automatic `Before` checkpoint (once per run). `Err`
    /// carries the reason when the snapshot could not be taken (it is tried
    /// again before the next change); a run without a workspace (nothing to
    /// snapshot) or with the checkpoint already taken returns `Ok`.
    pub(crate) async fn checkpoint(&mut self) -> Result<(), String> {
        if self.checkpoint_taken || self.env.root.is_none() {
            return Ok(());
        }
        match tools::memory::snapshot(
            &self.env,
            format!("Before {} changes", self.agent.name),
            SnapshotReason::BeforeRiskyAction,
            Some(TaskSnapshotPhase::Before),
            None,
        )
        .await
        {
            Ok(s) => {
                self.checkpoint_taken = true;
                self.before_checkpoint = Some(s.id);
                self.progress.lock().snapshot_id = Some(s.id);
                self.note(&format!("Checkpoint {} taken before the first change.", s.id)).await;
                Ok(())
            }
            Err(e) => {
                tracing::warn!(agent_id = %self.agent.id, error = %e.message, "automatic checkpoint failed");
                self.note(&format!("Could not take the checkpoint before a change: {}", e.message)).await;
                Err(e.message)
            }
        }
    }

    /// In a workspace shared with other writers (no own branch): every path
    /// that differs from the task's `Before` checkpoint, with its current
    /// content hash (`None` = deleted). `None` in a dedicated worktree or
    /// before the checkpoint.
    async fn shared_workspace_state(&self) -> Option<std::collections::BTreeMap<String, Option<String>>> {
        if self.env.own_branch.is_some() {
            return None;
        }
        let id = self.before_checkpoint?;
        match self.deps.snapshots.diff(id, None).await {
            Ok(d) => Some(d.changes.into_iter().map(|c| (c.path, c.current_hash)).collect()),
            Err(e) => {
                tracing::warn!(agent_id = %self.agent.id, error = %e, "could not scan the shared workspace");
                None
            }
        }
    }

    /// Agent permission check of one tool call (Allow / Deny / Ask with
    /// approval). `Some` = stop with this result; `None` = proceed.
    async fn authorize(
        &mut self,
        cap: Capability,
        resource: &orkestr_security::Resource,
        name: &str,
        call: &mut ToolCall,
        started: Instant,
    ) -> Option<ToolExec> {
        let decision = self.deps.security.engine.check(&Actor::Agent(self.agent.id), cap, resource, &self.check_ctx());
        match decision {
            Decision::Allow => {}
            Decision::Deny(r) => {
                let msg = format!("denied: {}", r.message);
                self.finish_call(call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                self.progress.lock().step(format!("{name} denied"));
                return Some(ToolExec::Result { content: msg, is_error: true });
            }
            Decision::Ask(r) => {
                let mut req = ApprovalRequest::new(
                    cap,
                    format!("{} wants to {name} {}", self.agent.name, one_line(&resource.summary(), 120)),
                    r.message.clone(),
                    r.risk,
                );
                req.project_id = Some(self.agent.project_id);
                req.task_id = Some(self.task.id);
                req.agent_id = Some(self.agent.id);
                req.tool_call_id = Some(call.id);
                req.command_preview = Some(truncate_middle(&call.input.to_string(), 4_000));
                req.danger = r.danger;
                req.network_domain = network_domain(cap, resource);
                let approval = match self.deps.security.approvals.request(req).await {
                    Ok(a) => a,
                    Err(e) => {
                        let msg = format!("approval could not be requested: {e}");
                        self.finish_call(call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                        return Some(ToolExec::Result { content: msg, is_error: true });
                    }
                };
                match self.await_approval(approval.id, call, format!("Waiting for approval: {name}")).await {
                    ApprovalOutcome::Approved(_) => {}
                    ApprovalOutcome::Cancelled => {
                        self.finish_call(call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                        return Some(ToolExec::Cancelled);
                    }
                    ApprovalOutcome::Rejected(note) => {
                        let msg = format!(
                            "the user rejected this action{}",
                            note.map(|n| format!(": {n}")).unwrap_or_default()
                        );
                        self.finish_call(call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                        return Some(ToolExec::Result { content: msg, is_error: true });
                    }
                    ApprovalOutcome::Expired => {
                        let msg = "the approval expired without a decision".to_owned();
                        self.finish_call(call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                        return Some(ToolExec::Result { content: msg, is_error: true });
                    }
                }
            }
        }
        None
    }

    /// Executes one model tool call (validation → permission → execution).
    #[allow(clippy::too_many_lines)]
    async fn execute_call(&mut self, part: &ToolCallPart, id: ToolCallId) -> ToolExec {
        let started = Instant::now();
        let name = part.name.as_str();
        let desc = descriptor(name);
        let mut call = ToolCall {
            id,
            execution_id: self.execution.id,
            agent_id: self.agent.id,
            task_id: Some(self.task.id),
            tool: name.chars().take(64).collect(),
            capability: desc.as_ref().and_then(|d| d.capability).unwrap_or(Capability::Read),
            input: orkestr_security::redact::redact_json(&part.arguments),
            output_summary: None,
            status: ToolCallStatus::Running,
            approval_id: None,
            started_at: now(),
            finished_at: None,
        };
        if let Err(e) = self.store.save_tool_call(&call, None, None).await {
            tracing::warn!(error = %e, "failed to persist tool call");
        }
        self.publish(EventKind::ToolCallStarted(ToolCallStartedPayload { tool_call: call.clone() })).await;

        if desc.is_none() && name.starts_with(EXTERNAL_TOOL_PREFIX) {
            if let Some(decl) = self.external_tools().into_iter().find(|d| d.name == name) {
                return self.execute_external(decl, &part.arguments, call, started).await;
            }
        }
        let Some(desc) = desc.filter(|_| self.tools.iter().any(|t| t == name)) else {
            let msg = format!("tool `{name}` is not available to this agent. Available: {}", self.tools.join(", "));
            self.finish_call(&mut call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        };
        if let Err(e) = tools::schema::validate(&desc.input_schema, &part.arguments) {
            let msg = format!("invalid arguments: {e}");
            self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        }
        let args = &part.arguments;

        match name {
            "submit_result" => {
                return match serde_json::from_value::<SubmitResult>(args.clone()) {
                    Ok(r) => {
                        self.finish_call(&mut call, ToolCallStatus::Succeeded, &r.summary, Some(&r.summary), started)
                            .await;
                        ToolExec::Submitted(r)
                    }
                    Err(e) => {
                        let msg = format!("invalid submit_result: {e}");
                        self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
                        ToolExec::Result { content: msg, is_error: true }
                    }
                };
            }
            "ask_user" => return self.ask_user(args, call, started).await,
            "run_command" => return self.run_command(args, call, started).await,
            "web_fetch" => return self.web_fetch(args, call, started).await,
            _ => {}
        }

        // Permission check (actor = agent, confined to the agent root).
        match tools::permission_target(name, args) {
            Err(e) => {
                self.finish_call(&mut call, ToolCallStatus::Denied, &e.message, Some(&e.message), started).await;
                return ToolExec::Result { content: e.message, is_error: true };
            }
            Ok(None) => {}
            Ok(Some((cap, resource))) => {
                if let Some(exec) = self.authorize(cap, &resource, name, &mut call, started).await {
                    return exec;
                }
            }
        }

        if desc.class == ToolClass::Mutate {
            // No checkpoint, no change (ADR-0021, §25; the CLI path refuses
            // to start the same way): the task must stay undoable.
            if let Err(e) = self.checkpoint().await {
                let msg = no_checkpoint_message(&e);
                self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
                return ToolExec::Result { content: msg, is_error: true };
            }
        }
        let activity = format!("{name} {}", one_line(&resource_hint(args), 80)).trim().to_owned();
        self.class_state(desc.class, &activity).await;
        call.status = ToolCallStatus::Running;
        let env = self.env.clone();
        let cancel = self.control.cancel.clone();
        let result = tokio::select! {
            r = tools::execute(name, args, &env) => Some(r),
            () = cancel.cancelled() => None,
            () = tokio::time::sleep(desc.timeout) => Some(Err(tools::ToolError::new(format!("tool timed out after {}s", desc.timeout.as_secs())))),
        };
        let exec = match result {
            None => {
                self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                return ToolExec::Cancelled;
            }
            Some(Ok(out)) => {
                self.absorb(name, args, &out);
                self.finish_call(&mut call, ToolCallStatus::Succeeded, &out.summary, Some(&out.content), started).await;
                ToolExec::Result { content: self.result_text(&out.content), is_error: out.is_error }
            }
            Some(Err(e)) => {
                self.finish_call(&mut call, ToolCallStatus::Failed, &e.message, Some(&e.message), started).await;
                ToolExec::Result { content: format!("error: {}", e.message), is_error: true }
            }
        };
        self.set_state(AgentState::Thinking, None).await;
        exec
    }

    /// `web_fetch` (ADR-0059): every hop — the first URL and each redirect
    /// target — passes the permission check (the project's internet access
    /// policy, approvals in `Ask` mode) before it is fetched.
    async fn web_fetch(&mut self, args: &Value, mut call: ToolCall, started: Instant) -> ToolExec {
        let max_chars = args
            .get("max_chars")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(tools::web::DEFAULT_CHARS)
            .clamp(1_000, tools::web::MAX_CHARS);
        let mut url = args.get("url").and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let mut hops: Vec<String> = Vec::new();
        loop {
            if let Err(e) = tools::web::parse_url(&url) {
                self.finish_call(&mut call, ToolCallStatus::Failed, &e.message, Some(&e.message), started).await;
                return ToolExec::Result { content: format!("error: {}", e.message), is_error: true };
            }
            let resource = orkestr_security::Resource::Url { url: url.clone() };
            if let Some(exec) = self.authorize(Capability::Network, &resource, "web_fetch", &mut call, started).await {
                return exec;
            }
            let host = orkestr_security::permissions::network::url_host(&url).unwrap_or_default();
            self.class_state(ToolClass::Inspect, &format!("web_fetch {host}")).await;
            let cancel = self.control.cancel.clone();
            let step = tokio::select! {
                r = tools::web::fetch_once(&url) => r,
                () = cancel.cancelled() => {
                    self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                    return ToolExec::Cancelled;
                }
            };
            match step {
                Ok(tools::web::Step::Redirect(next)) => {
                    if hops.len() >= tools::web::MAX_REDIRECTS {
                        let msg = format!("too many redirects (more than {})", tools::web::MAX_REDIRECTS);
                        self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
                        return ToolExec::Result { content: format!("error: {msg}"), is_error: true };
                    }
                    hops.push(std::mem::replace(&mut url, next));
                }
                Ok(tools::web::Step::Page(page)) => {
                    let summary = format!("{} {} ({} KB)", page.status, host, page.bytes.div_ceil(1024));
                    let text = tools::web::render(&page, max_chars, &hops);
                    self.finish_call(&mut call, ToolCallStatus::Succeeded, &summary, Some(&text), started).await;
                    self.set_state(AgentState::Thinking, None).await;
                    // `render` bounds the text; redaction still applies.
                    return ToolExec::Result { content: redact(&text), is_error: page.status >= 400 };
                }
                Err(e) => {
                    self.finish_call(&mut call, ToolCallStatus::Failed, &e.message, Some(&e.message), started).await;
                    self.set_state(AgentState::Thinking, None).await;
                    return ToolExec::Result { content: format!("error: {}", e.message), is_error: true };
                }
            }
        }
    }

    fn absorb(&self, name: &str, args: &Value, out: &ToolOutput) {
        let mut p = self.progress.lock();
        for f in &out.files_changed {
            p.file(f);
        }
        if let Some(s) = out.snapshot_id {
            p.snapshot_id = Some(s);
        }
        if let Some((command, passed, summary)) = &out.test {
            p.test_state =
                Some(HandoffTestState { command: command.clone(), passed: *passed, summary: summary.clone() });
        }
        if name == "record_decision" {
            p.decisions.push(HandoffDecision {
                title: tools::opt_str(args, "title").unwrap_or_default().to_owned(),
                choice: tools::opt_str(args, "decision").unwrap_or_default().to_owned(),
                rationale_summary: tools::opt_str(args, "rationale_summary").map(str::to_owned),
            });
        }
        if matches!(
            name,
            "write_file" | "edit_file" | "git_commit" | "run_command" | "record_decision" | "record_memory"
        ) {
            p.step(out.summary.clone());
        }
    }

    async fn ask_user(&mut self, args: &Value, mut call: ToolCall, started: Instant) -> ToolExec {
        let question = tools::opt_str(args, "question").unwrap_or_default().trim().to_owned();
        if question.is_empty() {
            let msg = "`question` must not be empty".to_owned();
            self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        }
        let options = tools::opt_list(args, "options");
        let mut preview = question.clone();
        if !options.is_empty() {
            preview.push_str("\n\nOptions: ");
            preview.push_str(&options.join(" / "));
        }
        let mut req = ApprovalRequest::new(
            Capability::Read,
            format!("Question from {}", self.agent.name),
            format!("The agent asks: {}", one_line(&question, 300)),
            RiskLevel::Low,
        );
        req.project_id = Some(self.agent.project_id);
        req.task_id = Some(self.task.id);
        req.agent_id = Some(self.agent.id);
        req.tool_call_id = Some(call.id);
        req.command_preview = Some(preview);
        let approval = match self.deps.security.approvals.request(req).await {
            Ok(a) => a,
            Err(e) => {
                let msg = format!("could not ask the user: {e}");
                self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
                return ToolExec::Result { content: msg, is_error: true };
            }
        };
        let answer = match self.await_approval(approval.id, &mut call, "Waiting for the user's answer".into()).await {
            ApprovalOutcome::Cancelled => {
                self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                return ToolExec::Cancelled;
            }
            ApprovalOutcome::Approved(note) => {
                format!("The user answered YES / approved.{}", note.map(|n| format!(" Note: {n}")).unwrap_or_default())
            }
            ApprovalOutcome::Rejected(note) => {
                format!("The user answered NO / rejected.{}", note.map(|n| format!(" Note: {n}")).unwrap_or_default())
            }
            ApprovalOutcome::Expired => "The question expired without an answer. Decide conservatively.".into(),
        };
        self.finish_call(&mut call, ToolCallStatus::Succeeded, &answer, Some(&answer), started).await;
        ToolExec::Result { content: answer, is_error: false }
    }

    /// `run_command`: the terminal's security gate is the permission check
    /// (actor = agent); `Ask` → approval → the gate lets the same command
    /// through once.
    async fn run_command(&mut self, args: &Value, mut call: ToolCall, started: Instant) -> ToolExec {
        let command = tools::opt_str(args, "command").unwrap_or_default().trim().to_owned();
        let Some(root) = self.env.root.clone() else {
            let msg = "this agent has no workspace to run commands in".to_owned();
            self.finish_call(&mut call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        };
        if command.is_empty() {
            let msg = "`command` must not be empty".to_owned();
            self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
            return ToolExec::Result { content: msg, is_error: true };
        }
        let class = classify_command(&command);
        let cwd = tools::opt_str(args, "cwd").map(std::path::PathBuf::from);
        let timeout = tools::opt_u64(args, "timeout_secs")
            .map_or(self.deps.config.command_timeout, |s| Duration::from_secs(s.clamp(1, 1800)));
        let mut approved_once = false;
        loop {
            if class == ToolClass::Mutate {
                if let Err(e) = self.checkpoint().await {
                    let msg = no_checkpoint_message(&e);
                    self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
                    return ToolExec::Result { content: msg, is_error: true };
                }
            }
            self.class_state(class, &format!("$ {}", one_line(&command, 80))).await;
            // A changing command in a shared workspace reports no files: the
            // paths it changed are the difference across it, so the task's
            // rollback restores exactly those (and never other writers' work).
            let before = if class == ToolClass::Mutate { self.shared_workspace_state().await } else { None };
            let req = RunRequest {
                project_id: Some(self.agent.project_id),
                task_id: Some(self.task.id),
                root: Some(root.clone()),
                cwd: cwd.clone(),
                owner: TerminalOwner::Agent { agent_id: self.agent.id },
                shell: ShellSpec::Default,
                command: command.clone(),
                env: Vec::new(),
                timeout: Some(timeout),
                max_output: Some(256 * 1024),
                stream_to_view: Some(true),
            };
            match self.deps.terminals.run(req, self.control.cancel.child_token()).await {
                Ok(out) => {
                    if let Some(before) = before {
                        if let Some(after) = self.shared_workspace_state().await {
                            let mut p = self.progress.lock();
                            for path in before.keys().chain(after.keys()) {
                                if before.get(path) != after.get(path) {
                                    p.file(path);
                                }
                            }
                        }
                    }
                    if self.control.cancel.is_cancelled() {
                        self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                        return ToolExec::Cancelled;
                    }
                    let code = out.exit_code;
                    let ok = code == Some(0) && !out.timed_out;
                    let mut content = format!(
                        "exit code: {}{}\n",
                        code.map_or_else(|| "none".to_owned(), |c| c.to_string()),
                        if out.timed_out { " (timed out)" } else { "" }
                    );
                    if !out.stdout.trim().is_empty() {
                        content.push_str(&format!("--- stdout ---\n{}\n", out.stdout.trim_end()));
                    }
                    if !out.stderr.trim().is_empty() {
                        content.push_str(&format!("--- stderr ---\n{}\n", out.stderr.trim_end()));
                    }
                    if out.truncated {
                        content.push_str("(output truncated)\n");
                    }
                    let summary =
                        format!("`{}` → exit {}", one_line(&command, 60), code.map_or("?".into(), |c| c.to_string()));
                    {
                        let mut p = self.progress.lock();
                        if class == ToolClass::Verify {
                            p.test_state = Some(HandoffTestState {
                                command: command.clone(),
                                passed: ok,
                                summary: one_line(&summary, 200),
                            });
                        }
                        p.step(summary.clone());
                    }
                    let status = if ok { ToolCallStatus::Succeeded } else { ToolCallStatus::Failed };
                    self.finish_call(&mut call, status, &summary, Some(&content), started).await;
                    self.set_state(AgentState::Thinking, None).await;
                    return ToolExec::Result { content: self.result_text(&content), is_error: !ok };
                }
                Err(TerminalError::ApprovalRequired { reason, approval_id }) => {
                    let parsed = approval_id.as_deref().and_then(|s| s.parse::<ApprovalId>().ok());
                    let Some(id) = parsed.filter(|_| !approved_once) else {
                        let msg = format!("command needs approval but none could be obtained: {reason}");
                        self.finish_call(&mut call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                        return ToolExec::Result { content: msg, is_error: true };
                    };
                    match self
                        .await_approval(id, &mut call, format!("Waiting for approval: {}", one_line(&command, 60)))
                        .await
                    {
                        ApprovalOutcome::Approved(_) => {
                            approved_once = true;
                            self.note(&format!("Command approved: {}", one_line(&command, 120))).await;
                        }
                        ApprovalOutcome::Cancelled => {
                            self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                            return ToolExec::Cancelled;
                        }
                        ApprovalOutcome::Rejected(note) => {
                            let msg = format!(
                                "the user rejected the command{}",
                                note.map(|n| format!(": {n}")).unwrap_or_default()
                            );
                            self.finish_call(&mut call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                            self.set_state(AgentState::Thinking, None).await;
                            return ToolExec::Result { content: msg, is_error: true };
                        }
                        ApprovalOutcome::Expired => {
                            let msg = "the command approval expired".to_owned();
                            self.finish_call(&mut call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                            return ToolExec::Result { content: msg, is_error: true };
                        }
                    }
                }
                Err(TerminalError::Denied(reason)) => {
                    let msg = format!("denied: {reason}");
                    self.finish_call(&mut call, ToolCallStatus::Denied, &msg, Some(&msg), started).await;
                    self.set_state(AgentState::Thinking, None).await;
                    return ToolExec::Result { content: msg, is_error: true };
                }
                Err(e) => {
                    if self.control.cancel.is_cancelled() {
                        self.finish_call(&mut call, ToolCallStatus::Cancelled, "cancelled", None, started).await;
                        return ToolExec::Cancelled;
                    }
                    let msg = format!("command failed to run: {e}");
                    self.finish_call(&mut call, ToolCallStatus::Failed, &msg, Some(&msg), started).await;
                    self.set_state(AgentState::Thinking, None).await;
                    return ToolExec::Result { content: msg, is_error: true };
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // finish
    // ------------------------------------------------------------------

    #[allow(clippy::too_many_lines, clippy::type_complexity)]
    async fn finish(&mut self, outcome: Outcome) {
        let outcome = match (&outcome, self.control.cause()) {
            (Outcome::Cancelled, Some(StopCause::Timeout)) => Outcome::Limit {
                code: "time_limit",
                message: format!("wall-clock limit reached after {}s", self.started.elapsed().as_secs()),
            },
            _ => outcome,
        };
        let cause = self.control.cause();
        tracing::info!(agent_id = %self.agent.id, outcome = ?outcome_label(&outcome), ?cause, "agent run finished");

        // Snapshot the worktree when the agent ends with changes (§25): the
        // after-checkpoint that `snapshots.rollbackTask` pairs with the
        // automatic before-checkpoint, so every task with changes can be
        // rolled back — including tasks that finished successfully.
        // `checkpoint_taken` also covers runs that changed the workspace
        // without a reported file change (Mutate-class `run_command`s such as
        // `sed -i` / `npm install`, CLI agents): their Before checkpoint needs
        // its After pair or `rollbackTask` cannot restore the task.
        // The task's own file set is always recorded: in a workspace shared
        // with other writers (no own branch) a difference the task did not
        // report is then a conflict for rollback, never silently reverted
        // (another agent's or the user's work). A dedicated worktree ignores
        // it (every difference there is the task's).
        let own_files = self.progress.lock().files_changed.clone();
        if self.checkpoint_taken || !own_files.is_empty() {
            let label = if matches!(outcome, Outcome::Submitted(_)) { "finished" } else { "stopped" };
            match tools::memory::snapshot(
                &self.env,
                format!("{} {label}", self.agent.name),
                SnapshotReason::TaskCheckpoint,
                Some(TaskSnapshotPhase::After),
                Some(own_files.as_slice()),
            )
            .await
            {
                Ok(s) => self.progress.lock().snapshot_id = Some(s.id),
                Err(e) => tracing::warn!(error = %e.message, "stop snapshot failed"),
            }
        }

        let (state, reason, exec_status, handoff_reason, task_target, detail): (
            AgentState,
            WireStopReason,
            ExecutionStatus,
            HandoffReason,
            Option<(TaskStatus, String)>,
            Option<String>,
        ) = match &outcome {
            Outcome::Submitted(r) => {
                let gates = &self.template.quality_gates;
                let target = match r.status {
                    SubmitStatus::Done if self.fix_loop => TaskStatus::Testing,
                    SubmitStatus::Done if gates.is_empty() => TaskStatus::Completed,
                    SubmitStatus::Done if gates.contains(&QualityGate::Review) => TaskStatus::Review,
                    SubmitStatus::Done => TaskStatus::Testing,
                    SubmitStatus::Partial => TaskStatus::Review,
                    SubmitStatus::Blocked | SubmitStatus::Failed => TaskStatus::Failed,
                };
                let ok = matches!(r.status, SubmitStatus::Done | SubmitStatus::Partial);
                (
                    AgentState::Completed,
                    WireStopReason::Completed,
                    if ok { ExecutionStatus::Succeeded } else { ExecutionStatus::Failed },
                    HandoffReason::Completed,
                    Some((target, format!("agent_result_{:?}", r.status).to_lowercase())),
                    None,
                )
            }
            Outcome::Failed(m) => (
                AgentState::Error,
                WireStopReason::Error,
                ExecutionStatus::Failed,
                HandoffReason::Failed,
                Some((TaskStatus::Failed, format!("agent_error: {}", one_line(m, 300)))),
                Some(m.clone()),
            ),
            Outcome::Limit { code, message } => (
                AgentState::Error,
                WireStopReason::LimitReached,
                ExecutionStatus::Failed,
                HandoffReason::Stopped,
                Some((TaskStatus::Failed, format!("{code}: {}", one_line(message, 300)))),
                Some(format!("{code}: {message}")),
            ),
            Outcome::Cancelled => match cause {
                Some(StopCause::User(AgentStopMode::Interrupt)) => (
                    AgentState::Stopped,
                    WireStopReason::UserRequested,
                    ExecutionStatus::Cancelled,
                    HandoffReason::Stopped,
                    Some((TaskStatus::Interrupted, USER_STOP_REASON.into())),
                    Some(USER_STOP_REASON.into()),
                ),
                Some(StopCause::User(AgentStopMode::Cancel)) => (
                    AgentState::Stopped,
                    WireStopReason::UserRequested,
                    ExecutionStatus::Cancelled,
                    HandoffReason::Stopped,
                    Some((TaskStatus::Cancelled, "cancelled by the user".into())),
                    Some("stopped by the user (task cancelled)".into()),
                ),
                Some(StopCause::Shutdown) => (
                    AgentState::Stopped,
                    WireStopReason::Shutdown,
                    ExecutionStatus::Interrupted,
                    HandoffReason::Stopped,
                    None,
                    Some("the core is shutting down".into()),
                ),
                Some(StopCause::Timeout) | None => (
                    AgentState::Stopped,
                    WireStopReason::EmergencyStop,
                    ExecutionStatus::Cancelled,
                    HandoffReason::Stopped,
                    Some((TaskStatus::Cancelled, "EmergencyStop".into())),
                    Some("emergency stop".into()),
                ),
            },
        };

        // Another agent owns the task now (a concurrent spawn won the race):
        // this run must not move it or overwrite its result.
        let owns_task = match self.deps.tasks.get(self.task.id).await {
            Ok(t) => {
                let mine = t.agent_id.is_none_or(|a| a == self.agent.id);
                self.task = t;
                mine
            }
            Err(_) => true,
        };
        if !owns_task {
            tracing::warn!(agent_id = %self.agent.id, task_id = %self.task.id, "task is owned by another agent; leaving it untouched");
        }
        let task_target = task_target.filter(|_| owns_task);

        // Task outcome (through the task engine).
        if let Some((target, why)) = task_target {
            match target {
                TaskStatus::Interrupted => {
                    if self.task.status == TaskStatus::Waiting {
                        self.task_to(TaskStatus::Running, "agent_stopping").await;
                    }
                    self.task_to(TaskStatus::Interrupted, &why).await;
                }
                TaskStatus::Review | TaskStatus::Testing | TaskStatus::Completed => {
                    if self.task.status == TaskStatus::Waiting {
                        self.task_to(TaskStatus::Running, "agent_finishing").await;
                    }
                    self.task_to(target, &why).await;
                }
                other => {
                    if !matches!(self.task.status, TaskStatus::Completed | TaskStatus::Cancelled) {
                        self.task_to(other, &why).await;
                    }
                }
            }
        }

        let (files, result) = {
            let p = self.progress.lock();
            let mut files = p.files_changed.clone();
            let result = match &outcome {
                Outcome::Submitted(r) => {
                    for f in &r.files_changed {
                        if !files.contains(f) {
                            files.push(f.clone());
                        }
                    }
                    Some(TaskResult {
                        success: r.status == SubmitStatus::Done,
                        summary: redact(&r.summary),
                        stop_code: None,
                    })
                }
                Outcome::Failed(m) => Some(TaskResult { success: false, summary: redact(m), stop_code: None }),
                Outcome::Limit { code, message } => {
                    Some(TaskResult { success: false, summary: redact(message), stop_code: Some((*code).to_owned()) })
                }
                Outcome::Cancelled => None,
            };
            (files, result)
        };
        if let Outcome::Submitted(r) = &outcome {
            let mut p = self.progress.lock();
            p.open_issues.extend(r.open_issues.iter().cloned());
            if let Some(t) = r.tests_run.last() {
                p.test_state = Some(HandoffTestState {
                    command: t.command.clone(),
                    passed: t.passed.unwrap_or(false),
                    summary: t.summary.clone().unwrap_or_default(),
                });
            }
            p.last_text = one_line(&r.summary, 600);
        }
        if let Err(e) = self
            .deps
            .tasks
            .record_agent_run(
                self.task.id,
                AgentRunUpdate {
                    // Usage reached the task call by call (record_usage);
                    // only what could not be written then is left.
                    usage_delta: (self.pending_usage != UsageSummary::default())
                        .then(|| std::mem::take(&mut self.pending_usage)),
                    files_touched: if owns_task { files } else { Vec::new() },
                    result: result.filter(|_| owns_task),
                    ..AgentRunUpdate::default()
                },
            )
            .await
        {
            tracing::warn!(error = %e, "could not record the run on the task");
        }

        // Handoff.
        let h = {
            let p = self.progress.lock().clone();
            handoff::build(&HandoffInput {
                agent: &self.agent,
                task: &self.task,
                reason: handoff_reason,
                to_model: None,
                progress: &p,
                note: detail.clone(),
                turns_left: self.agent.max_turns.saturating_sub(self.agent.turns_used),
                cost_left: self
                    .agent
                    .budget
                    .as_ref()
                    .and_then(|b| b.max_cost_usd)
                    .map(|m| (m - self.agent.usage.cost_usd).max(0.0)),
            })
        };
        if let Err(e) = self.store.add_handoff(self.agent.id, &h).await {
            tracing::warn!(error = %e, "could not persist handoff");
        }

        // Execution.
        self.execution.status = exec_status;
        self.execution.finished_at = Some(now());
        self.execution.summary = match &outcome {
            Outcome::Submitted(r) => Some(redact(&truncate_middle(&r.summary, 4_000))),
            _ => None,
        };
        self.execution.error = detail.as_deref().filter(|_| exec_status != ExecutionStatus::Succeeded).map(redact);
        if let Err(e) = self.store.save_execution(&self.execution).await {
            tracing::warn!(error = %e, "could not persist execution");
        }

        // Agent-scoped permission rules from the template are removed.
        remove_agent_rules(&self.deps, self.agent.id).await;
        self.deps.security.emergency.unregister_agent(self.agent.id);

        // Final state + AgentStopped.
        self.agent.last_error = match (&outcome, &detail) {
            (Outcome::Failed(_) | Outcome::Limit { .. }, Some(d)) => Some(redact(d)),
            _ => None,
        };
        self.agent.stopped_at = Some(now());
        if let Outcome::Submitted(r) = &outcome {
            self.note(&format!("Result ({:?}): {}", r.status, one_line(&r.summary, 300))).await;
        } else if let Some(d) = &detail {
            self.note(&format!("Stopped: {d}")).await;
        }
        let activity = match &outcome {
            Outcome::Submitted(_) => Some("Finished".to_owned()),
            _ => detail.clone(),
        };
        self.force_state(state, activity).await;
        self.publish(EventKind::AgentStopped(AgentStoppedPayload {
            agent_id: self.agent.id,
            reason,
            detail: detail.map(|d| redact(&d)),
        }))
        .await;
    }
}

fn outcome_label(o: &Outcome) -> &'static str {
    match o {
        Outcome::Submitted(_) => "submitted",
        Outcome::Failed(_) => "failed",
        Outcome::Limit { code, .. } => code,
        Outcome::Cancelled => "cancelled",
    }
}

fn resource_hint(args: &Value) -> String {
    for k in ["path", "pattern", "message", "title", "label"] {
        if let Some(v) = args.get(k).and_then(Value::as_str) {
            return v.to_owned();
        }
    }
    String::new()
}

/// The host of a web request approval, so the user can allow the domain for
/// the project (ADR-0059).
pub(crate) fn network_domain(cap: Capability, resource: &orkestr_security::Resource) -> Option<String> {
    match (cap, resource) {
        (Capability::Network, orkestr_security::Resource::Url { url }) => {
            orkestr_security::permissions::network::url_host(url)
        }
        _ => None,
    }
}

/// Deletes the Agent-scope permission rules installed at spawn.
pub async fn remove_agent_rules(deps: &RuntimeDeps, agent: orkestr_domain::AgentId) {
    let filter = orkestr_security::permissions::RuleFilter { project_id: None, agent_id: Some(agent), task_id: None };
    let Ok(rules) = deps.security.permissions.list(&filter).await else { return };
    for r in rules {
        if matches!(r.rule.scope, orkestr_domain::PermissionScope::Agent { agent_id } if agent_id == agent) {
            if let Err(e) = deps.security.permissions.delete(&r.id, deps.security.user()).await {
                tracing::warn!(error = %e, "could not remove an agent permission rule");
            }
        }
    }
}

/// Builds and records a structured handoff before every provider switch
/// (§7, §57) and gives the next model the handoff in its system prompt.
struct FallbackHook {
    deps: Arc<RuntimeDeps>,
    store: AgentStore,
    agent: AgentInstance,
    task: Task,
    progress: Arc<Mutex<Progress>>,
    turns_left: u32,
}

impl FallbackHook {
    /// Pre-flight budget check of the fallback target (its provider's
    /// budgets and its pricing): the turn's own check only saw the head
    /// model. `Some(reason)` = the switch must not happen.
    async fn budget_blocks(&self, to: &ModelRef, request: &ChatRequest) -> Option<String> {
        let est_input = u64::try_from(request.prompt_chars() / 4).unwrap_or(u64::MAX);
        let estimate = crate::gateway::metered_pricing(self.deps.models.as_ref(), to).map_or(0.0, |p| {
            orkestr_providers::pricing::preflight_estimate(&p, est_input, u64::from(self.deps.config.max_output_tokens))
        });
        if let Some(max) = self.agent.budget.as_ref().and_then(|b| b.max_cost_usd) {
            if estimate > 0.0 && self.agent.usage.cost_usd + estimate > max {
                return Some(format!("the agent's cost budget would be exceeded on {}", to.model));
            }
        }
        let bctx = orkestr_cost::BudgetContext {
            project_id: Some(self.agent.project_id),
            task_id: Some(self.task.id),
            provider_id: Some(to.provider_id),
            agent_id: Some(self.agent.id),
        };
        match self.deps.cost.check(bctx, estimate).await {
            Ok(r) if r.outcome == orkestr_protocol::methods::cost::BudgetOutcome::Exceeded => {
                Some(format!("a spending budget of {}'s provider would be exceeded", to.model))
            }
            Ok(_) => None,
            Err(e) => {
                tracing::warn!(error = %e, "fallback budget check failed; continuing");
                None
            }
        }
    }
}

#[async_trait]
impl HandoffHook for FallbackHook {
    async fn handoff(&self, ctx: &HandoffContext, mut request: ChatRequest) -> Option<ChatRequest> {
        if let Some(why) = self.budget_blocks(&ctx.to, &request).await {
            tracing::warn!(agent_id = %self.agent.id, to = %ctx.to.model, %why, "provider fallback blocked by a budget");
            return None;
        }
        let mut agent = self.agent.clone();
        agent.model = Some(ctx.from.clone());
        let p = self.progress.lock().clone();
        let h = handoff::build(&HandoffInput {
            agent: &agent,
            task: &self.task,
            reason: HandoffReason::ProviderFallback,
            to_model: Some(ctx.to.clone()),
            progress: &p,
            note: Some(format!("{} failed: {}", ctx.from.model, ctx.error)),
            turns_left: self.turns_left,
            cost_left: None,
        });
        if let Err(e) = self.store.add_handoff(self.agent.id, &h).await {
            tracing::warn!(error = %e, "could not persist fallback handoff");
        }
        let note = format!(
            "\n\n## Handoff\nYou are taking over from {} ({}). The conversation so far is included.\n{}",
            ctx.from.model,
            ctx.error.class(),
            handoff::render(&h)
        );
        request.system = Some(format!("{}{note}", request.system.unwrap_or_default()));
        Some(request)
    }
}

/// The model a CLI agent falls back to after `error` ended its run on
/// `from`: every failover-worthy failure (usage limit, rate limit, quota,
/// auth, CLI missing / crashed, network, 5xx, model unavailable —
/// [`orkestr_providers::classify`]) switches; bad requests, content policy
/// and cancellation do not. The next usable model after `from` in `chain`.
#[must_use]
pub fn next_after_cli_failure(
    chain: &[ModelRef],
    from: &ModelRef,
    error: &orkestr_providers::ProviderError,
    usable: impl Fn(&ModelRef) -> bool,
) -> Option<ModelRef> {
    if !orkestr_providers::classify(error).fails_over() {
        return None;
    }
    let pos = chain.iter().position(|m| m == from)?;
    chain.iter().skip(pos + 1).find(|m| *m != from && usable(m)).cloned()
}

/// Helper: JSON for tests and the CLI result parser.
#[must_use]
pub fn submit_json(status: &str, summary: &str) -> Value {
    json!({ "status": status, "summary": summary })
}

/// Pending CLI tool calls keyed by CLI call id.
pub type CliCalls = HashMap<String, (ToolCall, Instant)>;

/// Tool result of a change refused because the task's checkpoint could not
/// be taken.
pub(crate) fn no_checkpoint_message(error: &str) -> String {
    format!(
        "could not take the task's checkpoint before this change ({error}); the change was not made so the task stays undoable. Report the problem with submit_result (status blocked) if it persists."
    )
}

/// Messages at the end of an agent's history that are never compacted.
const KEEP_RECENT_MESSAGES: usize = 6;
/// Older tool results / replies shorter than this stay as they are.
const COMPACT_MIN_CHARS: usize = 400;

fn message_chars(m: &ChatMessage) -> usize {
    m.content.len() + m.tool_calls.iter().map(|c| c.name.len() + c.arguments.to_string().len()).sum::<usize>()
}

/// Whether a cost cap stops the next call: `spent` reached a positive cap, or
/// the call's estimated cost would cross it. A `$0` cap means "free models
/// only" (as for a Manager run's budget): it stops paid spend, never a call
/// that costs nothing.
fn cost_budget_exhausted(spent: f64, estimate: f64, max: f64) -> bool {
    (spent >= max && (max > 0.0 || spent > 0.0)) || (spent + estimate > max && estimate > 0.0)
}

/// Replaces long string values (≥ [`COMPACT_MIN_CHARS`]) anywhere in `v`
/// with their head and an omission note; keys and short values stay.
fn compact_json_strings(v: &mut Value) {
    match v {
        Value::String(s) => {
            let len = s.chars().count();
            if len >= COMPACT_MIN_CHARS {
                let head: String = s.chars().take(160).collect();
                *s = format!("{head}[… {} more characters omitted from this earlier call]", len - 160);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(compact_json_strings),
        Value::Object(map) => map.values_mut().for_each(compact_json_strings),
        _ => {}
    }
}

/// Shrinks the history to `budget_chars` (≈ 4 chars per token): the oldest
/// long tool results and assistant texts after the task message (index 0)
/// become short stubs, oldest first, keeping the last `keep_recent`
/// messages (then, if still too large, all but the last two). Messages are
/// never removed, so every tool call keeps its result. Returns how many
/// messages were compacted.
fn compact_history(messages: &mut [ChatMessage], budget_chars: usize, keep_recent: usize) -> usize {
    let mut total: usize = messages.iter().map(message_chars).sum();
    if total <= budget_chars {
        return 0;
    }
    let mut compacted = 0;
    for keep in [keep_recent, 2] {
        let end = messages.len().saturating_sub(keep);
        for m in messages.iter_mut().take(end).skip(1) {
            if total <= budget_chars {
                return compacted;
            }
            // Old tool-call arguments (a whole file for `write_file`) count
            // toward the window too: their long strings become stubs.
            if m.role == orkestr_providers::Role::Assistant {
                let mut shrunk = false;
                for c in &mut m.tool_calls {
                    let before = c.arguments.to_string().len();
                    if before < COMPACT_MIN_CHARS {
                        continue;
                    }
                    compact_json_strings(&mut c.arguments);
                    let after = c.arguments.to_string().len();
                    if after < before {
                        total = total - before + after;
                        shrunk = true;
                    }
                }
                if shrunk {
                    compacted += 1;
                }
            }
            let len = m.content.chars().count();
            if len < COMPACT_MIN_CHARS
                || !matches!(m.role, orkestr_providers::Role::Tool | orkestr_providers::Role::Assistant)
            {
                continue;
            }
            let head: String = m.content.chars().take(160).collect();
            let stub = format!(
                "{head}\n[… {} more characters omitted to fit the model's context window — repeat the tool call if you need the full result]",
                len - 160
            );
            total = total - m.content.len() + stub.len();
            m.content = stub;
            compacted += 1;
        }
    }
    compacted
}

#[cfg(test)]
mod control_tests {
    use super::*;

    #[test]
    fn a_zero_cost_cap_allows_free_calls_only() {
        assert!(!cost_budget_exhausted(0.0, 0.0, 0.0), "a free model runs under a $0 cap");
        assert!(cost_budget_exhausted(0.0, 0.01, 0.0), "a paid call does not");
        assert!(cost_budget_exhausted(0.02, 0.0, 0.0));
        assert!(cost_budget_exhausted(1.0, 0.0, 1.0));
        assert!(cost_budget_exhausted(0.9, 0.2, 1.0));
        assert!(!cost_budget_exhausted(0.5, 0.2, 1.0));
    }

    #[tokio::test]
    async fn pause_and_finish_flags_stick_without_a_subscriber() {
        let c = RunControl::new(CancellationToken::new());
        c.set_paused(true);
        assert!(*c.paused.subscribe().borrow(), "pause set while nobody listened is kept");
        c.set_paused(false);
        assert!(!*c.paused.borrow());
        c.mark_finished();
        let mut rx = c.finished.subscribe();
        tokio::time::timeout(Duration::from_millis(100), rx.wait_for(|d| *d))
            .await
            .expect("a late waiter sees the run as finished at once")
            .unwrap();
    }
}

#[cfg(test)]
mod compact_tests {
    use super::*;

    fn tool_result(n: usize) -> ChatMessage {
        let mut m = ChatMessage::user("x".repeat(n));
        m.role = orkestr_providers::Role::Tool;
        m.tool_call_id = Some("c".into());
        m
    }

    #[test]
    fn old_tool_results_are_compacted_and_the_task_and_recent_turns_stay() {
        let task = ChatMessage::user(
            "# Task: build it
"
            .repeat(50),
        );
        let mut msgs = vec![task.clone()];
        for _ in 0..10 {
            msgs.push(ChatMessage::assistant("reading"));
            msgs.push(tool_result(16_000));
        }
        let before = msgs.len();
        assert_eq!(compact_history(&mut msgs, usize::MAX, 6), 0, "within budget: untouched");
        let n = compact_history(&mut msgs, 60_000, 6);
        assert!(n > 0);
        assert_eq!(msgs.len(), before, "no message removed: every tool call keeps its result");
        assert_eq!(msgs[0], task, "the task message is kept");
        let total: usize = msgs.iter().map(message_chars).sum();
        assert!(total <= 60_000, "{total}");
        assert!(msgs[2].content.contains("omitted to fit the model's context window"));
        assert_eq!(msgs[before - 1].content.len(), 16_000, "the latest result is intact");
        assert_eq!(msgs[2].tool_call_id.as_deref(), Some("c"));
    }

    #[test]
    fn old_write_file_arguments_are_compacted_too() {
        let call = |content: String| {
            ChatMessage::assistant_tool_calls(
                String::new(),
                vec![orkestr_providers::ToolCallPart {
                    id: "c".into(),
                    name: "write_file".into(),
                    arguments: json!({ "path": "src/big.rs", "content": content }),
                }],
            )
        };
        let mut msgs = vec![ChatMessage::user("task")];
        for _ in 0..8 {
            msgs.push(call("x".repeat(20_000)));
            msgs.push(tool_result(10));
        }
        let before: usize = msgs.iter().map(message_chars).sum();
        assert!(before > 160_000);
        compact_history(&mut msgs, 60_000, 6);
        let total: usize = msgs.iter().map(message_chars).sum();
        assert!(total <= 60_000, "{total}");
        assert_eq!(msgs[1].tool_calls[0].arguments["path"], "src/big.rs", "short values stay");
        assert!(msgs[1].tool_calls[0].arguments["content"].as_str().unwrap().contains("omitted"));
        let last = &msgs[msgs.len() - 2].tool_calls[0].arguments["content"];
        assert_eq!(last.as_str().unwrap().len(), 20_000, "recent calls stay intact");
    }

    #[test]
    fn a_tight_budget_also_compacts_the_recent_turns_but_the_last_two() {
        let mut msgs = vec![ChatMessage::user("task"), tool_result(10_000), tool_result(10_000), tool_result(10_000)];
        compact_history(&mut msgs, 11_000, 6);
        assert!(msgs[1].content.len() < 1_000);
        assert_eq!(msgs[3].content.len(), 10_000);
    }
}
