//! Runs a step pipeline: slot substitution, runtime safety checks
//! (password fields, unsaved windows), the user's target window (never
//! Orkestr's own windows), cancellation (global stop) between and inside
//! steps, and a report per step.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use orkestr_protocol::methods::computer::{
    ClientEffect, ComputerAction, LevelOp, RiskReason, RunOutcome, SafetyLevel, ScreenshotScope, ScrollUnit, SlotNum,
    StepCondition, StepReport, WindowInfo, WindowOp,
};

use crate::apps;
use crate::backend::{ComputerBackend, InstalledApp};
use crate::error::{ComputerError, ComputerResult};
use crate::keys::parse_combo;
use crate::safety::{title_looks_unsaved, PROTECTED_PROCESSES};
use crate::text::parse_number;

mod pc_steps;
pub use pc_steps::{level_after, release_held_buttons, snap_rect};

/// Callback for `Timer` steps: (seconds, message).
pub type TimerFn = Arc<dyn Fn(u32, String) + Send + Sync>;

/// Execution environment.
#[derive(Clone)]
pub struct ExecEnv {
    /// OS backend.
    pub backend: Arc<dyn ComputerBackend>,
    /// Start-menu apps.
    pub installed: Arc<Vec<InstalledApp>>,
    /// Global stop.
    pub cancel: CancellationToken,
    /// Orkestr's own processes (never the target of input).
    pub own_pids: Vec<u32>,
    /// Timer sink.
    pub timers: TimerFn,
    /// Screenshot folder.
    pub screenshot_dir: PathBuf,
    /// The user's last foreground window (shared across runs): the window
    /// meant by "this window" while Orkestr itself is in front.
    pub last_user: Arc<Mutex<Option<String>>>,
}

/// The run stopped for a runtime confirmation.
#[derive(Debug, Clone)]
pub struct RuntimeConfirm {
    /// The steps to run once confirmed: the step that asked and everything
    /// after it (the rest of an `If` branch, then the following steps) —
    /// never the steps that already ran.
    pub rest: Vec<ComputerAction>,
    /// Why.
    pub reasons: Vec<RiskReason>,
    /// The window the confirmation was about (the resumed run sends its
    /// input to this window only).
    pub window: Option<String>,
}

/// What the user confirmed for a resumed run.
#[derive(Debug, Clone, Default)]
pub struct Confirmed {
    /// Runtime check codes (`passwordField`, `closeUnsaved`, `closeUncertain`)
    /// the user accepted for the **first** step; the later steps are checked again.
    pub codes: Vec<String>,
    /// The window the confirmation was about.
    pub window: Option<String>,
}

impl Confirmed {
    /// Nothing confirmed: every runtime check asks.
    #[must_use]
    pub fn none() -> Self {
        Self::default()
    }
}

/// Orkestr's own windows never get input: its pids, or its executables by
/// name (`orkestr-desktop`, `orkestrd`, …) — also when the daemon runs as a
/// separate process.
#[must_use]
pub fn is_own_window(own_pids: &[u32], w: &WindowInfo) -> bool {
    own_pids.contains(&w.pid) || crate::cursor::is_own_process(&w.process)
}

/// The window the user means by "this window" among `ws` (z-order, with
/// the always-on-top flag of each): the foreground one unless it is
/// Orkestr's own; then the user's last foreground window when it is still
/// there; else the first normal window — never a minimized one, an
/// always-on-top one (picture-in-picture, a call's mini-window) or Orkestr's.
pub fn pick_user_window(
    ws: &[(WindowInfo, bool)],
    is_own: impl Fn(&WindowInfo) -> bool,
    last_user: &Mutex<Option<String>>,
) -> Option<WindowInfo> {
    if let Some((a, _)) = ws.iter().find(|(w, _)| w.active) {
        if !is_own(a) {
            *last_user.lock() = Some(a.handle.clone());
            return Some(a.clone());
        }
    }
    let remembered = last_user.lock().clone();
    if let Some(h) = remembered {
        if let Some((w, _)) = ws.iter().find(|(w, _)| w.handle == h && !w.minimized && !is_own(w)) {
            return Some(w.clone());
        }
    }
    ws.iter().find(|(w, top)| !*top && !w.minimized && !is_own(w)).map(|(w, _)| w.clone())
}

/// Windows with their always-on-top flag (blocking).
///
/// # Errors
/// Backend failure.
pub fn windows_with_topmost(b: &dyn ComputerBackend) -> ComputerResult<Vec<(WindowInfo, bool)>> {
    Ok(b.windows()?
        .into_iter()
        .map(|w| {
            let top = b.is_topmost(&w.handle);
            (w, top)
        })
        .collect())
}

/// Labels of the «Don't save» answer: in the app's own dialog (the generic
/// «No» only there), and inside the window itself (WinUI content dialogs).
const DONT_SAVE_IN_DIALOG: &[&str] = &["Don't save", "Не сохранять", "No", "Нет"];
const DONT_SAVE_IN_WINDOW: &[&str] = &["Don't save", "Не сохранять"];

/// Result of [`execute`].
#[derive(Debug, Clone)]
pub struct ExecResult {
    /// Outcome (`None` = waiting for a runtime confirmation).
    pub outcome: Option<RunOutcome>,
    /// Steps run.
    pub steps: Vec<StepReport>,
    /// Client effects.
    pub effects: Vec<ClientEffect>,
    /// Runtime confirmation request.
    pub confirm: Option<RuntimeConfirm>,
    /// Duration.
    pub elapsed: Duration,
}

/// Replaces the `declared` `{slot}`s (the command's phrase slots, see
/// [`crate::catalogue::declared_slots`]) in every string of the steps; any
/// other `{…}` is literal text. A declared slot without a value → `Invalid`.
/// One pass: a value that itself contains `{slot}` is never expanded.
///
/// # Errors
/// `Invalid` for unresolved slots / bad JSON.
pub fn substitute(
    steps: &[ComputerAction],
    slots: &BTreeMap<String, String>,
    declared: &BTreeSet<String>,
) -> ComputerResult<Vec<ComputerAction>> {
    let mut v = serde_json::to_value(steps).map_err(|e| ComputerError::Invalid(e.to_string()))?;
    fill(&mut v, slots, declared)?;
    serde_json::from_value(v).map_err(|e| ComputerError::Invalid(format!("steps: {e}")))
}

