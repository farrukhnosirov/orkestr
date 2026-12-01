/**
 * Parsing numbers typed by the user. `Number()` rejects the decimal comma
 * ("0,5", "99,9") that Russian and most European users type — and that our
 * own Russian hints show — so decimal fields go through `parseDecimal`.
 */

const DECIMAL_RE = /^[+-]?(?:\d+(?:[.,]\d*)?|[.,]\d+)$/;

/** "0,5" / "0.5" / " 12 " → number; empty or malformed → null. */
export function parseDecimal(input: string): number | null {
  const s = input.trim().replace(/\s+/g, "");
  if (!DECIMAL_RE.test(s)) return null;
  const n = Number(s.replace(",", "."));
  return Number.isFinite(n) ? n : null;
}
