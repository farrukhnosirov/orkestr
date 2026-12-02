//! `marketplace.*` — signed package registries (bundled official catalogue,
//! file directory, self-hosted HTTP at `orkestr-gateway /registry/*`),
//! publisher key trust (TOFU + pinning + revocation), search / install /
//! publish (Phase 7, ADR-0040). **Owner: WP2.**
//!
//! Orkestr 2.1: the method params / results of this area live in `orkestr_marketplace::api`;
//! what stays here is shared with the event bus, the core or other crates
//! (see `docs/modules/builtin-modules.md`, "Where a module's wire types live").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// `MarketplaceUpdated`: a source was refreshed / added / removed, or a package was installed or published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MarketplaceUpdatedPayload {
    /// Source affected (`None` = several).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_id: Option<String>,
    /// What happened (`refreshed`, `sourceAdded`, `sourceRemoved`, `installed`, `published`, `keyTrusted`, `keyUntrusted`).
    pub change: String,
}
