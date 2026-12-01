//! One-shot model completions for modules (the computer assistant's planner,
//! spoken `voice.phrase` replies): the AI Manager's model first, then
//! routing, through the provider registry's fallback chain.

use futures::StreamExt;
use orkestr_domain::AiPolicy;
use orkestr_providers::{ChatEvent, ChatMessage, ChatRequest, RequiredCapabilities, RouteRequest};
use tokio_util::sync::CancellationToken;

use crate::Services;

/// One-shot completion with the AI Manager's model (then routing). With
/// `real_only`, the offline Mock provider is skipped (its canned answers are
/// not useful outside the planner). Returns `(text, model)`.
///
/// # Errors
/// No model available, or the model call failed (message).
pub async fn manager_complete(
    s: &Services,
    system: String,
    user: String,
    max_output_tokens: u32,
    real_only: bool,
    purpose: &str,
    cancel: CancellationToken,
) -> Result<(String, String), String> {
    let mut chain = Vec::new();
    if let Some(m) = s.providers.manager_config().await.ok().and_then(|c| c.model) {
        chain.push(m);
    }
    let routed = s
        .providers
        .route(&RouteRequest {
            purpose: Some(purpose.into()),
            required: RequiredCapabilities::default(),
            preferred: chain.first().cloned(),
            fallback_chain: Vec::new(),
            policy: AiPolicy::default(),
            max_cost_usd: None,
            est_input_tokens: 3_000,
            max_output_tokens: u64::from(max_output_tokens),
            exclude: Vec::new(),
        })
        .await
        .unwrap_or_default();
    for r in routed {
        if !chain.contains(&r) {
            chain.push(r);
        }
    }
    if real_only {
        let mock: Vec<_> = s
            .providers
            .list()
            .into_iter()
            .filter(|v| v.provider.kind == orkestr_domain::ProviderKind::Mock)
            .map(|v| v.provider.id)
            .collect();
        chain.retain(|m| !mock.contains(&m.provider_id));
    }
    let head = chain.first().cloned().ok_or_else(|| "no chat model is available (connect a provider)".to_owned())?;
    let mut chat = ChatRequest::new(head.model.clone(), vec![ChatMessage::user(user)]);
    chat.system = Some(system);
    chat.max_output_tokens = Some(max_output_tokens);
    let mut stream = s.providers.chat(chain, chat, None, cancel.clone());
    let (mut text, mut model) = (String::new(), head);
    while let Some(ev) = stream.next().await {
        match ev {
            ChatEvent::TextDelta(t) => text.push_str(&t),
            ChatEvent::Switched { to, .. } => {
                text.clear();
                model = to;
            }
            ChatEvent::Done { .. } => return Ok((text, model.model)),
            ChatEvent::Error(e) => return Err(format!("model call failed: {e}")),
            ChatEvent::Usage(_) | ChatEvent::ToolCall { .. } => {}
        }
    }
    Err("the model stream ended unexpectedly".into())
}
