/** Pure marketplace helpers (no RPC, no React). */
import type {
  EntryDetails,
  GrantDecision,
  MarketEntry,
  PackageKind,
  PermissionRequest,
  PublisherKey,
} from "./api";

export const PACKAGE_KINDS: readonly PackageKind[] = [
  "AgentTemplate",
  "Module",
  "Plugin",
  "Widget",
];

const NUMERIC = /^\d+$/;

/** One pre-release identifier vs another (SemVer 2.0.0 §11.4). */
function comparePreId(a: string, b: string): number {
  const an = NUMERIC.test(a);
  const bn = NUMERIC.test(b);
  if (an && bn) {
    // Numeric identifiers compare as numbers (rc.10 > rc.9), by length first
    // (no leading zeros in SemVer) so huge numbers do not lose precision.
    const a2 = a.replace(/^0+(?=\d)/, "");
    const b2 = b.replace(/^0+(?=\d)/, "");
    if (a2.length !== b2.length) return a2.length < b2.length ? -1 : 1;
    return a2 === b2 ? 0 : a2 < b2 ? -1 : 1;
  }
  if (an) return -1; // numeric < alphanumeric
  if (bn) return 1;
  return a === b ? 0 : a < b ? -1 : 1;
}

/**
 * SemVer precedence: numeric core parts, then the whole pre-release (every
 * dot-separated identifier, numeric ones as numbers: `beta.2 < beta.10`,
 * `beta-1 < beta-2`); a version without pre-release is higher; build
 * metadata (`+…`) and a leading `v` are ignored.
 */
export function compareVersions(a: string, b: string): number {
  const split = (v: string) => {
    const clean = v.trim().replace(/^v/i, "").split("+", 1)[0] ?? "";
    const dash = clean.indexOf("-");
    const core = dash < 0 ? clean : clean.slice(0, dash);
    const pre = dash < 0 ? "" : clean.slice(dash + 1);
    return {
      nums: core.split(".").map((n) => Number.parseInt(n, 10) || 0),
      pre: pre ? pre.split(".") : [],
    };
  };
  const x = split(a);
  const y = split(b);
  for (let i = 0; i < Math.max(x.nums.length, y.nums.length); i += 1) {
    const d = (x.nums[i] ?? 0) - (y.nums[i] ?? 0);
    if (d !== 0) return Math.sign(d);
  }
  if (x.pre.length === 0 || y.pre.length === 0) return x.pre.length === y.pre.length ? 0 : x.pre.length === 0 ? 1 : -1;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i += 1) {
    const p = x.pre[i];
    const q = y.pre[i];
    if (p === undefined) return -1; // fewer identifiers = lower precedence
    if (q === undefined) return 1;
    const d = comparePreId(p, q);
    if (d !== 0) return d;
  }
  return 0;
}

export type EntryAction = "install" | "update" | "installed" | "blocked";

/** What the primary button of an entry does. */
export function entryAction(entry: MarketEntry): EntryAction {
  if (entry.revoked) return "blocked";
  if (!entry.installedVersion) return "install";
  return compareVersions(entry.version, entry.installedVersion) > 0
    ? "update"
    : "installed";
}

/** Why an install cannot proceed without user action. */
export type InstallGate = "revoked" | "keyRevoked" | "untrusted" | null;

export function installGate(d: EntryDetails): InstallGate {
  if (d.entry.revoked) return "revoked";
  if (d.key.trust === "Revoked") return "keyRevoked";
  if (d.key.trust === "Untrusted") return "untrusted";
  return null;
}

/** Splits a fingerprint (`ab12 cd34 …`) into two rows for display. */
export function fingerprintRows(fp: string): string[] {
  const groups = fp.trim().split(/\s+/).filter(Boolean);
  const half = Math.ceil(groups.length / 2);
  return [groups.slice(0, half).join(" "), groups.slice(half).join(" ")].filter(
    Boolean,
  );
}

/** Initial decisions of the permission prompt: nothing allowed until the user opts in. */
export function initialDecisions(
  pending: PermissionRequest[],
): GrantDecision[] {
  return pending.map((p) => ({
    capability: p.capability,
    scope: p.scope,
    allow: false,
  }));
}

export function trustTone(
  trust: PublisherKey["trust"],
): "success" | "info" | "warning" | "danger" {
  switch (trust) {
    case "Official":
      return "info";
    case "Trusted":
      return "success";
    case "Revoked":
      return "danger";
    default:
      return "warning";
  }
}

/** Distinct tags of a result set (facet chips), sorted. */
export function collectTags(entries: MarketEntry[]): string[] {
  return [...new Set(entries.flatMap((e) => e.tags ?? []))].sort();
}
