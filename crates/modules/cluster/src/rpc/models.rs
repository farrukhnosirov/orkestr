//! Cluster part of the model store (Phase 6, ADR-0039; moved from
//! `orkestr-core`): `models.distribute` (coordinator → workers) and the
//! worker-side blob transfer / install methods
//! (`node.blobHas|blobPut|blobGet|modelInstall`). The store itself, the shared
//! blob store and the link provider stay in the core
//! (`orkestr_core::rpc::models`): `models.list` / `models.import` are core.

use base64::Engine as _;
use orkestr_core::rpc::models::{blob_err, blob_store, link_provider, model_err, model_store, LinkProvider};
use orkestr_core::rpc::{RpcContext, RpcRouter};
use orkestr_domain::NodeId;
use orkestr_node::blobs::{push_blob_counted, BlobError, BlobStore};
use orkestr_node::link::call_typed;
use orkestr_node::models as store;
use orkestr_protocol::event::EventKind;
use orkestr_protocol::methods::models as m;
use orkestr_protocol::{NewEvent, RpcError};

/// Registers `models.distribute` and the worker-side `node.*` model methods.
pub fn register(router: &mut RpcRouter) {
    router
        .method::<m::Distribute, _, _>(distribute)
        .method::<m::BlobHas, _, _>(|ctx: RpcContext, p: m::BlobHasParams| async move {
            if !p.digest.is_valid() {
                return Err(RpcError::bad_request(format!("invalid digest {}", p.digest)));
            }
            let blobs = blob_store(&ctx.services)?;
            Ok(m::BlobHasResult { present: blobs.has(&p.digest).await, received: blobs.received(&p.digest).await })
        })
        .method::<m::BlobPut, _, _>(|ctx: RpcContext, p: m::BlobPutParams| async move {
            // Reject oversize payloads before decoding.
            if p.data.len() > (m::BLOB_CHUNK_SIZE as usize).div_ceil(3) * 4 {
                return Err(blob_err(BlobError::ChunkTooLarge(p.data.len() / 4 * 3)));
            }
            let data = base64::engine::general_purpose::STANDARD
                .decode(p.data.as_bytes())
                .map_err(|e| RpcError::bad_request(format!("invalid base64: {e}")))?;
            let blobs = blob_store(&ctx.services)?;
            let received = blobs.put_chunk(&p.digest, p.offset, p.total, &data).await.map_err(blob_err)?;
            let complete = received == p.total && blobs.has(&p.digest).await;
            Ok(m::BlobPutResult { received, complete })
        })
        .method::<m::BlobGet, _, _>(|ctx: RpcContext, p: m::BlobGetParams| async move {
            let blobs = blob_store(&ctx.services)?;
            let total = blobs.size(&p.digest).await.ok_or_else(|| blob_err(BlobError::NotFound(p.digest.clone())))?;
            let data = blobs.get_chunk(&p.digest, p.offset, p.len).await.map_err(blob_err)?;
            Ok(m::BlobGetResult { total, data: base64::engine::general_purpose::STANDARD.encode(data) })
        })
        .method::<m::ModelInstall, _, _>(|ctx: RpcContext, p: m::ModelInstallParams| async move {
            let blobs = blob_store(&ctx.services)?;
            let ollama = orkestr_node::ollama::find_binary();
            let model = store::install(&model_store(&ctx.services)?, blobs.as_ref(), &p.manifest, &p.digest, ollama.as_deref())
                .await
                .map_err(model_err)?;
            tracing::info!(model = %model.model_ref, digest = %model.digest, ollama = model.ollama_installed, "model installed");
            Ok(m::ModelResult { model })
        });
}

/// Maximum targets of one `models.distribute`.
const MAX_TARGETS: usize = 64;

async fn distribute(ctx: RpcContext, p: m::DistributeModelParams) -> Result<m::DistributeModelResult, RpcError> {
    let model = model_store(&ctx.services)?
        .get(&p.model_ref)
        .ok_or_else(|| RpcError::not_found(format!("model {} not found", p.model_ref)))?;
    let mut targets: Vec<NodeId> = Vec::new();
    for n in p.node_ids {
        if !targets.contains(&n) {
            targets.push(n);
        }
    }
    if targets.is_empty() || targets.len() > MAX_TARGETS {
        return Err(RpcError::bad_request(format!("nodeIds must list 1..={MAX_TARGETS} nodes")));
    }
    let blobs = blob_store(&ctx.services)?;
    let provider = link_provider(&ctx.services)?;
    let mut outcomes = Vec::with_capacity(targets.len());
    for node_id in targets {
        let res = if node_id == ctx.services.node_id {
            Ok(0) // Already in this core's store.
        } else {
            distribute_one(blobs.as_ref(), provider.as_deref(), node_id, &model).await
        };
        let outcome = match res {
            Ok(bytes_sent) => m::DistributeOutcome { node_id, ok: true, bytes_sent, error: None },
            Err(e) => {
                tracing::warn!(model = %model.model_ref, node = %node_id, error = %e, "model distribution failed");
                m::DistributeOutcome { node_id, ok: false, bytes_sent: 0, error: Some(e) }
            }
        };
        let payload = m::ModelDistributedPayload {
            model_ref: model.model_ref.clone(),
            digest: model.digest.clone(),
            node_id,
            ok: outcome.ok,
        };
        if let Err(e) = ctx.services.events.publish(NewEvent::new(EventKind::ModelDistributed(payload))).await {
            tracing::warn!(error = %e, "ModelDistributed not published");
        }
        outcomes.push(outcome);
    }
    Ok(m::DistributeModelResult { digest: model.digest, outcomes })
}

async fn distribute_one(
    blobs: &dyn BlobStore,
    provider: Option<&dyn LinkProvider>,
    node_id: NodeId,
    model: &m::StoredModel,
) -> Result<u64, String> {
    let provider = provider.ok_or_else(|| "node links not wired".to_owned())?;
    let link = provider.link(node_id).await.map_err(|e| e.to_string())?;
    let mut sent = 0u64;
    let layers = model.manifest.layers.len();
    for (i, layer) in model.manifest.layers.iter().enumerate() {
        sent += push_blob_counted(blobs, link.as_ref(), &layer.digest).await.map_err(|e| e.to_string())?;
        tracing::info!(model = %model.model_ref, node = %node_id, layer = i + 1, layers, bytes = layer.size, "model layer transferred");
    }
    let installed = call_typed::<m::ModelInstall>(
        link.as_ref(),
        &m::ModelInstallParams { manifest: model.manifest.clone(), digest: model.digest.clone() },
    )
    .await
    .map_err(|e| e.to_string())?;
    if installed.model.digest != model.digest {
        return Err(format!("worker installed {} instead of {}", installed.model.digest, model.digest));
    }
    Ok(sent)
}
