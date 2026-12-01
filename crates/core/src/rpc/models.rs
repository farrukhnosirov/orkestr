//! Local model store + distribution (`models.*`) and the worker-side blob
//! transfer / install methods (`node.blobHas|blobPut|blobGet|modelInstall`)
//! (Phase 6, ADR-0039). **Owner: WP-D.**
//!
//! * Blobs live in the shared [`FsBlobStore`] of this core
//!   (`ORKESTR_HOME/blobs/sha256/<hex>`), obtained with [`blob_store`] — WP-C
//!   uses the same instance for checkpoint/artifact blobs.
//! * Installed models are indexed by [`orkestr_node::models::ModelStore`]
//!   (`ORKESTR_HOME/models`). For scheduling, the heartbeat / hello (WP-A)
//!   reports [`local_models`] (→ `NodeInfo.localModels.models`) and
//!   [`installed_digests`] (→ `NodeSnapshot.modelDigests`).
//! * `models.distribute` needs coordinator → worker links. **Integrator:**
//!   call [`set_link_provider`] once at startup with a [`LinkProvider`] backed
//!   by the WP-A connector/registry (tests use [`StaticLinks`] with
//!   `LoopbackLink`s). Without a provider every target fails with
//!   "node links not wired".
//! * `node.*` methods are coordinator-only for remote callers via
//!   `MethodPolicy::worker()` (protocol policy table).
//!
//! Progress: per-layer transfer progress is logged (`tracing`); one
//! `ModelDistributed` event is published per target node.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use orkestr_domain::NodeId;
use orkestr_node::blobs::{BlobError, FsBlobStore};
use orkestr_node::models::{self as store, ModelError, ModelStore};
use orkestr_node::{NodeError, NodeLink};
use orkestr_protocol::methods::models as m;
use orkestr_protocol::methods::nodes::LocalModel;
use orkestr_protocol::RpcError;
use parking_lot::{Mutex, RwLock};

use super::{RpcContext, RpcRouter};
use crate::services::Services;

/// Opens coordinator → worker links for `models.distribute`.
#[async_trait]
pub trait LinkProvider: Send + Sync {
    /// Link to `node_id` (enrolled worker).
    async fn link(&self, node_id: NodeId) -> Result<Arc<dyn NodeLink>, NodeError>;
}

/// A fixed set of links (tests, simple setups).
#[derive(Default)]
pub struct StaticLinks(pub HashMap<NodeId, Arc<dyn NodeLink>>);

#[async_trait]
impl LinkProvider for StaticLinks {
    async fn link(&self, node_id: NodeId) -> Result<Arc<dyn NodeLink>, NodeError> {
        self.0.get(&node_id).cloned().ok_or(NodeError::NotFound(node_id))
    }
}

struct ModelHost {
    blobs: Arc<FsBlobStore>,
    links: RwLock<Option<Arc<dyn LinkProvider>>>,
}

/// Per-core state keyed by data dir (several cores may share one process in tests).
fn hosts() -> &'static Mutex<HashMap<PathBuf, Arc<ModelHost>>> {
    static HOSTS: OnceLock<Mutex<HashMap<PathBuf, Arc<ModelHost>>>> = OnceLock::new();
    HOSTS.get_or_init(Mutex::default)
}

fn host(services: &Services) -> Result<Arc<ModelHost>, RpcError> {
    let home = home(services);
    let mut map = hosts().lock();
    if let Some(h) = map.get(home) {
        return Ok(Arc::clone(h));
    }
    let blobs = Arc::new(FsBlobStore::open(home).map_err(blob_err)?);
    let h = Arc::new(ModelHost { blobs, links: RwLock::new(None) });
    map.insert(home.to_path_buf(), Arc::clone(&h));
    Ok(h)
}

fn home(services: &Services) -> &Path {
    &services.paths.data_dir
}

/// The shared blob store of this core (`ORKESTR_HOME/blobs`).
///
/// # Errors
/// Directory creation failure.
pub fn blob_store(services: &Services) -> Result<Arc<FsBlobStore>, RpcError> {
    Ok(Arc::clone(&host(services)?.blobs))
}

