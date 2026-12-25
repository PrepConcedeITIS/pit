// Pure formatting helpers for the diagnostics log. Kept free of DOM/Tauri
// imports so they can be unit-tested in the node environment.

export const MAX_LOG_MESSAGE = 4000;

/** Clip a log message to `max` characters (the Rust side clips as well). */
export function truncateLog(text: string, max: number = MAX_LOG_MESSAGE): string {
  if (text.length <= max) return text;
  if (max <= 1) return text.slice(0, Math.max(0, max));
  return `${text.slice(0, max - 1)}…`;
}

function safeStringify(value: unknown): string {
  try {
    const seen = new WeakSet<object>();
    const json = JSON.stringify(value, (_key, item: unknown) => {
      if (typeof item === "bigint") return `${item}n`;
      if (typeof item === "object" && item !== null) {
        if (seen.has(item)) return "[Circular]";
        seen.add(item);
      }
      return item;
    });
    return json ?? String(value);
  } catch {
    try {
      return String(value);
    } catch {
      return "[unserializable]";
    }
  }
}

/** Human-readable text for any thrown value (Error, AppError shape, object…). */
export function describeError(err: unknown): string {
  if (err instanceof Error) {
    const name = err.name && err.name !== "Error" ? err.name : "";
    const head = `${name ? `${name}: ` : ""}${err.message || String(err)}`;
    if (err.stack) {
      return err.stack.includes(err.message) ? err.stack : `${head}\n${err.stack}`;
    }
    return head;
  }
  if (typeof err === "object" && err !== null) return safeStringify(err);
  return String(err);
}

/** Join console-style arguments into one log line. */
export function formatLogArgs(args: readonly unknown[]): string {
  return args
    .map((arg) => {
      if (typeof arg === "string") return arg;
      if (arg instanceof Error) return describeError(arg);
      if (arg === undefined) return "undefined";
      if (typeof arg === "object" && arg !== null) return safeStringify(arg);
      return String(arg);
    })
    .join(" ");
}
