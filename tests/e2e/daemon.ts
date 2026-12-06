import { type ChildProcess, spawn } from "node:child_process";
import { existsSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

/** Cargo's target dir: CARGO_TARGET_DIR when set (cloud sessions share one), else `target`. */
const targetDir = resolve(root, process.env.CARGO_TARGET_DIR ?? "target");

/** A built binary in the target dir's `debug`. */
export function binary(name: string): string {
  const path = resolve(targetDir, "debug", process.platform === "win32" ? `${name}.exe` : name);
  if (!existsSync(path)) throw new Error(`${path} not found; run \`just build-headless\` first`);
  return path;
}

/** Starts ovra-daemon on a free port; resolves with its URL and a stop function. */
export async function startDaemon(
  args: string[],
  env: NodeJS.ProcessEnv = process.env,
): Promise<{ url: string; stop: () => void }> {
  const dataDir = mkdtempSync(join(tmpdir(), "ovra-e2e-"));
  const daemon: ChildProcess = spawn(
    binary("ovra-daemon"),
    ["--ui-dir", resolve(root, "ui/dist"), "--data-dir", dataDir, ...args],
    { stdio: ["ignore", "pipe", "inherit"], env },
  );
  const url = await new Promise<string>((ok, fail) => {
    const timer = setTimeout(() => fail(new Error("ovra-daemon did not print OVRA_URL in 10 s")), 10_000);
    let buffer = "";
    daemon.stdout?.on("data", (chunk: Buffer) => {
      buffer += chunk.toString();
      const match = buffer.match(/^OVRA_URL=(\S+)$/m);
      if (match?.[1]) {
        clearTimeout(timer);
        ok(match[1]);
      }
    });
    daemon.on("exit", (code) => fail(new Error(`ovra-daemon exited early with code ${code}`)));
  });
  return { url, stop: () => daemon.kill() };
}

/** Sends one request to the daemon at `url` (an `OVRA_URL`) and resolves with its result. */
export function callDaemon(url: string, method: string, params?: unknown): Promise<unknown> {
  const page = new URL(url);
  const socket = new WebSocket(`ws://${page.host}/ws?token=${page.searchParams.get("token") ?? ""}`);
  return new Promise((ok, fail) => {
    socket.onopen = () => socket.send(JSON.stringify({ id: 1, method, params }));
    socket.onmessage = (message) => {
      const frame = JSON.parse(String(message.data)) as { id?: number; result?: unknown; error?: { message: string } };
      if (frame.id !== 1) return;
      socket.close();
      if (frame.error) fail(new Error(frame.error.message));
      else ok(frame.result);
    };
    socket.onerror = () => fail(new Error(`${method}: the daemon's socket failed`));
  });
}

/**
 * Starts a daemon with the scripted fake agent and the other fakes the tests use. The person keeps
 * changes themselves there, so a review waits for the test; a test of Ovra's own keep turns it on.
 */
export async function startSharedDaemon(): Promise<{ url: string; stop: () => void }> {
  const daemon = await startDaemon(["--fake-agent", "--fake-servers", "--fake-browser", "--fake-forge", "--fake-ssh"]);
  await callDaemon(daemon.url, "review.set_auto_keep", { on: false });
  return daemon;
}
