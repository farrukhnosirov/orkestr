//! RPC methods: `<area>.<verb>` names with typed params/results (contract В§4).
//!
//! Each area has its own module. A method is a zero-sized marker type
//! implementing [`Method`]; the core router registers handlers by marker type
//! and the TS `Methods` map is generated from [`registry()`].
//!
//! Implemented areas: [`system`], [`projects`], [`events`], [`settings`]
//! (`ui.*` still reserved), [`nodes`].
//! Agent runtime: [`agents`], [`templates`]. AI Manager: [`manager`].
//! Placeholder areas (names reserved, types arrive with their phase):
//! [`tasks`], [`providers`], [`terminal`], [`approvals`],
//! [`emergency`], [`memory`], [`vcs`], [`files`], [`snapshots`], [`cost`].

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub mod agents;
pub mod approvals;
pub mod architecture;
pub mod audit;
pub mod benchmarks;
pub mod claude_code;
pub mod claude_engine;
pub mod codex;
pub mod computer;
pub mod consensus;
pub mod context;
pub mod cost;
pub mod cursor;
pub mod dashboard;
pub mod dashboards;
pub mod deploy;
pub mod detective;
pub mod emergency;
pub mod events;
pub mod extensions;
pub mod files;
pub mod jarvis;
pub mod jobs;
pub mod layouts;
pub mod lsp;
pub mod manager;
pub mod marketplace;
pub mod memory;
pub mod merge;
pub mod models;
pub mod modules;
pub mod monitor;
pub mod nodes;
pub mod permissions;
pub mod pipeline;
pub mod plugins;
pub mod pm;
pub mod projects;
pub mod providers;
pub mod push;
pub mod quality;
pub mod remote;
pub mod replay;
pub mod reviews;
pub mod robots;
pub mod scheduler;
pub mod secrets;
pub mod settings;
pub mod snapshots;
pub mod sync;
pub mod system;
pub mod tasks;
pub mod teams;
pub mod templates;
pub mod terminal;
pub mod ui;
pub mod vcs;
pub mod voice;
pub mod vscode;
pub mod widgets;

/// A typed RPC method.
pub trait Method: 'static {
    /// Wire name, e.g. `projects.list`.
    const NAME: &'static str;
    /// Params type.
    type Params: Serialize + DeserializeOwned + TS + Send + 'static;
    /// Result type.
    type Result: Serialize + DeserializeOwned + TS + Send + 'static;
}

/// Params/result type for methods without data.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Empty {}

