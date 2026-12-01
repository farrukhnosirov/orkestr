//! The `plugins` module switches on and off on the fly: stopping removes the
//! plugin tools from the agent runtime and drops the plugin host; starting
//! again creates a fresh one (no `restartRequired`). The widget catalogue of
//! the core keeps its built-ins either way.

use std::sync::Arc;

use orkestr_core::rpc::{build_router_with, Principal, RpcContext};
use orkestr_core::{CoreConfig, ModulesOverride};
use orkestr_plugins::PluginService;
use orkestr_protocol::methods::modules::ModuleState;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn plugins_stop_and_start_again_on_the_fly() {
    let dir = tempfile::tempdir().unwrap();
    let linked: Vec<Arc<dyn orkestr_core::Module>> = vec![orkestr_mod_plugins::PluginsModule::linked()];
    let cfg = CoreConfig {
        modules_override: Some(ModulesOverride::Only(vec!["plugins".into()])),
        ..CoreConfig::with_data_dir(dir.path())
    };
    let core = orkestr_core::start_with(cfg, linked.clone()).await.unwrap();
    let s = &core.services;
    assert_eq!(s.modules.state("plugins"), ModuleState::Running);
    assert!(s.module_service::<PluginService>().is_some());
    assert!(s.agents.deps().config.external_tools.get().is_some(), "plugin tools are wired");

    let router = build_router_with(&linked);
    let ctx = RpcContext {
        services: Arc::clone(s),
        session_id: orkestr_domain::SessionId::new(),
        correlation_id: orkestr_domain::CorrelationId::new(),
        principal: Principal::Local,
    };
    let list = router.dispatch(ctx.clone(), "plugins.list", json!({})).await.unwrap();
    assert_eq!(list["plugins"], json!([]));
    let widgets = router.dispatch(ctx.clone(), "widgets.list", json!({})).await.unwrap();
    assert!(widgets["widgets"].as_array().unwrap().iter().any(|w| w["id"] == "builtin:note"));

    // off: the host is gone, its tools leave the agents at once
    let r =
        router.dispatch(ctx.clone(), "modules.setEnabled", json!({"id": "plugins", "enabled": false})).await.unwrap();
    assert_eq!(r["restartRequired"], false);
    assert_eq!(s.modules.state("plugins"), ModuleState::Disabled);
    assert!(s.module_service::<PluginService>().is_none());
    assert!(s.agents.deps().config.external_tools.get().is_none(), "plugin tools removed on the fly");
    let e = router.dispatch(ctx.clone(), "plugins.list", json!({})).await.unwrap_err();
    assert_eq!(e.code.as_str(), "module_disabled");

    // on again: a fresh host, no restart needed
    let r =
        router.dispatch(ctx.clone(), "modules.setEnabled", json!({"id": "plugins", "enabled": true})).await.unwrap();
    assert_eq!(r["restartRequired"], false);
    assert_eq!(s.modules.state("plugins"), ModuleState::Running);
    assert!(s.agents.deps().config.external_tools.get().is_some());
    router.dispatch(ctx, "plugins.list", json!({})).await.unwrap();
    core.shutdown().await;
}
