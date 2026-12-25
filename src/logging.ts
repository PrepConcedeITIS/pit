// Webview → Rust log pipe and global error capture.
//
// The Rust core owns the log file (`<config>/logs/thepit.log`); messages
// from the webview go through the `log_frontend` command so uncaught errors,
// unhandled rejections and console.error/warn land next to the Rust lines.
// Logging must never break the UI: every send swallows its own failure.

import { api } from "./api";
import { describeError, formatLogArgs, MAX_LOG_MESSAGE, truncateLog } from "./lib/log-format";

export type FrontendLogLevel = "ERROR" | "WARN" | "INFO" | "DEBUG";

// Bound the number of concurrent invokes so an error loop cannot flood IPC.
const MAX_IN_FLIGHT = 32;
let inFlight = 0;
let installed = false;

export function logFrontend(level: FrontendLogLevel, message: string): void {
  if (inFlight >= MAX_IN_FLIGHT) return;
  inFlight += 1;
  try {
    void api
      .logFrontend(level, truncateLog(message, MAX_LOG_MESSAGE))
      .catch(() => undefined)
      .finally(() => {
        inFlight -= 1;
      });
  } catch {
    inFlight -= 1;
  }
}

/** Install global error handlers and console hooks exactly once. */
export function installGlobalLogging(): void {
  if (installed) return;
  installed = true;

  window.addEventListener("error", (event) => {
    const where = event.filename ? ` (${event.filename}:${event.lineno}:${event.colno})` : "";
    const detail = event.error !== undefined ? describeError(event.error) : event.message;
    logFrontend("ERROR", `uncaught error: ${detail}${where}`);
  });

  window.addEventListener("unhandledrejection", (event) => {
    logFrontend("ERROR", `unhandled rejection: ${describeError(event.reason)}`);
  });

  const originalError = console.error.bind(console);
  const originalWarn = console.warn.bind(console);
  console.error = (...args: unknown[]) => {
    logFrontend("ERROR", formatLogArgs(args));
    originalError(...args);
  };
  console.warn = (...args: unknown[]) => {
    logFrontend("WARN", formatLogArgs(args));
    originalWarn(...args);
  };
}
