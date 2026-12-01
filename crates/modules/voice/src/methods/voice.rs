//! `voice.*` method markers and policies (types: `orkestr_voice::api`).

use orkestr_protocol::methods::Empty;
use orkestr_protocol::policy::{verb_default, MethodPolicy, ModuleMethod};
use orkestr_protocol::rpc_method;
#[allow(clippy::wildcard_imports)]
pub use orkestr_voice::api::*;

rpc_method!(
    /// `voice.getConfig`.
    GetConfig, "voice.getConfig", Empty, VoiceConfigResult
);
rpc_method!(
    /// `voice.setConfig`.
    SetConfig, "voice.setConfig", SetVoiceConfigParams, VoiceConfigResult
);
rpc_method!(
    /// `voice.setConsent`.
    SetConsent, "voice.setConsent", SetVoiceConsentParams, VoiceConfigResult
);
rpc_method!(
    /// `voice.transcribe`.
    Transcribe, "voice.transcribe", TranscribeParams, TranscribeResult
);
rpc_method!(
    /// `voice.synthesize`.
    Synthesize, "voice.synthesize", SynthesizeParams, SynthesizeResult
);
rpc_method!(
    /// `voice.phrase`: phrases reply facts naturally with the Manager's model.
    Phrase, "voice.phrase", PhraseReplyParams, PhraseReplyResult
);
rpc_method!(
    /// `voice.recordCommand`.
    RecordCommand, "voice.recordCommand", RecordVoiceCommandParams, Empty
);
rpc_method!(
    /// `voice.listEngines` (ADR-0046).
    ListEngines, "voice.listEngines", ListVoiceEnginesParams, VoiceEnginesResult
);
rpc_method!(
    /// `voice.setEngineKey`: stores/clears a paid engine's API key in the secret vault.
    SetEngineKey, "voice.setEngineKey", SetVoiceEngineKeyParams, VoiceEnginesResult
);
rpc_method!(
    /// `voice.listModels`.
    ListModels, "voice.listModels", Empty, VoiceModelsResult
);
rpc_method!(
    /// `voice.downloadModel`: starts a download (with dependencies).
    DownloadModel, "voice.downloadModel", VoicePackageParams, VoiceModelsResult
);
rpc_method!(
    /// `voice.cancelDownload`.
    CancelDownload, "voice.cancelDownload", VoicePackageParams, VoiceModelsResult
);
rpc_method!(
    /// `voice.removeModel`.
    RemoveModel, "voice.removeModel", VoicePackageParams, VoiceModelsResult
);
rpc_method!(
    /// `voice.verifyModel`: re-hashes installed files against the install manifest.
    VerifyModel, "voice.verifyModel", VoicePackageParams, VoiceVerifyResult
);
rpc_method!(
    /// `voice.bargeStart`: opens a stop-phrase spotter session (ADR-0054).
    BargeStart, "voice.bargeStart", BargeStartParams, BargeStartResult
);
rpc_method!(
    /// `voice.bargeFeed`: feeds microphone PCM to a spotter session.
    BargeFeed, "voice.bargeFeed", BargeFeedParams, BargeFeedResult
);
rpc_method!(
    /// `voice.bargeStop`: closes a spotter session.
    BargeStop, "voice.bargeStop", BargeStopParams, Empty
);

/// Every `voice.*` method with its access policy: engine API keys, host-wide
/// model downloads (ADR-0046) and the barge-in microphone stream (ADR-0054)
/// stay local; speech and spoken-reply calls are `expensive`.
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<GetConfig>(verb_default("voice.getConfig")),
        ModuleMethod::of::<SetConfig>(verb_default("voice.setConfig")),
        ModuleMethod::of::<SetConsent>(verb_default("voice.setConsent")),
        ModuleMethod::of::<Transcribe>(MethodPolicy::expensive()),
        ModuleMethod::of::<Synthesize>(MethodPolicy::expensive()),
        ModuleMethod::of::<RecordCommand>(MethodPolicy::expensive()),
        ModuleMethod::of::<Phrase>(MethodPolicy::expensive()),
        ModuleMethod::of::<ListEngines>(MethodPolicy::read()),
        ModuleMethod::of::<SetEngineKey>(MethodPolicy::local()),
        ModuleMethod::of::<ListModels>(MethodPolicy::read()),
        ModuleMethod::of::<DownloadModel>(MethodPolicy::local()),
        ModuleMethod::of::<CancelDownload>(MethodPolicy::local()),
        ModuleMethod::of::<RemoveModel>(MethodPolicy::local()),
        ModuleMethod::of::<BargeStart>(MethodPolicy::local()),
        ModuleMethod::of::<BargeFeed>(MethodPolicy::local()),
        ModuleMethod::of::<BargeStop>(MethodPolicy::local()),
        ModuleMethod::of::<VerifyModel>(MethodPolicy::read()),
    ]
}
