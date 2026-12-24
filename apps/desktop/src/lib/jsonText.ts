// Reading JSON that arrives as text and may be cut off: tool arguments and results are bounded excerpts.

/** Parses JSON, or null when it is not valid (for example a cut-off excerpt). */
export function parseJson<T>(text: string | undefined): T | null {
  if (!text) return null;
  try {
    return JSON.parse(text) as T;
  } catch {
    return null;
  }
}

/** A top-level string field from JSON text that may be cut off. The full object is preferred when it parses. */
export function jsonStringField(text: string | undefined, field: string): string | null {
  if (!text) return null;
  const whole = parseJson<Record<string, unknown>>(text);
  if (whole && typeof whole === "object") {
    const value = whole[field];
    return typeof value === "string" ? value : null;
  }
  const match = new RegExp(`"${field}"\\s*:\\s*"((?:[^"\\\\]|\\\\.)*)"`).exec(text);
  if (!match) return null;
  try {
    return JSON.parse(`"${match[1]}"`) as string;
  } catch {
    return null;
  }
}

/** JSON text indented for reading; text that does not parse is returned as it is. */
export function prettyJson(text: string): string {
  const parsed = parseJson<unknown>(text);
  return parsed === null ? text : JSON.stringify(parsed, null, 2);
}
