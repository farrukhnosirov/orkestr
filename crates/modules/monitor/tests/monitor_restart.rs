//! `monitor` and its service restart in the same process (no
//! `restartRequired` any more): the module recreates the service on start.

use std::sync::Arc;

use orkestr_core::rpc::{build_router_with, Principal, RpcContext};
use orkestr_core::{CoreConfig, ModulesOverride};
use orkestr_monitor::MonitorService;
use orkestr_protocol::methods::modules::ModuleState;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn monitor_restarts_on_the_fly() {
    let dir = tempfile::tempdir().unwrap();
    let linked: Vec<Arc<dyn orkestr_core::Module>> = vec![orkestr_mod_monitor::MonitorModule::linked()];
    let cfg = CoreConfig {
        modules_override: Some(ModulesOverride::Only(vec!["monitor".into()])),
        ..CoreConfig::with_data_dir(dir.path())
    };
    let core = orkestr_core::start_with(cfg, linked.clone()).await.unwrap();
    let s = &core.services;
    let router = build_router_with(&linked);
    let ctx = RpcContext {
        services: Arc::clone(s),
        session_id: orkestr_domain::SessionId::new(),
        correlation_id: orkestr_domain::CorrelationId::new(),
        principal: Principal::Local,
    };
    router.dispatch(ctx.clone(), "monitor.overview", json!({})).await.unwrap();
    let first = s.module_service::<MonitorService>().expect("running");
    for enabled in [false, true] {
        let r = router
            .dispatch(ctx.clone(), "modules.setEnabled", json!({"id": "monitor", "enabled": enabled}))
            .await
            .unwrap();
        assert_eq!(r["restartRequired"], false, "enabled={enabled}");
    }
    assert_eq!(s.modules.state("monitor"), ModuleState::Running);
    let second = s.module_service::<MonitorService>().expect("running again");
    assert!(!Arc::ptr_eq(&first, &second), "a fresh service");
    router.dispatch(ctx, "monitor.overview", json!({})).await.unwrap();
    core.shutdown().await;
}
