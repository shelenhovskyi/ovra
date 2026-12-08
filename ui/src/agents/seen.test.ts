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

it("names a video by the file the command wrote, never by its shell text, and drops one it never printed", () => {
  // Shell text, not template strings.
  const n = "$" + "{n}";
  const seen = seenIn([
    done(
      "Bash",
      { command: `for n in 1 2; do ffmpeg -i f.png "out/n${n}.mp4"; done; ls out` },
      "out/n1.mp4\nout/n2.mp4\nxn9.mp4",
    ),
    done("Bash", { command: "ffmpeg -i f.png $v.mp4" }, "done"),
    done("Bash", { command: `ffmpeg -i f.png /tmp/r/n${n}-$` + "{r}.mp4" }, "wrote n3-1.mp4"),
  ]);
  expect(seen).toEqual([
    { kind: "video", path: "out/n1.mp4" },
    { kind: "video", path: "out/n2.mp4" },
    { kind: "video", path: "/tmp/r/n3-1.mp4" },
  ]);
});
