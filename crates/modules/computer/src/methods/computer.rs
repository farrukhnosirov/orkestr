//! `computer.*` method markers and policies (types: `orkestr_computer::api::computer`).
//! Driving this machine is never remote, not even `computer.stop` (ADR-0035).

#[allow(clippy::wildcard_imports)]
pub use orkestr_computer::api::computer::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(/// Backend availability and catalogue size.
    Status, "computer.status", Empty, ComputerStatus);
rpc_method!(/// Match + run (or plan) an utterance.
    Handle, "computer.handle", HandleParams, HandleResult);
rpc_method!(/// Matches only (quick search, no side effects).
    Match, "computer.match", MatchParams, MatchResult);
rpc_method!(/// Runs a command by id.
    Run, "computer.run", RunComputerCommandParams, HandleResult);
rpc_method!(/// Runs ad-hoc steps (editor test).
    Execute, "computer.execute", ExecuteParams, HandleResult);
rpc_method!(/// Approves / rejects a pending run.
    Confirm, "computer.confirm", ConfirmParams, HandleResult);
rpc_method!(/// Asks the AI for a plan (or a corrected plan).
    Plan, "computer.plan", PlanParams, PlanResult);
rpc_method!(/// Runs an approved plan.
    ApprovePlan, "computer.approvePlan", PlanIdParams, HandleResult);
rpc_method!(/// Saves a plan as a user command.
    RememberPlan, "computer.rememberPlan", RememberPlanParams, CommandResult);
rpc_method!(/// Searches the catalogue and user sets.
    Catalogue, "computer.catalogue", CatalogueParams, CatalogueResult);
rpc_method!(/// Command sets.
    ListSets, "computer.listSets", Empty, SetsResult);
rpc_method!(/// One set with its commands.
    GetSet, "computer.getSet", SetIdParams, SetResult);
rpc_method!(/// Creates / replaces a user set.
    SaveSet, "computer.saveSet", SaveSetParams, SetResult);
rpc_method!(/// Deletes a user set.
    DeleteSet, "computer.deleteSet", SetIdParams, Empty);
rpc_method!(/// Enables / disables a set.
    SetEnabled, "computer.setEnabled", SetEnabledParams, SetResult);
rpc_method!(/// Exports a set as JSON.
    ExportSet, "computer.exportSet", SetIdParams, ExportSetResult);
rpc_method!(/// Imports a set from JSON.
    ImportSet, "computer.importSet", ImportSetParams, SetResult);
rpc_method!(/// Open windows.
    Windows, "computer.windows", Empty, WindowsResult);
rpc_method!(/// Running processes.
    Processes, "computer.processes", Empty, ProcessesResult);
rpc_method!(/// Global stop: cancels runs, pending confirmations and timers.
    Stop, "computer.stop", Empty, StopResult);
rpc_method!(/// Recent commands.
    History, "computer.history", HistoryParams, HistoryResult);

/// Every `computer.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Status>(MethodPolicy::local()),
        ModuleMethod::of::<Handle>(MethodPolicy::local()),
        ModuleMethod::of::<Match>(MethodPolicy::local()),
        ModuleMethod::of::<Run>(MethodPolicy::local()),
        ModuleMethod::of::<Execute>(MethodPolicy::local()),
        ModuleMethod::of::<Confirm>(MethodPolicy::local()),
        ModuleMethod::of::<Plan>(MethodPolicy::local()),
        ModuleMethod::of::<ApprovePlan>(MethodPolicy::local()),
        ModuleMethod::of::<RememberPlan>(MethodPolicy::local()),
        ModuleMethod::of::<Catalogue>(MethodPolicy::local()),
        ModuleMethod::of::<ListSets>(MethodPolicy::local()),
        ModuleMethod::of::<GetSet>(MethodPolicy::local()),
        ModuleMethod::of::<SaveSet>(MethodPolicy::local()),
        ModuleMethod::of::<DeleteSet>(MethodPolicy::local()),
        ModuleMethod::of::<SetEnabled>(MethodPolicy::local()),
        ModuleMethod::of::<ExportSet>(MethodPolicy::local()),
        ModuleMethod::of::<ImportSet>(MethodPolicy::local()),
        ModuleMethod::of::<Windows>(MethodPolicy::local()),
        ModuleMethod::of::<Processes>(MethodPolicy::local()),
        ModuleMethod::of::<Stop>(MethodPolicy::local()),
        ModuleMethod::of::<History>(MethodPolicy::local()),
    ]
}
