import type { Transport } from "../lib/transport";

/** The most errors one page load sends; the core keeps at most as many per run. */
const MAX_SENT = 20;

/** What an uncaught error or rejection says, with its stack when it has one. */
export function errorText(error: unknown, fallback: string): string {
  if (error instanceof Error)
    return error.stack?.includes(error.message) ? error.stack : `${error}\n${error.stack ?? ""}`;
  if (error === undefined || error === null) return fallback;
  return typeof error === "string" ? error : fallback;
}

/**
 * Sends errors the page does not catch to this run's crash report
 * (`info.window_error`), the first few only. Nothing leaves the computer.
 */
export function reportWindowErrors(transport: Pick<Transport, "call">, target: Window = window): () => void {
  let sent = 0;
  const send = (text: string) => {
    if (sent >= MAX_SENT) return;
    sent += 1;
    transport.call({ method: "info.window_error", params: { text } }).catch(() => {});
  };
  const onError = (event: ErrorEvent) =>
    send(errorText(event.error, `${event.message} at ${event.filename}:${event.lineno}:${event.colno}`));
  const onRejection = (event: PromiseRejectionEvent) =>
    send(`Unhandled rejection: ${errorText(event.reason, String(event.reason))}`);
  target.addEventListener("error", onError);
  target.addEventListener("unhandledrejection", onRejection);
  return () => {
    target.removeEventListener("error", onError);
    target.removeEventListener("unhandledrejection", onRejection);
  };
}