fn fill_str(s: &str, slots: &BTreeMap<String, String>, declared: &BTreeSet<String>) -> ComputerResult<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('}').map(|j| (&after[..j], j)) {
            Some((name, j)) if declared.contains(name) => {
                let val = slots.get(name).ok_or_else(|| ComputerError::Invalid(format!("no value for {{{name}}}")))?;
                out.push_str(val);
                rest = &after[j + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn fill(
    v: &mut serde_json::Value,
    slots: &BTreeMap<String, String>,
    declared: &BTreeSet<String>,
) -> ComputerResult<()> {
    match v {
        serde_json::Value::String(s) => {
            if s.contains('{') {
                *s = fill_str(s, slots, declared)?;
            }
        }
        serde_json::Value::Array(a) => {
            for x in a {
                fill(x, slots, declared)?;
            }
        }
        serde_json::Value::Object(o) => {
            for x in o.values_mut() {
                fill(x, slots, declared)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn num(v: Option<&SlotNum>, default: u32) -> ComputerResult<u32> {
    match v {
        None => Ok(default),
        Some(SlotNum::Num(n)) => Ok(*n),
        Some(SlotNum::Text(t)) => {
            parse_number(&t.to_lowercase()).ok_or_else(|| ComputerError::Invalid(format!("“{t}” is not a number")))
        }
    }
}

struct Runner<'a> {
    env: &'a ExecEnv,
    /// Runtime check codes the user confirmed for the next step (cleared once a step ran).
    confirmed: Vec<String>,
    /// More top-level steps follow the current one.
    more_after: bool,
    steps: Vec<StepReport>,
    effects: Vec<ClientEffect>,
    index: u32,
    /// The window this run sends input to: the one a `Launch` opened /
    /// `FocusApp` focused (or the one a confirmation was about).
    pinned: Option<String>,
    /// A `Launch` whose window did not appear: no input follows.
    launch_unresolved: Option<String>,
    /// The window a pending runtime confirmation is about.
    confirm_window: Option<String>,
}

enum Flow {
    Next,
    /// A runtime confirmation: reasons + the steps to resume with.
    Confirm(Vec<RiskReason>, Vec<ComputerAction>),
}

impl Runner<'_> {
    async fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn ComputerBackend) -> ComputerResult<T> + Send + 'static,
    ) -> ComputerResult<T> {
        let b = Arc::clone(&self.env.backend);
        let task = tokio::task::spawn_blocking(move || f(b.as_ref()));
        tokio::select! {
            r = task => r.map_err(|e| ComputerError::Backend(format!("backend task: {e}")))?,
            () = self.env.cancel.cancelled() => Err(ComputerError::Stopped),
        }
    }

    async fn sleep(&self, ms: u64) -> ComputerResult<()> {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(ms)) => Ok(()),
            () = self.env.cancel.cancelled() => Err(ComputerError::Stopped),
        }
    }

    fn is_own(&self, w: &WindowInfo) -> bool {
        is_own_window(&self.env.own_pids, w)
    }

    /// True when the user confirmed the runtime check `code` for this step.
    fn user_confirmed(&self, code: &str) -> bool {
        self.confirmed.iter().any(|c| c == code)
    }

    async fn windows(&self) -> ComputerResult<Vec<WindowInfo>> {
        self.call(|b| b.windows()).await
    }

    /// The window the user means by "this window" ([`pick_user_window`]).
    async fn user_window(&self) -> ComputerResult<Option<WindowInfo>> {
        let ws = self.call(|b| windows_with_topmost(b)).await?;
        let own = self.env.own_pids.clone();
        Ok(pick_user_window(&ws, |w| is_own_window(&own, w), &self.env.last_user))
    }

    /// The run's pinned window while it exists, else the user's window.
    async fn pinned_or_user_window(&self) -> ComputerResult<Option<WindowInfo>> {
        if let Some(h) = &self.pinned {
            if let Some(w) = self.windows().await?.into_iter().find(|w| &w.handle == h) {
                return Ok(Some(w));
            }
        }
        self.user_window().await
    }

    /// The window keyboard / mouse input goes to, brought to the front and
    /// verified to be there: the run's pinned window (what a `Launch` opened),
    /// else the user's window. Never Orkestr's own; no window → an error
    /// (nothing is sent anywhere).
    async fn ensure_target(&self) -> ComputerResult<WindowInfo> {
        if let Some(app) = &self.launch_unresolved {
            return Err(ComputerError::NotFound(format!(
                "the window of “{app}” did not appear, so nothing was sent to any other window"
            )));
        }
        let ws = self.call(|b| windows_with_topmost(b)).await?;
        let own = self.env.own_pids.clone();
        let target = match &self.pinned {
            Some(h) => ws.iter().map(|(w, _)| w).find(|w| &w.handle == h).cloned().ok_or_else(|| {
                ComputerError::NotFound("the window this command works with was closed; nothing was sent".into())
            })?,
            None => pick_user_window(&ws, |w| is_own_window(&own, w), &self.env.last_user).ok_or_else(|| {
                ComputerError::NotFound(
                    "no window of yours to send input to (Orkestr's own windows never get it)".into(),
                )
            })?,
        };
        if self.is_own(&target) {
            return Err(ComputerError::Forbidden("refusing to send input to Orkestr's own window".into()));
        }
        if !target.active {
            let h = target.handle.clone();
            self.call(move |b| b.window_op(Some(&h), WindowOp::Focus)).await?;
            self.sleep(120).await?;
            // verify: Windows may refuse the switch, another window may grab the front
            let now = self.call(|b| b.active_window()).await?;
            if now.as_ref().map(|w| w.handle.as_str()) != Some(target.handle.as_str()) {
                return Err(crate::backend::window_changed(now.as_ref().map_or("", |w| w.title.as_str())));
            }
        }
        Ok(target)
    }

    /// Types into `window` only, character by character, stopping when it
    /// loses the front or on the global stop (the typing thread itself stops,
    /// not just the wait for it).
    async fn type_into(&self, text: &str, window: &str) -> ComputerResult<()> {
        let b = Arc::clone(&self.env.backend);
        let stop = Arc::new(AtomicBool::new(false));
        let (t, h, s2) = (text.to_owned(), window.to_owned(), Arc::clone(&stop));
        let task = tokio::task::spawn_blocking(move || b.type_text_into(&t, &h, &s2));
        tokio::select! {
            r = task => r.map_err(|e| ComputerError::Backend(format!("backend task: {e}")))?,
            () = self.env.cancel.cancelled() => {
                stop.store(true, Ordering::SeqCst);
                Err(ComputerError::Stopped)
            }
        }
    }

    async fn app_windows(&self, app: &str) -> ComputerResult<Vec<WindowInfo>> {
        Ok(self.windows().await?.into_iter().filter(|w| !self.is_own(w) && apps::window_matches(app, w)).collect())
    }

    fn push(&mut self, action: &ComputerAction, r: &ComputerResult<String>) {
        self.steps.push(StepReport {
            index: self.index,
            action: action.type_name().to_owned(),
            ok: r.is_ok(),
            detail: match r {
                Ok(d) => d.clone(),
                Err(e) => e.to_string(),
            },
            step: (!matches!(action, ComputerAction::If { .. })).then(|| action.clone()),
        });
        self.index += 1;
    }

    async fn run_list(&mut self, steps: &[ComputerAction]) -> ComputerResult<Flow> {
        for (i, s) in steps.iter().enumerate() {
            if self.env.cancel.is_cancelled() {
                return Err(ComputerError::Stopped);
            }
            let more = i + 1 < steps.len() || self.more_after;
            if let ComputerAction::If { condition, then, otherwise } = s {
                let cond = self.eval(condition).await;
                let r = cond
                    .as_ref()
                    .map(|b| format!("condition {}", if *b { "true" } else { "false" }))
                    .map_err(clone_err);
                self.push(s, &r);
                let branch = if cond? { then } else { otherwise };
                match Box::pin(self.run_list(branch)).await? {
                    Flow::Next => continue,
                    // resume inside the branch, then with the steps after this `If`
                    Flow::Confirm(reasons, mut rest) => {
                        rest.extend_from_slice(&steps[i + 1..]);
                        return Ok(Flow::Confirm(reasons, rest));
                    }
                }
            }
            match self.step(s, more).await {
                Ok(StepOut::Done(detail)) => {
                    self.push(s, &Ok(detail));
                    // a confirmation covers the one step it was asked for
                    self.confirmed.clear();
                }
                Ok(StepOut::Confirm(reasons)) => return Ok(Flow::Confirm(reasons, steps[i..].to_vec())),
                Err(ComputerError::Stopped) => return Err(ComputerError::Stopped),
                Err(e) => {
                    self.push(s, &Err(clone_err(&e)));
                    return Err(e);
                }
            }
        }
        Ok(Flow::Next)
    }

    async fn eval(&self, c: &StepCondition) -> ComputerResult<bool> {
        Ok(match c {
            StepCondition::WindowActive { app } => {
                self.user_window().await?.is_some_and(|w| apps::window_matches(app, &w))
            }
            StepCondition::WindowExists { app } => !self.app_windows(app).await?.is_empty(),
            StepCondition::ProcessRunning { name } => {
                let names = apps::process_names(name);
                self.call(|b| b.processes())
                    .await?
                    .iter()
                    .any(|p| names.iter().any(|n| crate::procs::norm(n) == crate::procs::norm(&p.name)))
            }
        })
    }

    #[allow(clippy::too_many_lines)]
    async fn step(&mut self, s: &ComputerAction, more: bool) -> ComputerResult<StepOut> {
        use ComputerAction as A;
        let done = |d: String| Ok(StepOut::Done(d));
        match s {
            A::Launch { target } => {
                let resolved = apps::launch_target(target, &self.env.installed);
                let before: Vec<String> =
                    if more { self.windows().await?.into_iter().map(|w| w.handle).collect() } else { Vec::new() };
                let t = resolved.clone();
                self.call(move |b| b.shell_open(&t, None)).await?;
                if more {
                    // the following input goes to the launched app's window only
                    match self.wait_launched_window(target, &resolved, &before).await? {
                        Some(w) => {
                            self.pinned = Some(w.handle);
                            self.launch_unresolved = None;
                        }
                        None => {
                            self.pinned = None;
                            self.launch_unresolved = Some(target.clone());
                        }
                    }
                }
                done(format!("opened {resolved}"))
            }
            A::OpenUrl { url } => {
                let u = apps::site_url(url).unwrap_or_else(|| apps::normalize_url(url));
                let t = u.clone();
                self.call(move |b| b.shell_open(&t, None)).await?;
                done(u)
            }
            A::WebSearch { query, engine } => {
                if query.trim().is_empty() {
                    return Err(ComputerError::Invalid("empty search query".into()));
                }
                let u = apps::search_url(query, engine.as_deref());
                let t = u.clone();
                self.call(move |b| b.shell_open(&t, None)).await?;
                done(u)
            }
            A::OpenSettings { page } => {
                let u = apps::settings_uri(page);
                let t = u.clone();
                self.call(move |b| b.shell_open(&t, None)).await?;
                done(u)
            }
            A::OpenPath { path } => {
                let target = apps::known_folder(path).unwrap_or_else(|| {
                    let p = apps::file_path(path);
                    p.display().to_string()
                });
                if !apps::is_uri(&target) && !std::path::Path::new(&target).exists() {
                    return Err(ComputerError::NotFound(format!("“{path}” does not exist")));
                }
                let t = target.clone();
                self.call(move |b| b.shell_open(&t, None)).await?;
                done(target)
            }
            A::FocusApp { app } => {
                let ws = self.app_windows(app).await?;
                let w = ws.first().ok_or_else(|| ComputerError::NotFound(format!("no open window of “{app}”")))?;
                let h = w.handle.clone();
                self.call(move |b| b.window_op(Some(&h), WindowOp::Focus)).await?;
                // the following input goes to this window
                self.pinned = Some(w.handle.clone());
                self.launch_unresolved = None;
                done(w.title.clone())
            }
            A::Window { op, app } if pc_steps::is_geometry(*op) => self.window_geometry(*op, app.as_deref()).await,
            A::Window { op, app } => {
                let w = match app.as_deref().filter(|a| !a.trim().is_empty()) {
                    Some(a) => self
                        .app_windows(a)
                        .await?
                        .into_iter()
                        .next()
                        .ok_or_else(|| ComputerError::NotFound(format!("no open window of “{a}”")))?,
                    None => match op {
                        WindowOp::SwitchNext | WindowOp::ShowDesktop => {
                            let op = *op;
                            self.call(move |b| b.window_op(None, op)).await?;
                            return done(format!("{op:?}"));
                        }
                        _ => self
                            .pinned_or_user_window()
                            .await?
                            .ok_or_else(|| ComputerError::NotFound("no window".into()))?,
                    },
                };
                if *op == WindowOp::Close && !self.user_confirmed("closeUnsaved") && title_looks_unsaved(&w.title) {
                    self.confirm_window = Some(w.handle.clone());
                    return Ok(StepOut::Confirm(vec![unsaved_reason(self.index, &w.title)]));
                }
                let (h, op) = (w.handle.clone(), *op);
                self.call(move |b| b.window_op(Some(&h), op)).await?;
                done(format!("{op:?}: {}", w.title))
            }
            A::CloseApp { app, discard } => self.close_app(app, *discard).await,
            A::KillProcess { name } => {
                let names: Vec<String> = apps::process_names(name).iter().map(|n| crate::procs::norm(n)).collect();
                if names.iter().any(|n| PROTECTED_PROCESSES.contains(&n.as_str())) {
                    return Err(ComputerError::Forbidden(format!("refusing to kill the system process `{name}`")));
                }
                let own = self.env.own_pids.clone();
                let procs = self.call(|b| b.processes()).await?;
                let pids: Vec<u32> = procs
                    .iter()
                    .filter(|p| names.contains(&crate::procs::norm(&p.name)) && !own.contains(&p.pid))
                    .map(|p| p.pid)
                    .collect();
                if pids.is_empty() {
                    return Err(ComputerError::NotFound(format!("no process named “{name}”")));
                }
                let n = pids.len();
                self.call(move |b| pids.iter().try_for_each(|p| b.kill(*p))).await?;
                done(format!("terminated {n} process(es)"))
            }
            A::Keys { combo, times } => {
                let keys = parse_combo(combo)?;
                let n = num(times.as_ref(), 1)?.clamp(1, 50);
                let target = self.ensure_target().await?;
                // pasting / typing characters into a password field: ask first
                let types = keys == ["ctrl", "v"]
                    || keys == ["shift", "insert"]
                    || (keys.len() == 1 && keys[0].chars().count() == 1);
                if types
                    && !self.user_confirmed("passwordField")
                    && self.call(|b| b.focused_is_password()).await.unwrap_or(false)
                {
                    self.confirm_window = Some(target.handle.clone());
                    return Ok(StepOut::Confirm(vec![password_reason(self.index)]));
                }
                for _ in 0..n {
                    // every press re-checks that the target is still in front
                    let (k, h) = (keys.clone(), target.handle.clone());
                    self.call(move |b| b.press_into(&k, &h)).await?;
                    if n > 1 {
                        self.sleep(40).await?;
                    }
                }
                done(format!("{} ×{n}", keys.join("+")))
            }
            A::TypeText { text } => {
                let target = self.ensure_target().await?;
                if !self.user_confirmed("passwordField")
                    && self.call(|b| b.focused_is_password()).await.unwrap_or(false)
                {
                    self.confirm_window = Some(target.handle.clone());
                    return Ok(StepOut::Confirm(vec![password_reason(self.index)]));
                }
                self.type_into(text, &target.handle).await?;
                done(format!("typed {} characters", text.chars().count()))
            }
            A::Scroll { direction, amount, unit } => {
                let default = if *unit == ScrollUnit::Lines { 5 } else { 1 };
                let n = num(amount.as_ref(), default)?.clamp(1, 100);
                self.ensure_target().await?;
                let (d, u) = (*direction, *unit);
                self.call(move |b| b.scroll(d, n, u)).await?;
                done(format!("{d:?} {n} {u:?}"))
            }
            A::ClickElement { name } => {
                let w = self.ensure_target().await?;
                let (h, n) = (w.handle, name.clone());
                let label = self.call(move |b| b.click_element(Some(&h), &n)).await?;
                done(format!("clicked “{label}”"))
            }
            A::MouseClick { button, x, y } => {
                let at = x.zip(*y);
                if at.is_none() {
                    self.ensure_target().await?;
                }
                let bt = *button;
                self.call(move |b| b.mouse_click(bt, at)).await?;
                done(format!("{bt:?}"))
            }
            A::Media { key } => {
                let k = *key;
                self.call(move |b| b.media(k)).await?;
                done(format!("{k:?}"))
            }
            A::Volume { op, value, app } => self.volume(*op, value.as_ref(), app.as_deref()).await,
            A::Microphone { op, value } => self.microphone(*op, value.as_ref()).await,
            A::AudioDevice { kind, name } => self.audio_device(*kind, name.as_deref()).await,
            A::MediaSeek { forward, seconds } => self.media_seek(*forward, seconds.as_ref()).await,
            A::WindowResize { app, percent, width, height } => {
                self.window_resize(app.as_deref(), percent.as_ref(), width.as_ref(), height.as_ref()).await
            }
            A::WindowOpacity { app, percent } => self.window_opacity(app.as_deref(), percent).await,
            A::Desktop { op } => self.desktop(*op).await,
            A::MouseMove { direction, distance } => self.mouse_move(*direction, distance.as_ref()).await,
            A::MouseTo { point } => self.mouse_to(*point).await,
            A::MouseToElement { name } => self.mouse_to_element(name).await,
            A::MouseHold { button, release } => self.mouse_hold(*button, *release).await,
            A::MouseDrag { direction, distance, element } => {
                self.mouse_drag(*direction, distance.as_ref(), element.as_deref()).await
            }
            A::MouseSpeed { op, value } => self.mouse_speed(*op, value.as_ref()).await,
            A::LocateCursor {} => self.locate_cursor().await,
            A::KeyboardLayout { lang } => self.keyboard_layout(lang.as_deref()).await,
            A::Display { op } => self.display(*op).await,
            A::Radio { kind, on } => self.radio(*kind, *on).await,
            A::Query { what } => self.query(*what).await,
            A::Calculate { expression } => {
                let r = crate::calc::eval_spoken(expression)?;
                let shown = crate::calc::format_number(r);
                self.effects.push(ClientEffect::Show {
                    title: "calculation".into(),
                    lines: vec![format!("{expression} = {shown}")],
                });
                done(serde_json::json!({ "expression": expression, "result": shown }).to_string())
            }
            A::Alarm { at, message } => self.alarm(at, message),
            A::FileCopy { from, to } => self.file_copy(from, to).await,
            A::FileSearch { name, folder } => self.file_search(name, folder.as_deref()).await,
            A::EmptyRecycleBin {} => {
                self.pc(crate::backend::PcRequest::EmptyRecycleBin).await?;
                done("recycle bin emptied".into())
            }
            A::Brightness { op, value } => {
                let op = *op;
                if matches!(op, LevelOp::Mute | LevelOp::MuteOn | LevelOp::MuteOff) {
                    return Err(ComputerError::Invalid("brightness cannot be muted".into()));
                }
                let v = num(value.as_ref(), if op == LevelOp::Scale { 50 } else { 10 })?.min(400);
                let now = self
                    .call(move |b| {
                        let cur = if op == LevelOp::Set { 0 } else { b.brightness(None)? };
                        let target = level_after(op, cur, v, 100).unwrap_or(cur);
                        b.brightness(Some(target))
                    })
                    .await?;
                done(format!("brightness {now}%"))
            }
            A::System { op } => {
                let op = *op;
                self.call(move |b| b.system(op)).await?;
                done(format!("{op:?}"))
            }
            A::Screenshot { path, scope, clipboard } if *clipboard || *scope != ScreenshotScope::Full => {
                self.screenshot_ex(path.as_deref(), *scope, *clipboard).await
            }
            A::Screenshot { path, .. } => {
                let p = path.as_deref().map_or_else(
                    || {
                        self.env
                            .screenshot_dir
                            .join(format!("orkestr-{}.png", chrono::Local::now().format("%Y%m%d-%H%M%S")))
                    },
                    apps::file_path,
                );
                let pp = p.clone();
                self.call(move |b| b.screenshot(&pp)).await?;
                let shown = p.display().to_string();
                self.effects.push(ClientEffect::Screenshot { path: shown.clone() });
                done(shown)
            }
            A::ClipboardSet { text } => {
                let t = text.clone();
                self.call(move |b| b.clipboard_set(&t)).await?;
                done(format!("copied {} characters", text.chars().count()))
            }
            A::ClipboardGet {} => {
                let t = self.call(|b| b.clipboard_get()).await?;
                let lines: Vec<String> = t.lines().take(40).map(|l| l.chars().take(300).collect()).collect();
                self.effects.push(ClientEffect::Show { title: "clipboard".into(), lines });
                done(format!("{} characters", t.chars().count()))
            }
            A::Notify { title, body } => {
                let (t, b2) = (title.clone(), body.clone());
                self.call(move |b| b.notify(&t, &b2)).await?;
                done(title.clone())
            }
            A::Timer { seconds, message } => {
                let secs = num(Some(seconds), 60)?.clamp(1, 7 * 24 * 3600);
                (self.env.timers)(secs, message.clone());
                done(format!("timer {secs}s"))
            }
            A::ListProcesses {} => {
                let mut ps = self.call(|b| b.processes()).await?;
                ps.sort_by(|a, b| b.has_window.cmp(&a.has_window).then(b.memory_bytes.cmp(&a.memory_bytes)));
                let mut seen = std::collections::BTreeSet::new();
                let lines: Vec<String> = ps
                    .iter()
                    .filter(|p| seen.insert(p.name.to_lowercase()))
                    .take(30)
                    .map(|p| format!("{} — {} MB", p.name, p.memory_bytes / 1_048_576))
                    .collect();
                let n = lines.len();
                self.effects.push(ClientEffect::Show { title: "processes".into(), lines });
                done(format!("{n} apps"))
            }
            A::ListWindows {} => {
                let ws = self.windows().await?;
                let lines: Vec<String> =
                    ws.iter().filter(|w| !self.is_own(w)).map(|w| format!("{} ({})", w.title, w.process)).collect();
                let n = lines.len();
                self.effects.push(ClientEffect::Show { title: "windows".into(), lines });
                done(format!("{n} windows"))
            }
            A::FileCreate { path, content } => {
                let p = apps::file_path(path);
                if let Some(dir) = p.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&p).map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        ComputerError::Conflict(format!("{} already exists", p.display()))
                    } else {
                        ComputerError::Io(e)
                    }
                })?;
                std::io::Write::write_all(&mut f, content.as_bytes())?;
                done(p.display().to_string())
            }
            A::FolderCreate { path } => {
                let p = apps::file_path(path);
                std::fs::create_dir_all(&p)?;
                done(p.display().to_string())
            }
            A::FileMove { from, to } => {
                let (a, mut b) = (apps::file_path(from), apps::file_path(to));
                if !a.exists() {
                    return Err(ComputerError::NotFound(format!("{} does not exist", a.display())));
                }
                if b.is_dir() {
                    b = b.join(a.file_name().unwrap_or_default());
                }
                if b.exists() {
                    return Err(ComputerError::Conflict(format!("{} already exists", b.display())));
                }
                std::fs::rename(&a, &b)?;
                done(format!("{} → {}", a.display(), b.display()))
            }
            A::FileDelete { path } => {
                let p = apps::file_path(path);
                if !p.exists() {
                    return Err(ComputerError::NotFound(format!("{} does not exist", p.display())));
                }
                let pp = p.clone();
                self.call(move |b| b.recycle(&pp)).await?;
                done(format!("{} → recycle bin", p.display()))
            }
            A::Wait { ms } => {
                let ms = num(Some(ms), 500)?.min(10 * 60 * 1000);
                self.sleep(u64::from(ms)).await?;
                done(format!("{ms} ms"))
            }
            A::Speak { text } => {
                self.effects.push(ClientEffect::Speak { text: text.clone() });
                done(String::new())
            }
            A::SetMode { mode } => {
                self.effects.push(ClientEffect::SetMode { mode: *mode });
                done(format!("{mode:?}"))
            }
            A::If { .. } => done(String::new()),
        }
    }

    /// After a launch: wait (≤ 8 s) for the launched app's window — a new
    /// window of that app, or its existing window brought to the front (a
    /// single-instance app) — and bring it to the front. `None` when it does
    /// not appear: the caller then sends no input at all (never to whatever
    /// happens to be in front, nor to an unrelated window that opened meanwhile).
    async fn wait_launched_window(
        &self,
        spoken: &str,
        resolved: &str,
        before: &[String],
    ) -> ComputerResult<Option<WindowInfo>> {
        let started = Instant::now();
        // the recording backend never opens windows: look once, don't wait
        let mock = self.env.backend.name() == "mock";
        let limit = if mock { Duration::ZERO } else { Duration::from_secs(8) };
        // `C:\…\notepad.exe` / `notepad.exe` → `notepad`
        let exe = std::path::Path::new(resolved)
            .file_name()
            .map(|n| crate::procs::norm(&n.to_string_lossy()))
            .filter(|n| !n.is_empty() && !apps::is_uri(resolved))
            .unwrap_or_default();
        loop {
            if !mock {
                self.sleep(150).await?;
            }
            let ws = self.windows().await?;
            let found = ws.iter().find(|w| {
                !self.is_own(w)
                    && !w.minimized
                    && (w.active || !before.contains(&w.handle))
                    && (apps::window_matches(spoken, w) || (!exe.is_empty() && crate::procs::norm(&w.process) == exe))
            });
            if let Some(w) = found {
                if !w.active {
                    let h = w.handle.clone();
                    let _ = self.call(move |b| b.window_op(Some(&h), WindowOp::Focus)).await;
                }
                if !mock {
                    self.sleep(400).await?;
                }
                return Ok(Some(w.clone()));
            }
            if started.elapsed() >= limit {
                return Ok(None);
            }
        }
    }

    /// Answers a "Save changes?" prompt of the app that owns `handle` with
    /// "Don't save": exact button names, only in that app's own dialog (or
    /// its window's content dialog). True when a button was clicked.
    async fn click_dont_save(&self, handle: &str) -> bool {
        let h = handle.to_owned();
        self.call(move |b| b.click_dialog_button(&h, DONT_SAVE_IN_DIALOG, DONT_SAVE_IN_WINDOW)).await.is_ok()
    }

    async fn close_app(&mut self, app: &str, discard: bool) -> ComputerResult<StepOut> {
        let targets: Vec<(WindowInfo, apps::WindowMatch)> = if app.trim().is_empty() {
            self.user_window().await?.into_iter().map(|w| (w, apps::WindowMatch::Sure)).collect()
        } else {
            let own = self.env.own_pids.clone();
            self.windows()
                .await?
                .into_iter()
                .filter(|w| !is_own_window(&own, w))
                .filter_map(|w| apps::window_match(app, &w).map(|m| (w, m)))
                .collect()
        };
        if targets.is_empty() {
            return Err(ComputerError::NotFound(format!("no open window of “{app}”")));
        }
        let mut reasons = Vec::new();
        // an uncertain name match (only a title word of an unknown app), or
        // windows of several different programs: ask before closing them
        let processes: BTreeSet<String> = targets.iter().map(|(w, _)| crate::procs::norm(&w.process)).collect();
        if (processes.len() > 1 || targets.iter().any(|(_, m)| *m == apps::WindowMatch::Title))
            && !self.user_confirmed("closeUncertain")
        {
            let titles: Vec<&str> = targets.iter().take(3).map(|(w, _)| w.title.as_str()).collect();
            reasons.push(RiskReason {
                step: self.index,
                code: "closeUncertain".into(),
                detail: titles.join(", "),
                level: SafetyLevel::Confirm,
            });
        }
        if !discard && !self.user_confirmed("closeUnsaved") {
            if let Some((w, _)) = targets.iter().find(|(w, _)| title_looks_unsaved(&w.title)) {
                reasons.push(unsaved_reason(self.index, &w.title));
            }
        }
        if !reasons.is_empty() {
            return Ok(StepOut::Confirm(reasons));
        }
        let targets: Vec<WindowInfo> = targets.into_iter().map(|(w, _)| w).collect();
        let known = apps::find_known_app(app);
        let tabbed = known.is_some_and(|a| a.tabs);
        let no_kill = known.is_some_and(|a| a.no_kill || a.tabs);
        let mut closed = 0usize;
        for w in &targets {
            if discard && tabbed {
                // Tabbed editors keep unsaved tabs in their session when the
                // window closes: close the active tab and answer "Don't save".
                let h = w.handle.clone();
                self.call(move |b| b.window_op(Some(&h), WindowOp::Focus)).await?;
                self.call(|b| b.press(&["ctrl".to_owned(), "w".to_owned()])).await?;
                for _ in 0..8 {
                    self.sleep(300).await?;
                    if !self.windows().await?.iter().any(|x| x.handle == w.handle) {
                        break;
                    }
                    if self.click_dont_save(&w.handle).await {
                        self.sleep(300).await?;
                        break;
                    }
                }
                if !self.windows().await?.iter().any(|x| x.handle == w.handle) {
                    closed += 1;
                    continue;
                }
            }
            let h = w.handle.clone();
            self.call(move |b| b.window_op(Some(&h), WindowOp::Close)).await?;
            if !discard {
                closed += 1;
                continue;
            }
            // Discard: answer "Don't save" when the app asks, kill as a last resort.
            let started = Instant::now();
            let mut gone = false;
            while started.elapsed() < Duration::from_secs(6) {
                self.sleep(300).await?;
                let alive = self.windows().await?.iter().any(|x| x.handle == w.handle);
                if !alive {
                    gone = true;
                    break;
                }
                self.click_dont_save(&w.handle).await;
            }
            if !gone && !no_kill && !self.env.own_pids.contains(&w.pid) {
                let pid = w.pid;
                self.call(move |b| b.kill(pid)).await?;
                gone = true;
            }
            if gone {
                closed += 1;
            }
        }
        Ok(StepOut::Done(format!("closed {closed} window(s){}", if discard { " without saving" } else { "" })))
    }
}

