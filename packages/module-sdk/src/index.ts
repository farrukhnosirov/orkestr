/**
 * @orkestr/module-sdk — external modules for Orkestr 2.0.
 *
 * - `@orkestr/module-sdk` — manifest types (generated from Rust), permission
 *   helpers and the iframe bridge protocol;
 * - `@orkestr/module-sdk/ui` — the bridge for module pages (sandboxed iframe);
 * - `@orkestr/module-sdk/backend` — the RPC client of the backend process (Node).
 */
export type * from "./manifest";
export * from "./bridge";
export * from "./permissions";
