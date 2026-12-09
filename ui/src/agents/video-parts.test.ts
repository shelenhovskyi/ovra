import { expect, it } from "vitest";
import type { ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { videoParts } from "./video-parts";

it("reads a video from the project, its task copy or anywhere outside it, never by a climbing path", async () => {
  const calls: unknown[] = [];
  const transport = {
    call: async (r: unknown) => {
      calls.push(r);
      return { type: "fs.part", data: { size: 1, mime: "video/mp4", base64: "AA==" } };
    },
  } as unknown as Pick<Transport, "call">;
  const project = { id: "p1" as ProjectId, root: "/w/app" };
  const copy = "/w/app/.ovra-copies/t1";
  await videoParts(transport, project, copy, "out/n1.mp4")?.(0);
  await videoParts(transport, project, "/w/app", "/tmp/r/a.mov")?.(4);
  await videoParts(transport, project, "/w/app", "/Users/a/v.mp4")?.(0);
  expect(calls).toEqual([
    { method: "fs.read_part", params: { project: "p1", path: ".ovra-copies/t1/out/n1.mp4", offset: 0 } },
    { method: "fs.read_part", params: { path: "/tmp/r/a.mov", offset: 4 } },
    { method: "fs.read_part", params: { path: "/Users/a/v.mp4", offset: 0 } },
  ]);
  expect(videoParts(transport, project, "/w/app", "../b/v.mp4")).toBeNull();
  expect(videoParts(transport, null, null, "v.mp4")).toBeNull();
});