enum StepOut {
    Done(String),
    Confirm(Vec<RiskReason>),
}

fn unsaved_reason(step: u32, title: &str) -> RiskReason {
    RiskReason { step, code: "closeUnsaved".into(), detail: title.to_owned(), level: SafetyLevel::Confirm }
}

fn password_reason(step: u32) -> RiskReason {
    RiskReason {
        step,
        code: "passwordField".into(),
        detail: "the focused field is a password field".into(),
        level: SafetyLevel::Dangerous,
    }
}

fn clone_err(e: &ComputerError) -> ComputerError {
    match e {
        ComputerError::Invalid(m) => ComputerError::Invalid(m.clone()),
        ComputerError::NotFound(m) => ComputerError::NotFound(m.clone()),
        ComputerError::Unsupported(m) => ComputerError::Unsupported(m.clone()),
        ComputerError::Forbidden(m) => ComputerError::Forbidden(m.clone()),
        ComputerError::Stopped => ComputerError::Stopped,
        ComputerError::Planner(m) => ComputerError::Planner(m.clone()),
        ComputerError::Conflict(m) => ComputerError::Conflict(m.clone()),
        other => ComputerError::Backend(other.to_string()),
    }
}

/// Runs resolved steps. `confirmed`: what the user already confirmed for
/// the first step (a resumed run); every other runtime check still asks.
pub async fn execute(env: &ExecEnv, steps: &[ComputerAction], confirmed: &Confirmed) -> ExecResult {
    let started = Instant::now();
    let mut r = Runner {
        env,
        confirmed: confirmed.codes.clone(),
        more_after: false,
        steps: Vec::new(),
        effects: Vec::new(),
        index: 0,
        pinned: confirmed.window.clone(),
        launch_unresolved: None,
        confirm_window: None,
    };
    // top level one by one so a runtime confirmation can resume there
    let mut outcome = Some(RunOutcome::Succeeded);
    let mut confirm = None;
    for (i, s) in steps.iter().enumerate() {
        r.more_after = i + 1 < steps.len();
        match r.run_list(std::slice::from_ref(s)).await {
            Ok(Flow::Next) => {
                // let the target app catch up between top-level steps that use input
                if i + 1 < steps.len() && matches!(s, ComputerAction::FocusApp { .. } | ComputerAction::Window { .. }) {
                    let _ = r.sleep(150).await;
                }
            }
            Ok(Flow::Confirm(reasons, mut rest)) => {
                outcome = None;
                rest.extend_from_slice(&steps[i + 1..]);
                // a resumed run stays with the window this run worked with
                let window = r.confirm_window.take().or_else(|| r.pinned.clone());
                confirm = Some(RuntimeConfirm { rest, reasons, window });
                break;
            }
            Err(ComputerError::Stopped) => {
                outcome = Some(RunOutcome::Stopped);
                break;
            }
            Err(_) => {
                outcome = Some(RunOutcome::Failed);
                break;
            }
        }
    }
    ExecResult { outcome, steps: r.steps, effects: r.effects, confirm, elapsed: started.elapsed() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{MockBackend, MockCall};
    use orkestr_protocol::methods::computer::ScrollDirection;

    fn env(b: Arc<MockBackend>) -> ExecEnv {
        ExecEnv {
            backend: b,
            installed: Arc::new(Vec::new()),
            cancel: CancellationToken::new(),
            own_pids: vec![999],
            timers: Arc::new(|_, _| {}),
            screenshot_dir: std::env::temp_dir(),
            last_user: Arc::new(Mutex::new(None)),
        }
    }

    fn yes(codes: &[&str]) -> Confirmed {
        Confirmed { codes: codes.iter().map(|c| (*c).to_owned()).collect(), window: None }
    }

    fn declared(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn steps(v: serde_json::Value) -> Vec<ComputerAction> {
        serde_json::from_value(v).unwrap()
    }

    #[tokio::test]
    async fn substitutes_slots_and_numbers() {
        let s = steps(
            serde_json::json!([{"type":"Scroll","direction":"Down","amount":"{n}"},{"type":"TypeText","text":"hi {text}!"}]),
        );
        let slots: BTreeMap<String, String> =
            [("n".to_owned(), "3".to_owned()), ("text".to_owned(), "Ann".to_owned())].into();
        let r = substitute(&s, &slots, &declared(&["n", "text"])).unwrap();
        assert_eq!(r[1], ComputerAction::TypeText { text: "hi Ann!".into() });
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "Doc - Notepad", "Notepad.exe", true);
        let out = execute(&env(Arc::clone(&b)), &r, &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded), "{:?}", out.steps);
        let calls = b.take_calls();
        assert!(calls.contains(&MockCall::Scroll(ScrollDirection::Down, 3, ScrollUnit::Lines)));
        assert!(calls.contains(&MockCall::Type("hi Ann!".into())));
        assert!(substitute(&s, &BTreeMap::new(), &declared(&["n", "text"])).is_err(), "missing slots are errors");
        // braces the command does not declare are text: typed as they are
        let code = steps(serde_json::json!([{"type":"TypeText","text":"fn x() {return} {text}"}]));
        let r = substitute(&code, &slots, &declared(&["text"])).unwrap();
        assert_eq!(r[0], ComputerAction::TypeText { text: "fn x() {return} Ann".into() });
        // a value is never expanded again
        let evil: BTreeMap<String, String> =
            [("text".to_owned(), "{n}".to_owned()), ("n".to_owned(), "1".to_owned())].into();
        let r = substitute(&code, &evil, &declared(&["text", "n"])).unwrap();
        assert_eq!(r[0], ComputerAction::TypeText { text: "fn x() {return} {n}".into() });
    }

    #[tokio::test]
    async fn input_never_goes_to_orkestr_itself() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "Untitled - Notepad", "Notepad.exe", false);
        b.add_window("0x2", "Orkestr", "orkestr-desktop.exe", true);
        let out = execute(
            &env(Arc::clone(&b)),
            &steps(serde_json::json!([{"type":"Keys","combo":"ctrl+a"}])),
            &Confirmed::none(),
        )
        .await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        let calls = b.take_calls();
        assert_eq!(calls[0], MockCall::Window(Some("0x1".into()), WindowOp::Focus));
        assert_eq!(calls[1], MockCall::Press(vec!["ctrl".into(), "a".into()]));
    }

    #[tokio::test]
    async fn password_fields_and_unsaved_windows_ask_first() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "*Untitled - Notepad", "Notepad.exe", true);
        *b.password_focused.lock() = true;
        let s = steps(serde_json::json!([{"type":"Keys","combo":"enter"},{"type":"TypeText","text":"secret"}]));
        let out = execute(&env(Arc::clone(&b)), &s, &Confirmed::none()).await;
        assert!(out.outcome.is_none());
        let c = out.confirm.unwrap();
        assert_eq!((c.rest.as_slice(), c.reasons[0].code.as_str()), (&s[1..], "passwordField"));
        assert_eq!(c.window.as_deref(), Some("0x1"), "the confirmation is about this window");
        assert!(!b.take_calls().contains(&MockCall::Type("secret".into())));
        let out = execute(&env(Arc::clone(&b)), &c.rest, &yes(&["passwordField"])).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));

        let close = steps(serde_json::json!([{"type":"CloseApp","app":"notepad"}]));
        let out = execute(&env(Arc::clone(&b)), &close, &Confirmed::none()).await;
        assert_eq!(out.confirm.unwrap().reasons[0].code, "closeUnsaved");
        // confirming something else (a «did you mean» / another risk) does not skip the check
        let out = execute(&env(Arc::clone(&b)), &close, &yes(&["didYouMean", "fileMove"])).await;
        assert_eq!(out.confirm.unwrap().reasons[0].code, "closeUnsaved");
        let out = execute(&env(Arc::clone(&b)), &close, &yes(&["closeUnsaved"])).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        assert!(b.windows.lock().is_empty());
    }

    #[tokio::test]
    async fn conditions_and_errors() {
        let b = Arc::new(MockBackend::default());
        let s = steps(serde_json::json!([{"type":"If","condition":{"type":"WindowExists","app":"notepad"},
            "then":[{"type":"FocusApp","app":"notepad"}],"otherwise":[{"type":"Launch","target":"notepad"}]}]));
        let out = execute(&env(Arc::clone(&b)), &s, &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        assert_eq!(b.take_calls(), vec![MockCall::Open("notepad.exe".into(), None)]);
        let out = execute(
            &env(Arc::clone(&b)),
            &steps(serde_json::json!([{"type":"FocusApp","app":"word"}])),
            &Confirmed::none(),
        )
        .await;
        assert_eq!(out.outcome, Some(RunOutcome::Failed));
        assert!(!out.steps[0].ok);
    }

    #[tokio::test]
    async fn global_stop_interrupts_waits() {
        let b = Arc::new(MockBackend::default());
        let e = env(b);
        let c = e.cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            c.cancel();
        });
        let t = Instant::now();
        let out = execute(
            &e,
            &steps(serde_json::json!([{"type":"Wait","ms":60000},{"type":"Speak","text":"x"}])),
            &Confirmed::none(),
        )
        .await;
        assert_eq!(out.outcome, Some(RunOutcome::Stopped));
        assert!(t.elapsed() < Duration::from_secs(5));
        assert!(out.effects.is_empty());
    }

    #[tokio::test]
    async fn effects_and_timers() {
        let b = Arc::new(MockBackend::default());
        let fired = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let f2 = Arc::clone(&fired);
        let mut e = env(Arc::clone(&b));
        e.timers = Arc::new(move |s, m| f2.lock().push((s, m)));
        let s = steps(
            serde_json::json!([{"type":"Timer","seconds":"300","message":"tea"},{"type":"Speak","text":"ok"},{"type":"SetMode","mode":"Assistant"}]),
        );
        let out = execute(&e, &s, &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        assert_eq!(fired.lock().as_slice(), &[(300, "tea".to_owned())]);
        assert_eq!(out.effects.len(), 2);
    }

    fn typed(calls: &[MockCall]) -> bool {
        calls.iter().any(|c| matches!(c, MockCall::Type(_) | MockCall::Press(_)))
    }

    #[tokio::test]
    async fn no_user_window_means_no_input_at_all() {
        // only Orkestr is open: nothing to type into (never Orkestr itself)
        let b = Arc::new(MockBackend::default());
        b.add_window("0x2", "Orkestr", "orkestr-desktop.exe", true);
        for st in [
            serde_json::json!([{"type":"TypeText","text":"hi"}]),
            serde_json::json!([{"type":"Keys","combo":"ctrl+a"}]),
        ] {
            let out = execute(&env(Arc::clone(&b)), &steps(st), &Confirmed::none()).await;
            assert_eq!(out.outcome, Some(RunOutcome::Failed));
            assert!(!typed(&b.take_calls()));
        }
        // a minimized window is no target either; Orkestr by name (external daemon pid) is never one
        b.windows.lock().clear();
        b.add_window("0x3", "Orkestr", "orkestrd.exe", true);
        b.add_window("0x4", "Doc - Word", "WINWORD.EXE", false);
        b.windows.lock()[1].minimized = true;
        let out = execute(
            &env(Arc::clone(&b)),
            &steps(serde_json::json!([{"type":"TypeText","text":"x"}])),
            &Confirmed::none(),
        )
        .await;
        assert_eq!(out.outcome, Some(RunOutcome::Failed));
        assert!(!typed(&b.take_calls()));
    }

    #[tokio::test]
    async fn input_stops_when_another_window_takes_the_front() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "Doc - Notepad", "Notepad.exe", false);
        b.add_window("0x2", "Orkestr", "orkestr-desktop.exe", true);
        b.add_window("0x3", "Chat", "telegram.exe", false);
        // focusing Notepad brings the chat to the front instead
        *b.focus_thief.lock() = Some("0x3".into());
        let out = execute(
            &env(Arc::clone(&b)),
            &steps(serde_json::json!([{"type":"TypeText","text":"secret"}])),
            &Confirmed::none(),
        )
        .await;
        assert_eq!(out.outcome, Some(RunOutcome::Failed));
        assert!(!typed(&b.take_calls()), "never typed into the window that grabbed the front");

        // the backend refuses typing / keys once the target is not in front
        let stop = AtomicBool::new(false);
        assert!(matches!(b.type_text_into("x", "0x1", &stop), Err(ComputerError::Conflict(_))));
        assert!(matches!(b.press_into(&["a".into()], "0x1"), Err(ComputerError::Conflict(_))));
        stop.store(true, Ordering::SeqCst);
        assert!(matches!(b.type_text_into("x", "0x3", &stop), Err(ComputerError::Stopped)));
        assert!(!typed(&b.take_calls()));
    }

    #[tokio::test]
    async fn orkestr_in_front_means_the_users_last_window_not_a_topmost_one() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x2", "Orkestr", "orkestr-desktop.exe", true);
        b.add_window("0x5", "Picture in picture", "chrome.exe", false);
        b.add_window("0x1", "Report - Word", "WINWORD.EXE", false);
        b.topmost.lock().push("0x5".into());
        let close = steps(serde_json::json!([{"type":"Window","op":"Close"}]));
        let out = execute(&env(Arc::clone(&b)), &close, &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        assert!(b.take_calls().contains(&MockCall::Window(Some("0x1".into()), WindowOp::Close)), "Word, not the PiP");

        // the last foreground window of the user wins over z-order
        let b = Arc::new(MockBackend::default());
        b.add_window("0x7", "Mail", "outlook.exe", false);
        b.add_window("0x8", "Notes - Notepad", "Notepad.exe", true);
        let e = env(Arc::clone(&b));
        let out =
            execute(&e, &steps(serde_json::json!([{"type":"Query","what":"ActiveWindow"}])), &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        // now the user switches to Orkestr (in front, above Mail in z-order)
        b.add_window("0x2", "Orkestr", "orkestr-desktop.exe", true);
        b.windows.lock().rotate_right(1);
        let out = execute(&e, &steps(serde_json::json!([{"type":"TypeText","text":"hi"}])), &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        let calls = b.take_calls();
        assert_eq!(calls[0], MockCall::Window(Some("0x8".into()), WindowOp::Focus), "{calls:?}");
    }

    #[tokio::test]
    async fn a_launched_app_gets_the_input_or_nothing_does() {
        // the app's window never appears: the typing step is refused
        let b = Arc::new(MockBackend::default());
        b.add_window("0x9", "Secret chat", "telegram.exe", true);
        let s = steps(serde_json::json!([{"type":"Launch","target":"notepad"},{"type":"TypeText","text":"hello"}]));
        let out = execute(&env(Arc::clone(&b)), &s, &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Failed));
        assert!(!typed(&b.take_calls()), "nothing typed into the chat that was in front");

        // the launched app's window: input goes there, even if another window is in front
        let b = Arc::new(MockBackend::default());
        b.add_window("0x9", "Secret chat", "telegram.exe", true);
        *b.on_open.lock() = Some(WindowInfo {
            handle: "0xA".into(),
            title: "Untitled - Notepad".into(),
            process: "Notepad.exe".into(),
            pid: 300,
            active: false,
            minimized: false,
        });
        let out = execute(&env(Arc::clone(&b)), &s, &Confirmed::none()).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded), "{:?}", out.steps);
        let calls = b.take_calls();
        assert!(calls.contains(&MockCall::Window(Some("0xA".into()), WindowOp::Focus)));
        assert!(calls.contains(&MockCall::Type("hello".into())));
    }

    #[tokio::test]
    async fn dont_save_answers_only_the_apps_own_dialog() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "*notes - Notepad", "Notepad.exe", true);
        let r = Runner {
            env: &env(Arc::clone(&b)),
            confirmed: Vec::new(),
            more_after: false,
            steps: Vec::new(),
            effects: Vec::new(),
            index: 0,
            pinned: None,
            launch_unresolved: None,
            confirm_window: None,
        };
        assert!(r.click_dont_save("0x1").await);
        assert_eq!(b.take_calls(), vec![MockCall::ClickElement("Don't save".into())]);
        // exact labels; the generic «No» only inside the app's dialog
        assert!(DONT_SAVE_IN_DIALOG.contains(&"No") && !DONT_SAVE_IN_WINDOW.contains(&"No"));
        assert!(!r.click_dont_save("0xdead").await, "a gone window: no fallback to whatever is in front");
    }

    #[tokio::test]
    async fn closing_an_uncertain_match_asks_first() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "Кодировки — Документ", "WINWORD.EXE", false);
        b.add_window("0x2", "Zorbix notes", "notes.exe", false);
        b.add_window("0x3", "Design – Zorbix", "designer.exe", true);
        // three letters inside a title word are no match at all
        let out = execute(
            &env(Arc::clone(&b)),
            &steps(serde_json::json!([{"type":"CloseApp","app":"код"}])),
            &Confirmed::none(),
        )
        .await;
        assert_eq!(out.outcome, Some(RunOutcome::Failed));
        // a title word of an unknown app, windows of two programs: confirm
        let close = steps(serde_json::json!([{"type":"CloseApp","app":"zorbix"}]));
        let out = execute(&env(Arc::clone(&b)), &close, &Confirmed::none()).await;
        let c = out.confirm.expect("asks");
        assert_eq!(c.reasons[0].code, "closeUncertain");
        assert!(!b.take_calls().iter().any(|c| matches!(c, MockCall::Window(_, WindowOp::Close))));
        let out = execute(&env(Arc::clone(&b)), &c.rest, &yes(&["closeUncertain"])).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
    }

    #[tokio::test]
    async fn a_confirmation_inside_a_condition_resumes_after_the_steps_that_ran() {
        let b = Arc::new(MockBackend::default());
        b.add_window("0x1", "Doc - Notepad", "Notepad.exe", true);
        *b.password_focused.lock() = true;
        let s = steps(serde_json::json!([
            {"type":"If","condition":{"type":"WindowExists","app":"notepad"},
             "then":[{"type":"Speak","text":"once"},{"type":"TypeText","text":"pw"},{"type":"Speak","text":"after"}],
             "otherwise":[]},
            {"type":"Speak","text":"last"}
        ]));
        let out = execute(&env(Arc::clone(&b)), &s, &Confirmed::none()).await;
        let c = out.confirm.expect("password asks");
        assert_eq!(out.effects.len(), 1, "«once» ran");
        let texts: Vec<String> = c
            .rest
            .iter()
            .map(|a| match a {
                ComputerAction::Speak { text } | ComputerAction::TypeText { text } => text.clone(),
                other => other.type_name().to_owned(),
            })
            .collect();
        assert_eq!(texts, ["pw", "after", "last"], "the steps that ran are not repeated");
        let out = execute(&env(Arc::clone(&b)), &c.rest, &yes(&["passwordField"])).await;
        assert_eq!(out.outcome, Some(RunOutcome::Succeeded));
        assert_eq!(out.effects.len(), 2);
    }
}
