//! `jarvis.*` method markers and policies (types: `orkestr_computer::api::jarvis`).
//! Jarvis speaks for this machine's user: the whole area is local-only (ADR-0049).

#[allow(clippy::wildcard_imports)]
pub use orkestr_computer::api::jarvis::*;
use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `jarvis.getConfig`.
    GetConfig, "jarvis.getConfig", Empty, JarvisConfigResult
);
rpc_method!(
    /// `jarvis.setConfig`.
    SetConfig, "jarvis.setConfig", SetJarvisConfigParams, JarvisConfigResult
);
rpc_method!(
    /// `jarvis.match`: small talk / FAQ from the local template bank.
    Match, "jarvis.match", JarvisMatchParams, JarvisMatchResult
);
rpc_method!(
    /// `jarvis.chat`: AI conversation turn (streams `JarvisMessage` events).
    Chat, "jarvis.chat", JarvisChatParams, JarvisChatResult
);
rpc_method!(
    /// `jarvis.cancel`: stops a streaming reply.
    Cancel, "jarvis.cancel", JarvisCancelParams, Empty
);
rpc_method!(
    /// `jarvis.history`: the persisted conversation.
    History, "jarvis.history", JarvisHistoryParams, JarvisHistoryResult
);
rpc_method!(
    /// `jarvis.record`: adds a template / command exchange to the conversation memory.
    Record, "jarvis.record", JarvisRecordParams, Empty
);
rpc_method!(
    /// `jarvis.forget`: clears the conversation («забудь разговор»).
    Forget, "jarvis.forget", Empty, Empty
);

/// Every `jarvis.*` method with its access policy.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<GetConfig>(MethodPolicy::local()),
        ModuleMethod::of::<SetConfig>(MethodPolicy::local()),
        ModuleMethod::of::<Match>(MethodPolicy::local()),
        ModuleMethod::of::<Chat>(MethodPolicy::local()),
        ModuleMethod::of::<Cancel>(MethodPolicy::local()),
        ModuleMethod::of::<History>(MethodPolicy::local()),
        ModuleMethod::of::<Record>(MethodPolicy::local()),
        ModuleMethod::of::<Forget>(MethodPolicy::local()),
    ]
}
