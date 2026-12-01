//! Error type of the crate.

use orkestr_plugins::PluginError;
use orkestr_protocol::RpcError;

/// Errors of the module host.
#[derive(Debug, thiserror::Error)]
pub enum ModuleError {
    /// Unknown module.
    #[error("module not found: {0}")]
    NotFound(String),
    /// Invalid input.
    #[error("invalid: {0}")]
    Invalid(String),
    /// Refused (permissions not accepted, forbidden method, quarantine...).
    #[error("denied: {0}")]
    Denied(String),
    /// Conflicting state (downgrade, changed package, already running...).
    #[error("conflict: {0}")]
    Conflict(String),
    /// Package / manifest invalid.
    #[error("invalid module package: {0}")]
    Package(String),
    /// Signature missing / invalid / untrusted.
    #[error("signature: {0}")]
    Signature(String),
    /// Unsupported module ABI.
    #[error("unsupported module ABI {0}")]
    Abi(u32),
    /// The backend process could not be started.
    #[error("backend: {0}")]
    Backend(String),
    /// Storage failure.
    #[error("storage: {0}")]
    Storage(#[from] orkestr_storage::StorageError),
    /// I/O failure.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// Internal failure.
    #[error("internal: {0}")]
    Internal(String),
}

impl From<PluginError> for ModuleError {
    fn from(e: PluginError) -> Self {
        match e {
            PluginError::Package(m) => Self::Package(m),
            PluginError::Signature(m) => Self::Signature(m),
            PluginError::Storage(s) => Self::Storage(s),
            PluginError::Io(io) => Self::Io(io),
            PluginError::Denied(m) => Self::Denied(m),
            PluginError::NotFound(m) => Self::NotFound(m),
            PluginError::Invalid(m) => Self::Invalid(m),
            PluginError::Conflict(m) => Self::Conflict(m),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<orkestr_platform::PlatformError> for ModuleError {
    fn from(e: orkestr_platform::PlatformError) -> Self {
        Self::Backend(e.to_string())
    }
}

impl From<ModuleError> for RpcError {
    fn from(e: ModuleError) -> Self {
        match e {
            ModuleError::NotFound(m) => RpcError::not_found(m),
            ModuleError::Invalid(m) => RpcError::bad_request(m),
            ModuleError::Denied(m) => RpcError::forbidden(m),
            ModuleError::Conflict(m) => RpcError::conflict(m),
            e @ (ModuleError::Package(_) | ModuleError::Signature(_) | ModuleError::Abi(_)) => {
                RpcError::bad_request(e.to_string())
            }
            other => RpcError::internal(other.to_string()),
        }
    }
}

/// Result alias.
pub type ModuleResult<T> = Result<T, ModuleError>;
