//! Permission engine and persisted rules.

pub mod engine;
pub mod network;
pub mod service;

pub use engine::{
    compile_pattern, mode_default, AskReason, CheckContext, Decision, DenyReason, PermissionEngine, Resource,
    RuleEngine,
};
pub use network::{NetTarget, PolicyOutcome, WEB_SEARCH_PREFIX};
pub use service::{PermissionService, RuleFilter, MIGRATION, NETWORK_MIGRATION};
