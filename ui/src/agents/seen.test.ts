import { expect, it } from "vitest";
import { claudeCall } from "../approvals/claude-calls";
import { MAX_SEEN, seenIn } from "./seen";
import type { Step } from "./steps";

const done = (name: string, input: unknown, output = "ok", is_error = false): Step => ({
  use: { kind: "tool_use", id: name, name, input, call: claudeCall(name, input) },
  result: { kind: "tool_result", tool_use_id: name, output, is_error },
});

it("lists the pictures the agent looked at and the videos it named, in order, the newest kept", () => {
  const seen = seenIn([
    done("Read", { file_path: "/tmp/shots/home.png" }, '{"shot":3}'),
    done("Bash", { command: "ffmpeg -i '/tmp/rec one.mov' -vf fps=1 /tmp/f%02d.png && ls out/demo.mp4" }),
    done("mcp__ovra__simulator_screenshot", {}, '[image]\n{"shot":4}'),
    done("Read", { file_path: "/tmp/gone.png" }, '{"shot":5}', true),
    done("Bash", { command: "open out/demo.mp4" }),
  ]);
  expect(seen).toEqual([
    { kind: "shot", id: 3, name: "home.png" },
    { kind: "video", path: "/tmp/rec one.mov" },
    { kind: "video", path: "out/demo.mp4" },
    { kind: "shot", id: 4, name: "Simulator screenshot" },
  ]);
  // The same picture named by two steps shows once.
  expect(
    seenIn([done("Bash", { command: "x" }, '{"shot":7}'), done("Bash", { command: "y" }, '{"shot":7}')]),
  ).toHaveLength(1);
  const many = Array.from({ length: MAX_SEEN + 2 }, (_, n) =>
    done("Read", { file_path: `/t/${n}.png` }, `{"shot":${n + 1}}`),
  );
  expect(seenIn(many).map((s) => (s.kind === "shot" ? s.id : 0))).toEqual(
    Array.from({ length: MAX_SEEN }, (_, n) => n + 3),
  );
});
