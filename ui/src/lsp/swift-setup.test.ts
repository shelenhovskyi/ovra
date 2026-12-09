import { expect, test } from "vitest";
import type { DirEntry, FileBody, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { configHolds, swiftSetup } from "./swift-setup";

/** A project root holding `dirs` and `files`. */
function core(dirs: string[], files: Record<string, string>): Transport {
  const entries: DirEntry[] = [
    ...dirs.map((name) => ({ name, kind: "dir" as const, ignored: false, git: null })),
    ...Object.keys(files).map((name) => ({ name, kind: "file" as const, ignored: false, git: null })),
  ];
  return {
    call: (async (request: Request) => {
      if (request.method === "fs.list_dir") return { type: "fs.dir", data: { path: "", entries } };
      if (request.method === "fs.read_file") {
        const body: FileBody = { kind: "text", text: files[request.params.path] ?? "" };
        return { type: "fs.file", data: { path: request.params.path, size: 1, mtime_ms: 1, body } };
      }
      throw new Error(`unexpected ${request.method}`);
    }) as Transport["call"],
    onEvent: () => () => {},
  };
}

const ROOT = "/Users/me/spark-ios";
const config = (workspace: string) => JSON.stringify({ kind: "xcode", workspace, scheme: "App" });
const SETUP = "command -v xcode-build-server >/dev/null || brew install xcode-build-server; xcode-build-server config";

test("an Xcode project without a build server, or with one whose workspace is gone, gets one set up", async () => {
  expect(await swiftSetup(core(["App.xcodeproj", "Modules"], {}), "p1", ROOT)).toBe(
    `${SETUP} -project App.xcodeproj -scheme App`,
  );
  const stale = { "buildServer.json": config(`${ROOT}/App.xcworkspace`) };
  expect(await swiftSetup(core(["App.xcodeproj"], stale), "p1", ROOT)).toBe(
    `${SETUP} -project App.xcodeproj -scheme App`,
  );
  expect(await swiftSetup(core(["My App.xcworkspace", "My App.xcodeproj"], {}), "p1", ROOT)).toBe(
    `${SETUP} -workspace 'My App.xcworkspace' -scheme 'My App'`,
  );
});

test("a build server that still holds, or a project without Xcode, needs nothing", async () => {
  const fresh = { "buildServer.json": config(`${ROOT}/App.xcodeproj/project.xcworkspace`) };
  expect(await swiftSetup(core(["App.xcodeproj"], fresh), "p1", ROOT)).toBeNull();
  expect(await swiftSetup(core(["Sources"], { "Package.swift": "" }), "p1", ROOT)).toBeNull();
  // One naming a place outside the project, or not an Xcode one, is taken as it is.
  expect(configHolds(config("/elsewhere/A.xcworkspace"), ROOT, new Set())).toBe(true);
  expect(configHolds(JSON.stringify({ name: "bsp", argv: ["x"] }), ROOT, new Set())).toBe(true);
  expect(configHolds("{", ROOT, new Set())).toBe(false);
});
