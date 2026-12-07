/**
 * Narrows parsed JSON (or any `unknown`) to an object whose properties can be
 * read and then checked one by one, instead of asserting its whole shape.
 * Arrays pass too: callers that must reject them check `Array.isArray` first.
 */
export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}
