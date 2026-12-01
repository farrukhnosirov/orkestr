//! `benchmarks.*` method markers and policies (moved out of
//! `orkestr-protocol`, Orkestr 2.0 stage 3). The param / result types stay in
//! `orkestr_protocol::methods::benchmarks`: the cost engine (core) produces them.

#[allow(clippy::wildcard_imports)]
pub use orkestr_protocol::methods::benchmarks::*;
use orkestr_protocol::policy::{verb_default, ModuleMethod};
use orkestr_protocol::rpc_method;

rpc_method!(
    /// `benchmarks.models` — per-model quality / latency / cost table.
    Models, "benchmarks.models", ModelBenchmarksParams, ModelBenchmarksResult
);
rpc_method!(
    /// `benchmarks.agents` — agent performance per template or instance.
    Agents, "benchmarks.agents", AgentPerformanceParams, AgentPerformanceResult
);
rpc_method!(
    /// `benchmarks.records` — raw execution records, newest first.
    Records, "benchmarks.records", BenchmarkRecordsParams, BenchmarkRecordsResult
);

/// Every method of the module with its policy (area default: reads).
#[must_use]
pub fn methods() -> Vec<ModuleMethod> {
    vec![
        ModuleMethod::of::<Models>(verb_default("benchmarks.models")),
        ModuleMethod::of::<Agents>(verb_default("benchmarks.agents")),
        ModuleMethod::of::<Records>(verb_default("benchmarks.records")),
    ]
}
