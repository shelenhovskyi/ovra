import { expect, test } from "vitest";
import { failureText, plainLines, printedResults, resultOf } from "./results";

const t = (name: string, ...scopes: string[]) => ({ name, scopes, line: 1 });

test("plain lines lose colours, titles and redrawn text", () => {
  expect(plainLines("\x1b]0;title\x07\x1b[32mok\x1b[0m\r\nloading 1%\rdone\n")).toEqual(["ok", "done", ""]);
});

test("the failure text is the last lines without trailing blanks", () => {
  const output = Array.from({ length: 250 }, (_, i) => `line ${i}`).join("\n");
  const text = failureText(`${output}\n\n`);
  expect(text.split("\n")).toHaveLength(200);
  expect(text.endsWith("line 249")).toBe(true);
});

test("per-test results of cargo test, nextest and go test -v", () => {
  const printed = printedResults([
    "test agents::tests::opens ... ok",
    "test agents::tests::closes ... FAILED",
    "        PASS [   0.004s] (1/9) ovra-core path::tests::parses",
    "        FAIL [   0.104s] ovra-core path::tests::refuses",
    "--- PASS: TestAdd (0.00s)",
    "    --- FAIL: TestSub (0.00s)",
  ]);
  expect(resultOf(printed, t("opens", "tests"))).toBe(true);
  expect(resultOf(printed, t("closes", "tests"))).toBe(false);
  expect(resultOf(printed, t("parses", "tests"))).toBe(true);
  expect(resultOf(printed, t("refuses", "tests"))).toBe(false);
  expect(resultOf(printed, t("TestAdd"))).toBe(true);
  expect(resultOf(printed, t("TestSub"))).toBe(false);
  expect(resultOf(printed, t("other"))).toBeUndefined();
});