/// Declares a method marker type.
macro_rules! method {
    ($(#[$m:meta])* $marker:ident, $name:literal, $params:ty, $result:ty) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, Default)]
        pub struct $marker;

        impl $crate::methods::Method for $marker {
            const NAME: &'static str = $name;
            type Params = $params;
            type Result = $result;
        }
    };
}
pub(crate) use method;

/// Type-erased description of a method, used for TS generation and docs.
#[derive(Debug, Clone, Copy)]
pub struct MethodDescriptor {
    /// Wire name.
    pub name: &'static str,
    /// TS type name of the params.
    pub params_ts: fn(&ts_rs::Config) -> String,
    /// TS type name of the result.
    pub result_ts: fn(&ts_rs::Config) -> String,
    /// Output path (relative to the export dir) of the params type, if it has one.
    pub params_path: fn() -> Option<std::path::PathBuf>,
    /// Output path of the result type.
    pub result_path: fn() -> Option<std::path::PathBuf>,
    /// Exports params + result with dependencies.
    pub export: fn(&ts_rs::Config) -> Result<(), ts_rs::ExportError>,
}

impl MethodDescriptor {
    /// Builds a descriptor for `M`.
    #[must_use]
    pub fn of<M: Method>() -> Self {
        fn export<M: Method>(cfg: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
            <M::Params as TS>::export_all(cfg)?;
            <M::Result as TS>::export_all(cfg)
        }
        Self {
            name: M::NAME,
            params_ts: <M::Params as TS>::name,
            result_ts: <M::Result as TS>::name,
            params_path: <M::Params as TS>::output_path,
            result_path: <M::Result as TS>::output_path,
            export: export::<M>,
        }
    }
}

/// All implemented methods. Append new methods here when their handler lands.
#[must_use]
pub fn registry() -> Vec<MethodDescriptor> {
    vec![
        MethodDescriptor::of::<system::Health>(),
        MethodDescriptor::of::<system::Info>(),
        MethodDescriptor::of::<projects::List>(),
        MethodDescriptor::of::<projects::Get>(),
        MethodDescriptor::of::<projects::Create>(),
        MethodDescriptor::of::<projects::Update>(),
        MethodDescriptor::of::<projects::Delete>(),
        MethodDescriptor::of::<projects::Open>(),
        MethodDescriptor::of::<events::Replay>(),
        // security (Phase 1)
        MethodDescriptor::of::<permissions::List>(),
        MethodDescriptor::of::<permissions::Set>(),
        MethodDescriptor::of::<permissions::Delete>(),
        MethodDescriptor::of::<permissions::Check>(),
        MethodDescriptor::of::<permissions::GetMode>(),
        MethodDescriptor::of::<permissions::SetMode>(),
        MethodDescriptor::of::<approvals::List>(),
        MethodDescriptor::of::<approvals::Get>(),
        MethodDescriptor::of::<approvals::Resolve>(),
        MethodDescriptor::of::<secrets::List>(),
        MethodDescriptor::of::<secrets::Set>(),
        MethodDescriptor::of::<secrets::Delete>(),
        MethodDescriptor::of::<secrets::Lock>(),
        MethodDescriptor::of::<secrets::Unlock>(),
        MethodDescriptor::of::<secrets::Status>(),
        MethodDescriptor::of::<emergency::StopAll>(),
        MethodDescriptor::of::<emergency::StopProject>(),
        MethodDescriptor::of::<emergency::StopAgent>(),
        MethodDescriptor::of::<emergency::DisableFullAuto>(),
        MethodDescriptor::of::<emergency::DisableNetworkTools>(),
        MethodDescriptor::of::<emergency::LockVault>(),
        MethodDescriptor::of::<emergency::Status>(),
        MethodDescriptor::of::<emergency::Reset>(),
        MethodDescriptor::of::<audit::List>(),
        MethodDescriptor::of::<providers::List>(),
        MethodDescriptor::of::<providers::Get>(),
        MethodDescriptor::of::<providers::Create>(),
        MethodDescriptor::of::<providers::Update>(),
        MethodDescriptor::of::<providers::Delete>(),
        MethodDescriptor::of::<providers::SetCredential>(),
        MethodDescriptor::of::<providers::ClearCredential>(),
        MethodDescriptor::of::<providers::Health>(),
        MethodDescriptor::of::<providers::Models>(),
        MethodDescriptor::of::<providers::Test>(),
        MethodDescriptor::of::<providers::Kinds>(),
        MethodDescriptor::of::<providers::GetManager>(),
        MethodDescriptor::of::<providers::SetManager>(),
        MethodDescriptor::of::<providers::GetRouting>(),
        MethodDescriptor::of::<providers::SetRouting>(),
        MethodDescriptor::of::<providers::Sources>(),
        MethodDescriptor::of::<tasks::List>(),
        MethodDescriptor::of::<tasks::Get>(),
        MethodDescriptor::of::<tasks::Create>(),
        MethodDescriptor::of::<tasks::Update>(),
        MethodDescriptor::of::<tasks::Delete>(),
        MethodDescriptor::of::<tasks::Transition>(),
        MethodDescriptor::of::<tasks::AddDependency>(),
        MethodDescriptor::of::<tasks::RemoveDependency>(),
        MethodDescriptor::of::<tasks::Graph>(),
        MethodDescriptor::of::<tasks::History>(),
        MethodDescriptor::of::<tasks::Retry>(),
        // vcs (Phase 1)
        MethodDescriptor::of::<vcs::Status>(),
        MethodDescriptor::of::<vcs::Diff>(),
        MethodDescriptor::of::<vcs::Log>(),
        MethodDescriptor::of::<vcs::Show>(),
        MethodDescriptor::of::<vcs::Branches>(),
        MethodDescriptor::of::<vcs::CreateBranch>(),
        MethodDescriptor::of::<vcs::DeleteBranch>(),
        MethodDescriptor::of::<vcs::Checkout>(),
        MethodDescriptor::of::<vcs::Stage>(),
        MethodDescriptor::of::<vcs::Unstage>(),
        MethodDescriptor::of::<vcs::Discard>(),
        MethodDescriptor::of::<vcs::Commit>(),
        MethodDescriptor::of::<vcs::Worktrees>(),
        MethodDescriptor::of::<vcs::AddWorktree>(),
        MethodDescriptor::of::<vcs::RemoveWorktree>(),
        MethodDescriptor::of::<vcs::MergePreviewMethod>(),
        MethodDescriptor::of::<vcs::Merge>(),
        MethodDescriptor::of::<vcs::AbortMerge>(),
        MethodDescriptor::of::<vcs::Init>(),
        MethodDescriptor::of::<vcs::CloneRepo>(),
        // snapshots (Phase 1)
        MethodDescriptor::of::<snapshots::List>(),
        MethodDescriptor::of::<snapshots::Get>(),
        MethodDescriptor::of::<snapshots::Create>(),
        MethodDescriptor::of::<snapshots::Diff>(),
        MethodDescriptor::of::<snapshots::RestoreFile>(),
        MethodDescriptor::of::<snapshots::PlanRollback>(),
        MethodDescriptor::of::<snapshots::RollbackWorkspace>(),
        MethodDescriptor::of::<snapshots::RollbackTask>(),
        MethodDescriptor::of::<snapshots::Delete>(),
        // terminal (Phase 1)
        MethodDescriptor::of::<terminal::Shells>(),
        MethodDescriptor::of::<terminal::Open>(),
        MethodDescriptor::of::<terminal::Write>(),
        MethodDescriptor::of::<terminal::ExecLine>(),
        MethodDescriptor::of::<terminal::Resize>(),
        MethodDescriptor::of::<terminal::Rename>(),
        MethodDescriptor::of::<terminal::Close>(),
        MethodDescriptor::of::<terminal::List>(),
        MethodDescriptor::of::<terminal::History>(),
        MethodDescriptor::of::<terminal::Run>(),
        // files.* (Phase 1, files-editor)
        MethodDescriptor::of::<files::List>(),
        MethodDescriptor::of::<files::Stat>(),
        MethodDescriptor::of::<files::Read>(),
        MethodDescriptor::of::<files::Write>(),
        MethodDescriptor::of::<files::Create>(),
        MethodDescriptor::of::<files::Mkdir>(),
        MethodDescriptor::of::<files::Rename>(),
        MethodDescriptor::of::<files::Delete>(),
        MethodDescriptor::of::<files::Trash>(),
        MethodDescriptor::of::<files::Restore>(),
        MethodDescriptor::of::<files::Search>(),
        MethodDescriptor::of::<files::Find>(),
        MethodDescriptor::of::<files::Watch>(),
        MethodDescriptor::of::<files::Unwatch>(),
        MethodDescriptor::of::<files::OpenExternal>(),
        // memory-context-cost (Phase 1)
        MethodDescriptor::of::<memory::List>(),
        MethodDescriptor::of::<memory::Get>(),
        MethodDescriptor::of::<memory::Create>(),
        MethodDescriptor::of::<memory::Update>(),
        MethodDescriptor::of::<memory::Delete>(),
        MethodDescriptor::of::<memory::Search>(),
        MethodDescriptor::of::<memory::EffectiveRules>(),
        MethodDescriptor::of::<memory::DecisionsList>(),
        MethodDescriptor::of::<memory::DecisionsGet>(),
        MethodDescriptor::of::<memory::DecisionsCreate>(),
        MethodDescriptor::of::<memory::DecisionsUpdate>(),
        MethodDescriptor::of::<memory::KnowledgeList>(),
        MethodDescriptor::of::<memory::KnowledgeAdd>(),
        MethodDescriptor::of::<memory::KnowledgeRemove>(),
        MethodDescriptor::of::<memory::KnowledgeReindex>(),
        MethodDescriptor::of::<memory::KnowledgeSearch>(),
        MethodDescriptor::of::<cost::Summary>(),
        MethodDescriptor::of::<cost::ByDimension>(),
        MethodDescriptor::of::<cost::Timeseries>(),
        MethodDescriptor::of::<cost::Records>(),
        MethodDescriptor::of::<cost::BudgetsList>(),
        MethodDescriptor::of::<cost::BudgetsSet>(),
        MethodDescriptor::of::<cost::BudgetsDelete>(),
        MethodDescriptor::of::<cost::BudgetsCheck>(),
        // platform-shell (Phase 1)
        MethodDescriptor::of::<system::Checks>(),
        MethodDescriptor::of::<system::ResumeSummaryMethod>(),
        MethodDescriptor::of::<settings::Get>(),
        MethodDescriptor::of::<settings::Update>(),
        MethodDescriptor::of::<settings::SetUiLanguage>(),
        MethodDescriptor::of::<nodes::List>(),
        MethodDescriptor::of::<nodes::Info>(),
        MethodDescriptor::of::<nodes::Resources>(),
        // agent runtime (Phase 1)
        MethodDescriptor::of::<templates::List>(),
        MethodDescriptor::of::<templates::Get>(),
        MethodDescriptor::of::<templates::Create>(),
        MethodDescriptor::of::<templates::Update>(),
        MethodDescriptor::of::<templates::Delete>(),
        MethodDescriptor::of::<templates::Export>(),
        MethodDescriptor::of::<templates::Import>(),
        MethodDescriptor::of::<agents::List>(),
        MethodDescriptor::of::<agents::Get>(),
        MethodDescriptor::of::<agents::Spawn>(),
        MethodDescriptor::of::<agents::Stop>(),
        MethodDescriptor::of::<agents::Pause>(),
        MethodDescriptor::of::<agents::Resume>(),
        MethodDescriptor::of::<agents::Transcript>(),
        MethodDescriptor::of::<agents::HandoffList>(),
        MethodDescriptor::of::<agents::Stats>(),
        // robots (Phase 3)
        MethodDescriptor::of::<robots::List>(),
        MethodDescriptor::of::<robots::Config>(),
        MethodDescriptor::of::<robots::SetConfig>(),
        // AI Manager (Phase 1)
        MethodDescriptor::of::<manager::Chat>(),
        MethodDescriptor::of::<manager::History>(),
        MethodDescriptor::of::<manager::Clear>(),
        MethodDescriptor::of::<manager::ChatCancel>(),
        MethodDescriptor::of::<manager::PlanMethod>(),
        MethodDescriptor::of::<manager::ApprovePlan>(),
        MethodDescriptor::of::<manager::RejectPlan>(),
        MethodDescriptor::of::<manager::Run>(),
        MethodDescriptor::of::<manager::Pause>(),
        MethodDescriptor::of::<manager::Resume>(),
        MethodDescriptor::of::<manager::Cancel>(),
        MethodDescriptor::of::<manager::Status>(),
        MethodDescriptor::of::<manager::ResumeSummaryMethod>(),
        // quality runner + gates (Phase 2)
        MethodDescriptor::of::<quality::Detect>(),
        MethodDescriptor::of::<quality::GetProfile>(),
        MethodDescriptor::of::<quality::SetProfile>(),
        MethodDescriptor::of::<quality::Run>(),
        MethodDescriptor::of::<quality::Runs>(),
        MethodDescriptor::of::<quality::GetRun>(),
        MethodDescriptor::of::<quality::Cancel>(),
        MethodDescriptor::of::<quality::Gates>(),
        MethodDescriptor::of::<quality::SetGates>(),
        MethodDescriptor::of::<quality::Evaluate>(),
        // review-consensus (Phase 2)
        MethodDescriptor::of::<reviews::Request>(),
        MethodDescriptor::of::<reviews::List>(),
        MethodDescriptor::of::<reviews::Get>(),
        MethodDescriptor::of::<reviews::ResolveFinding>(),
        MethodDescriptor::of::<reviews::Adversarial>(),
        MethodDescriptor::of::<consensus::Run>(),
        MethodDescriptor::of::<consensus::List>(),
        MethodDescriptor::of::<consensus::Get>(),
        // architecture map + execution replay (Phase 2)
        MethodDescriptor::of::<architecture::Map>(),
        MethodDescriptor::of::<architecture::Refresh>(),
        MethodDescriptor::of::<architecture::Diff>(),
        MethodDescriptor::of::<replay::Runs>(),
        MethodDescriptor::of::<replay::Timeline>(),
        MethodDescriptor::of::<replay::Step>(),
        // Merge Manager (Phase 2)
        MethodDescriptor::of::<merge::Propose>(),
        MethodDescriptor::of::<merge::Get>(),
        MethodDescriptor::of::<merge::List>(),
        MethodDescriptor::of::<merge::Reorder>(),
        MethodDescriptor::of::<merge::Execute>(),
        MethodDescriptor::of::<merge::Abort>(),
        MethodDescriptor::of::<merge::ResolveConflict>(),
        MethodDescriptor::of::<merge::Policy>(),
        MethodDescriptor::of::<merge::SetPolicy>(),
        // context optimizer + benchmarks (Phase 2)
        MethodDescriptor::of::<context::Preview>(),
        MethodDescriptor::of::<context::Explain>(),
        MethodDescriptor::of::<benchmarks::Models>(),
        MethodDescriptor::of::<benchmarks::Agents>(),
        MethodDescriptor::of::<benchmarks::Records>(),
        // parallel execution scheduler (Phase 2)
        MethodDescriptor::of::<scheduler::Status>(),
        MethodDescriptor::of::<scheduler::SetLimits>(),
        MethodDescriptor::of::<scheduler::Explain>(),
        // teams + AI Product Manager (Phase 2)
        MethodDescriptor::of::<teams::List>(),
        MethodDescriptor::of::<teams::Get>(),
        MethodDescriptor::of::<teams::Create>(),
        MethodDescriptor::of::<teams::Update>(),
        MethodDescriptor::of::<teams::Delete>(),
        MethodDescriptor::of::<teams::Assign>(),
        MethodDescriptor::of::<pm::Draft>(),
        MethodDescriptor::of::<pm::Get>(),
        MethodDescriptor::of::<pm::List>(),
        MethodDescriptor::of::<pm::Update>(),
        MethodDescriptor::of::<pm::Approve>(),
        MethodDescriptor::of::<pm::Discard>(),
        // quality pipeline + self-healing (Phase 2)
        MethodDescriptor::of::<pipeline::Get>(),
        MethodDescriptor::of::<pipeline::List>(),
        MethodDescriptor::of::<pipeline::Start>(),
        MethodDescriptor::of::<pipeline::GetConfig>(),
        MethodDescriptor::of::<pipeline::SetConfig>(),
        // theme engine (Phase 3)
        MethodDescriptor::of::<ui::GetConfig>(),
        MethodDescriptor::of::<ui::SetConfig>(),
        MethodDescriptor::of::<ui::Themes>(),
        MethodDescriptor::of::<ui::SaveTheme>(),
        MethodDescriptor::of::<ui::DeleteTheme>(),
        // layout-multimonitor (Phase 3): layouts per device
        MethodDescriptor::of::<layouts::Device>(),
        MethodDescriptor::of::<layouts::List>(),
        MethodDescriptor::of::<layouts::Save>(),
        MethodDescriptor::of::<layouts::Delete>(),
        MethodDescriptor::of::<layouts::Rename>(),
        MethodDescriptor::of::<layouts::SetActive>(),
        // Phase 3 (hud-perf-aiui): validated UI patches + host power.
        MethodDescriptor::of::<ui::PreviewPatch>(),
        MethodDescriptor::of::<ui::ApplyPatch>(),
        MethodDescriptor::of::<nodes::Power>(),
        // mission-control (Phase 3)
        MethodDescriptor::of::<dashboard::Snapshot>(),
        MethodDescriptor::of::<dashboard::Health>(),
        // voice-sound (Phase 3)
        MethodDescriptor::of::<voice::GetConfig>(),
        MethodDescriptor::of::<voice::SetConfig>(),
        MethodDescriptor::of::<voice::SetConsent>(),
        MethodDescriptor::of::<voice::Transcribe>(),
        MethodDescriptor::of::<voice::Synthesize>(),
        MethodDescriptor::of::<voice::RecordCommand>(),
        MethodDescriptor::of::<voice::Phrase>(),
        MethodDescriptor::of::<voice::ListEngines>(),
        MethodDescriptor::of::<voice::SetEngineKey>(),
        MethodDescriptor::of::<voice::ListModels>(),
        MethodDescriptor::of::<voice::DownloadModel>(),
        MethodDescriptor::of::<voice::CancelDownload>(),
        MethodDescriptor::of::<voice::RemoveModel>(),
        MethodDescriptor::of::<voice::BargeStart>(),
        MethodDescriptor::of::<voice::BargeFeed>(),
        MethodDescriptor::of::<voice::BargeStop>(),
        MethodDescriptor::of::<voice::VerifyModel>(),
        // embedded VS Code (VSCodium REH web server)
        MethodDescriptor::of::<vscode::Status>(),
        MethodDescriptor::of::<vscode::CheckUpdate>(),
        MethodDescriptor::of::<vscode::Install>(),
        MethodDescriptor::of::<vscode::CancelInstall>(),
        MethodDescriptor::of::<vscode::Uninstall>(),
        MethodDescriptor::of::<vscode::Start>(),
        MethodDescriptor::of::<vscode::Stop>(),
        MethodDescriptor::of::<vscode::KeepAlive>(),
        MethodDescriptor::of::<vscode::SetConfig>(),
        MethodDescriptor::of::<vscode::Logs>(),
        MethodDescriptor::of::<vscode::ListExtensions>(),
        MethodDescriptor::of::<vscode::InstallExtension>(),
        MethodDescriptor::of::<vscode::Commands>(),
        MethodDescriptor::of::<vscode::Execute>(),
        MethodDescriptor::of::<vscode::OpenView>(),
        MethodDescriptor::of::<vscode::OpenFile>(),
        MethodDescriptor::of::<vscode::Tasks>(),
        MethodDescriptor::of::<vscode::RunTask>(),
        MethodDescriptor::of::<vscode::UninstallExtension>(),
        MethodDescriptor::of::<vscode::InstallVsix>(),
        MethodDescriptor::of::<vscode::UpdateExtensions>(),
        MethodDescriptor::of::<vscode::SetExtensionEnabled>(),
        MethodDescriptor::of::<vscode::SyncTheme>(),
        // VS Code extensions in the native editor + language servers (ADR-0025)
        MethodDescriptor::of::<extensions::Search>(),
        MethodDescriptor::of::<extensions::Details>(),
        MethodDescriptor::of::<extensions::Icon>(),
        MethodDescriptor::of::<extensions::Install>(),
        MethodDescriptor::of::<extensions::InstallVsix>(),
        MethodDescriptor::of::<extensions::List>(),
        MethodDescriptor::of::<extensions::SetEnabled>(),
        MethodDescriptor::of::<extensions::Uninstall>(),
        MethodDescriptor::of::<extensions::Readme>(),
        MethodDescriptor::of::<extensions::Theme>(),
        MethodDescriptor::of::<extensions::IconTheme>(),
        MethodDescriptor::of::<extensions::ReadAsset>(),
        MethodDescriptor::of::<extensions::LanguageConfig>(),
        MethodDescriptor::of::<extensions::Snippets>(),
        MethodDescriptor::of::<extensions::GetPrefs>(),
        MethodDescriptor::of::<extensions::SetPrefs>(),
        MethodDescriptor::of::<lsp::Servers>(),
        MethodDescriptor::of::<lsp::Start>(),
        MethodDescriptor::of::<lsp::Send>(),
        MethodDescriptor::of::<lsp::Stop>(),
        MethodDescriptor::of::<lsp::Revoke>(),
        // Claude Code panel (official `claude` CLI, stream-json)
        MethodDescriptor::of::<claude_code::Status>(),
        MethodDescriptor::of::<claude_code::Sessions>(),
        MethodDescriptor::of::<claude_code::Start>(),
        MethodDescriptor::of::<claude_code::Send>(),
        MethodDescriptor::of::<claude_code::Interrupt>(),
        MethodDescriptor::of::<claude_code::SetMode>(),
        MethodDescriptor::of::<claude_code::SetModel>(),
        MethodDescriptor::of::<claude_code::RespondPermission>(),
        MethodDescriptor::of::<claude_code::Stop>(),
        MethodDescriptor::of::<claude_code::LoginInTerminal>(),
        MethodDescriptor::of::<claude_code::SetBinaryPath>(),
        MethodDescriptor::of::<claude_code::Transcript>(),
        // Claude Code as Orkestr's engine (provider, routing, sub-agents)
        MethodDescriptor::of::<claude_engine::Status>(),
        MethodDescriptor::of::<claude_engine::UseForEverything>(),
        MethodDescriptor::of::<claude_engine::SetModel>(),
        MethodDescriptor::of::<claude_engine::Agents>(),
        MethodDescriptor::of::<claude_engine::SaveAgent>(),
        MethodDescriptor::of::<claude_engine::DeleteAgent>(),
        MethodDescriptor::of::<claude_code::Capabilities>(),
        MethodDescriptor::of::<claude_code::Usage>(),
        MethodDescriptor::of::<claude_code::ContextUsage>(),
        MethodDescriptor::of::<claude_code::McpStatus>(),
        MethodDescriptor::of::<claude_code::SetThinking>(),
        MethodDescriptor::of::<claude_code::SetChatMeta>(),
        MethodDescriptor::of::<claude_code::OpenInTerminal>(),
        MethodDescriptor::of::<claude_code::Rewind>(),
        // Codex (ChatGPT subscription) + parallel engines (ADR-0047)
        MethodDescriptor::of::<codex::Status>(),
        MethodDescriptor::of::<codex::Install>(),
        MethodDescriptor::of::<codex::Login>(),
        MethodDescriptor::of::<codex::LoginCancel>(),
        MethodDescriptor::of::<codex::Logout>(),
        MethodDescriptor::of::<codex::OpenInTerminal>(),
        MethodDescriptor::of::<codex::Limits>(),
        MethodDescriptor::of::<codex::Models>(),
        MethodDescriptor::of::<codex::Threads>(),
        MethodDescriptor::of::<codex::Transcript>(),
        MethodDescriptor::of::<codex::Start>(),
        MethodDescriptor::of::<codex::Send>(),
        MethodDescriptor::of::<codex::Interrupt>(),
        MethodDescriptor::of::<codex::Stop>(),
        MethodDescriptor::of::<codex::Compact>(),
        MethodDescriptor::of::<codex::SetOptions>(),
        MethodDescriptor::of::<codex::RespondApproval>(),
        MethodDescriptor::of::<codex::Templates>(),
        MethodDescriptor::of::<codex::EnginesStatusMethod>(),
        MethodDescriptor::of::<codex::EnginesSetConfig>(),
        // remote access, sync, Web Push (Phase 4)
        MethodDescriptor::of::<remote::Enable>(),
        MethodDescriptor::of::<remote::Disable>(),
        MethodDescriptor::of::<remote::Status>(),
        MethodDescriptor::of::<remote::RevokeAllSessions>(),
        MethodDescriptor::of::<remote::DevicesStartPairing>(),
        MethodDescriptor::of::<remote::DevicesApprove>(),
        MethodDescriptor::of::<remote::DevicesList>(),
        MethodDescriptor::of::<remote::DevicesRevoke>(),
        MethodDescriptor::of::<remote::DevicesRegisterStepUp>(),
        MethodDescriptor::of::<sync::Configure>(),
        MethodDescriptor::of::<sync::Status>(),
        MethodDescriptor::of::<sync::Now>(),
        MethodDescriptor::of::<sync::ContinueOn>(),
        MethodDescriptor::of::<sync::Resume>(),
        MethodDescriptor::of::<sync::ListConflicts>(),
        MethodDescriptor::of::<sync::ResolveConflict>(),
        MethodDescriptor::of::<sync::RotateKeys>(),
        MethodDescriptor::of::<push::VapidKey>(),
        MethodDescriptor::of::<push::Subscribe>(),
        MethodDescriptor::of::<push::Unsubscribe>(),
        MethodDescriptor::of::<push::Test>(),
        MethodDescriptor::of::<push::RegisterNative>(),
        // multi-node (Phase 6, ADR-0033 / ADR-0039)
        MethodDescriptor::of::<nodes::Enroll>(),
        MethodDescriptor::of::<nodes::Revoke>(),
        MethodDescriptor::of::<nodes::Drain>(),
        MethodDescriptor::of::<nodes::SetPolicy>(),
        MethodDescriptor::of::<nodes::Hello>(),
        MethodDescriptor::of::<nodes::Heartbeat>(),
        MethodDescriptor::of::<jobs::Submit>(),
        MethodDescriptor::of::<jobs::List>(),
        MethodDescriptor::of::<jobs::Get>(),
        MethodDescriptor::of::<jobs::Migrate>(),
        MethodDescriptor::of::<jobs::Cancel>(),
        MethodDescriptor::of::<jobs::Offer>(),
        MethodDescriptor::of::<jobs::Drain>(),
        MethodDescriptor::of::<jobs::JobCancel>(),
        MethodDescriptor::of::<models::List>(),
        MethodDescriptor::of::<models::Import>(),
        MethodDescriptor::of::<models::Distribute>(),
        MethodDescriptor::of::<models::BlobHas>(),
        MethodDescriptor::of::<models::BlobPut>(),
        MethodDescriptor::of::<models::BlobGet>(),
        MethodDescriptor::of::<models::ModelInstall>(),
        // ecosystem (Phase 7, ADR-0034 / 0040 / 0041 / 0042)
        MethodDescriptor::of::<plugins::List>(),
        MethodDescriptor::of::<plugins::Get>(),
        MethodDescriptor::of::<plugins::Install>(),
        MethodDescriptor::of::<plugins::Grant>(),
        MethodDescriptor::of::<plugins::Uninstall>(),
        MethodDescriptor::of::<plugins::Enable>(),
        MethodDescriptor::of::<plugins::Disable>(),
        MethodDescriptor::of::<plugins::KillAll>(),
        MethodDescriptor::of::<plugins::SetSafeMode>(),
        MethodDescriptor::of::<plugins::Invoke>(),
        MethodDescriptor::of::<plugins::Logs>(),
        MethodDescriptor::of::<marketplace::Sources>(),
        MethodDescriptor::of::<marketplace::AddSource>(),
        MethodDescriptor::of::<marketplace::RemoveSource>(),
        MethodDescriptor::of::<marketplace::Refresh>(),
        MethodDescriptor::of::<marketplace::Search>(),
        MethodDescriptor::of::<marketplace::Get>(),
        MethodDescriptor::of::<marketplace::Install>(),
        MethodDescriptor::of::<marketplace::Publish>(),
        MethodDescriptor::of::<marketplace::Keys>(),
        MethodDescriptor::of::<marketplace::TrustKey>(),
        MethodDescriptor::of::<marketplace::UntrustKey>(),
        MethodDescriptor::of::<marketplace::Installed>(),
        MethodDescriptor::of::<marketplace::Uninstall>(),
        MethodDescriptor::of::<dashboards::List>(),
        MethodDescriptor::of::<dashboards::Get>(),
        MethodDescriptor::of::<dashboards::Save>(),
        MethodDescriptor::of::<dashboards::Delete>(),
        MethodDescriptor::of::<widgets::List>(),
        MethodDescriptor::of::<widgets::Bundle>(),
        MethodDescriptor::of::<deploy::EnvironmentsList>(),
        MethodDescriptor::of::<deploy::EnvironmentsCreate>(),
        MethodDescriptor::of::<deploy::EnvironmentsUpdate>(),
        MethodDescriptor::of::<deploy::EnvironmentsDelete>(),
        MethodDescriptor::of::<deploy::Adapters>(),
        MethodDescriptor::of::<deploy::Plan>(),
        MethodDescriptor::of::<deploy::Start>(),
        MethodDescriptor::of::<deploy::Cancel>(),
        MethodDescriptor::of::<deploy::List>(),
        MethodDescriptor::of::<deploy::Get>(),
        MethodDescriptor::of::<deploy::Logs>(),
        MethodDescriptor::of::<deploy::Rollback>(),
        MethodDescriptor::of::<monitor::Overview>(),
        MethodDescriptor::of::<monitor::Metrics>(),
        MethodDescriptor::of::<monitor::ChecksList>(),
        MethodDescriptor::of::<monitor::CheckUpsert>(),
        MethodDescriptor::of::<monitor::CheckDelete>(),
        MethodDescriptor::of::<monitor::CheckRun>(),
        MethodDescriptor::of::<monitor::LogSources>(),
        MethodDescriptor::of::<monitor::Logs>(),
        MethodDescriptor::of::<monitor::Ingest>(),
        MethodDescriptor::of::<monitor::Alerts>(),
        MethodDescriptor::of::<monitor::AckAlert>(),
        MethodDescriptor::of::<monitor::CloseAlert>(),
        MethodDescriptor::of::<monitor::Rules>(),
        MethodDescriptor::of::<monitor::RuleUpsert>(),
        MethodDescriptor::of::<monitor::RuleDelete>(),
        MethodDescriptor::of::<monitor::SourceAdd>(),
        MethodDescriptor::of::<monitor::SourceRemove>(),
        MethodDescriptor::of::<detective::Open>(),
        MethodDescriptor::of::<detective::List>(),
        MethodDescriptor::of::<detective::Get>(),
        MethodDescriptor::of::<detective::ApproveFix>(),
        MethodDescriptor::of::<detective::ApproveMerge>(),
        MethodDescriptor::of::<detective::Cancel>(),
        MethodDescriptor::of::<detective::Settings>(),
        MethodDescriptor::of::<detective::SetSettings>(),
        // computer assistant (ADR-0035): local only
        MethodDescriptor::of::<computer::Status>(),
        MethodDescriptor::of::<computer::Handle>(),
        MethodDescriptor::of::<computer::Match>(),
        MethodDescriptor::of::<computer::Run>(),
        MethodDescriptor::of::<computer::Execute>(),
        MethodDescriptor::of::<computer::Confirm>(),
        MethodDescriptor::of::<computer::Plan>(),
        MethodDescriptor::of::<computer::ApprovePlan>(),
        MethodDescriptor::of::<computer::RememberPlan>(),
        MethodDescriptor::of::<computer::Catalogue>(),
        MethodDescriptor::of::<computer::ListSets>(),
        MethodDescriptor::of::<computer::GetSet>(),
        MethodDescriptor::of::<computer::SaveSet>(),
        MethodDescriptor::of::<computer::DeleteSet>(),
        MethodDescriptor::of::<computer::SetEnabled>(),
        MethodDescriptor::of::<computer::ExportSet>(),
        MethodDescriptor::of::<computer::ImportSet>(),
        MethodDescriptor::of::<computer::Windows>(),
        MethodDescriptor::of::<computer::Processes>(),
        MethodDescriptor::of::<computer::Stop>(),
        MethodDescriptor::of::<computer::History>(),
        // Jarvis persona & conversation (ADR-0049): local only
        MethodDescriptor::of::<jarvis::GetConfig>(),
        MethodDescriptor::of::<jarvis::SetConfig>(),
        MethodDescriptor::of::<jarvis::Match>(),
        MethodDescriptor::of::<jarvis::Chat>(),
        MethodDescriptor::of::<jarvis::Cancel>(),
        MethodDescriptor::of::<jarvis::History>(),
        MethodDescriptor::of::<jarvis::Record>(),
        MethodDescriptor::of::<jarvis::Forget>(),
        // cursor capture mode (ADR-0050): local only (computer area)
        MethodDescriptor::of::<cursor::CursorStatusMethod>(),
        MethodDescriptor::of::<cursor::CursorStart>(),
        MethodDescriptor::of::<cursor::CursorStop>(),
        MethodDescriptor::of::<cursor::CursorPause>(),
        MethodDescriptor::of::<cursor::CursorResume>(),
        MethodDescriptor::of::<cursor::CursorAnswer>(),
        MethodDescriptor::of::<cursor::CursorConfirm>(),
        MethodDescriptor::of::<cursor::CursorConsent>(),
        MethodDescriptor::of::<cursor::CursorSetSettings>(),
        MethodDescriptor::of::<cursor::CursorScreenshot>(),
        // Orkestr 2.0 modules (core area, always available)
        MethodDescriptor::of::<modules::List>(),
        MethodDescriptor::of::<modules::SetEnabled>(),
    ]
}

/// Checks a method name has the `<area>.<verb>` shape with a lowerCamel verb.
#[must_use]
pub fn is_valid_method_name(name: &str) -> bool {
    let Some((area, verb)) = name.split_once('.') else {
        return false;
    };
    let lower_ident = |s: &str| {
        let mut chars = s.chars();
        matches!(chars.next(), Some(c) if c.is_ascii_lowercase()) && chars.all(|c| c.is_ascii_alphanumeric())
    };
    lower_ident(area) && lower_ident(verb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_names_are_valid_and_unique() {
        let reg = registry();
        let mut names: Vec<_> = reg.iter().map(|m| m.name).collect();
        for n in &names {
            assert!(is_valid_method_name(n), "bad method name {n}");
        }
        names.sort_unstable();
        let len = names.len();
        names.dedup();
        assert_eq!(len, names.len(), "duplicate method names");
    }

    #[test]
    fn name_validation() {
        assert!(is_valid_method_name("projects.list"));
        assert!(is_valid_method_name("emergency.stopAll"));
        assert!(!is_valid_method_name("Projects.list"));
        assert!(!is_valid_method_name("projects"));
        assert!(!is_valid_method_name("projects.list.x"));
    }
}
