import type { JsonValue } from "../ipc";

export function parseValue(raw: string): JsonValue {
  const t = raw.trim();
  if (t === "true") {
    return true;
  }
  if (t === "false") {
    return false;
  }
  if (t !== "" && /^-?(?:0|[1-9]\d*)(?:\.\d+)?$/.test(t)) {
    const n = Number(t);
    if (Number.isFinite(n) && String(n) === t) {
      return n;
    }
  }
  if (t === "null" || t.startsWith("{") || t.startsWith("[") || t.startsWith("\"")) {
    try {
      return JSON.parse(t) as JsonValue;
    } catch {
      return raw;
    }
  }
  return raw;
}

export function showValue(v: JsonValue): string {
  if (typeof v === "string") {
    return v;
  }
  return JSON.stringify(v);
}
