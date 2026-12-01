import type { RpcError, RpcErrorCode } from "@orkestr/protocol";

/** Error codes produced by the client itself (never sent by the server). */
export type ClientErrorCode = "timeout" | "disconnected" | "closed" | "aborted" | "protocol";

/** Error thrown by `OrkestrClient.call` and `connect`. */
export class OrkestrError extends Error {
  readonly code: RpcErrorCode | ClientErrorCode;
  readonly data: unknown;

  constructor(code: RpcErrorCode | ClientErrorCode, message: string, data: unknown = null) {
    super(message);
    this.name = "OrkestrError";
    this.code = code;
    this.data = data;
  }

  static fromRpc(error: RpcError): OrkestrError {
    return new OrkestrError(error.code, error.message, error.data ?? null);
  }

  /** True for errors that a retry after reconnecting may fix. */
  get isTransient(): boolean {
    return this.code === "timeout" || this.code === "disconnected" || this.code === "rate_limited";
  }

  /** Id of the disabled module for a `module_disabled` error (`data.module`), else null. */
  get disabledModule(): string | null {
    return disabledModuleOf(this);
  }
}

/** Code of the error raised by any method of a disabled module (Orkestr 2.0 modules). */
export const MODULE_DISABLED_CODE = "module_disabled";

/**
 * Id of the disabled module when `e` is a `module_disabled` error, else null.
 * The id comes from `data.module`; a malformed payload yields an empty string.
 */
export function disabledModuleOf(e: unknown): string | null {
  if (!(e instanceof OrkestrError) || (e.code as string) !== MODULE_DISABLED_CODE) return null;
  const data = e.data as { module?: unknown } | null;
  return typeof data?.module === "string" ? data.module : "";
}
