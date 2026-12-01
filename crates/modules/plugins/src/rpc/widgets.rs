//! Widget catalogue + sandboxed bundles (`widgets.*`, ADR-0034). **Owner: WP3.**
//!
//! The catalogue logic (built-ins, binding allowlist, bundles) lives in the
//! core ([`orkestr_core::widgets`], shared with the `dashboards` module);
//! plugin widgets come from the [`PluginWidgets`] source this module publishes.

use async_trait::async_trait;
use orkestr_core::rpc::{RpcContext, RpcRouter};
use orkestr_core::widgets::{self, PluginWidget, PluginWidgetSource};
use orkestr_plugins::PluginService;
use orkestr_protocol::RpcError;
use std::sync::Arc;

use crate::methods::widgets::{self as m, WidgetBundleParams};

/// Plugin widgets over the plugin host: widgets of enabled `Widget` plugins
/// and their entry HTML read from the verified, extracted package (refused
/// in safe mode).
pub(crate) struct ServicePluginWidgets(pub(crate) Arc<PluginService>);

#[async_trait]
impl PluginWidgetSource for ServicePluginWidgets {
    async fn widgets(&self) -> Result<Vec<PluginWidget>, RpcError> {
        let widgets = match self.0.widgets().await {
            Ok(w) => w,
            Err(e) => {
                tracing::debug!(error = %e, "plugin widgets unavailable");
                return Ok(Vec::new());
            }
        };
        Ok(widgets
            .into_iter()
            .map(|w| PluginWidget { plugin_id: w.plugin_id, package_id: w.package_id, decl: w.widget })
            .collect())
    }

    async fn html(&self, widget: &PluginWidget) -> Result<String, RpcError> {
        Ok(self.0.widget_html(&widget.plugin_id.to_string(), &widget.decl.id).await?)
    }
}

/// Registers the area.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::List, _, _>(|ctx: RpcContext, _| async move { widgets::list(&ctx.services).await })
        .method::<m::Bundle, _, _>(|ctx: RpcContext, p: WidgetBundleParams| async move {
            widgets::bundle_with(widgets::source(&ctx.services).as_ref(), &p).await
        });
}