/// Installs the link provider used by `models.distribute` (integrator: WP-A).
///
/// # Errors
/// Directory creation failure of the blob store.
pub fn set_link_provider(services: &Services, provider: Arc<dyn LinkProvider>) -> Result<(), RpcError> {
    *host(services)?.links.write() = Some(provider);
    Ok(())
}

/// The link provider installed with [`set_link_provider`] (`models.distribute`).
///
/// # Errors
/// Directory creation failure of the blob store.
pub fn link_provider(services: &Services) -> Result<Option<Arc<dyn LinkProvider>>, RpcError> {
    Ok(host(services)?.links.read().clone())
}

/// Installed models of this core as `NodeInfo.localModels.models` rows.
#[must_use]
pub fn local_models(services: &Services) -> Vec<LocalModel> {
    store::local_models(home(services))
}

/// Manifest digests of installed models (`NodeSnapshot.modelDigests`).
#[must_use]
pub fn installed_digests(services: &Services) -> Vec<orkestr_domain::Digest> {
    store::installed_digests(home(services))
}

/// Maps a blob-store error onto an RPC error.
#[must_use]
pub fn blob_err(e: BlobError) -> RpcError {
    match e {
        BlobError::InvalidDigest(_) | BlobError::ChunkTooLarge(_) | BlobError::TooLarge(_) => {
            RpcError::bad_request(e.to_string())
        }
        BlobError::BadOffset { .. } | BlobError::DigestMismatch(_) => RpcError::conflict(e.to_string()),
        BlobError::NotFound(_) => RpcError::not_found(e.to_string()),
        BlobError::Unimplemented(f) => RpcError::unimplemented_feature(f),
        BlobError::Io(_) | BlobError::Transfer(_) => RpcError::internal(e.to_string()),
    }
}

/// Maps a model-store error onto an RPC error.
#[must_use]
pub fn model_err(e: ModelError) -> RpcError {
    match e {
        ModelError::Invalid(_) => RpcError::bad_request(e.to_string()),
        ModelError::DigestMismatch { .. } | ModelError::MissingLayer(_) | ModelError::LayerSize { .. } => {
            RpcError::conflict(e.to_string())
        }
        ModelError::NotFound(_) => RpcError::not_found(e.to_string()),
        ModelError::Blob(b) => blob_err(b),
        ModelError::Io(_) => RpcError::internal(e.to_string()),
    }
}

/// The model store of this core (`ORKESTR_HOME/models`).
///
/// # Errors
/// The store cannot be opened.
pub fn model_store(services: &Services) -> Result<ModelStore, RpcError> {
    ModelStore::open(home(services)).map_err(model_err)
}

/// Registers the core part of the area (`models.list`, `models.import`;
/// `models.distribute` and the worker-side `node.blob*` / `node.modelInstall`
/// belong to the `cluster` module crate, which uses the helpers above).
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::List, _, _>(|ctx: RpcContext, _p| async move {
            Ok(m::ListModelsResult { models: model_store(&ctx.services)?.list() })
        })
        .method::<m::Import, _, _>(import);
}

async fn import(ctx: RpcContext, p: m::ImportModelParams) -> Result<m::ModelResult, RpcError> {
    let blobs = blob_store(&ctx.services)?;
    let ms = model_store(&ctx.services)?;
    let model = match (p.path.as_deref(), p.mock_size_bytes) {
        (None, Some(size)) => store::import_mock(&ms, blobs.as_ref(), blobs.staging_dir(), &p.name, &p.tag, size).await,
        (Some(path), None) => {
            let ollama = orkestr_node::ollama::find_binary();
            let root = home(&ctx.services).join("import");
            store::import_gguf_file(&ms, blobs.as_ref(), &root, Path::new(path), &p.name, &p.tag, ollama.as_deref())
                .await
        }
        _ => return Err(RpcError::bad_request("exactly one of `path` or `mockSizeBytes` is required")),
    }
    .map_err(model_err)?;
    Ok(m::ModelResult { model })
}
