import { expect, it } from "vitest";
import { shownCommand, shownText } from "./shown";

it("tells arguments apart, as a shell would split them", () => {
  expect(shownCommand(["pnpm", "dev", "--port=5173"])).toBe("pnpm dev --port=5173");
  expect(shownCommand(["sh", "-c", "a b"])).toBe("sh -c 'a b'");
  expect(shownCommand(["sh", "-c", "a", "b"])).toBe("sh -c a b");
  expect(shownCommand(["echo", "", "it's"])).toBe(`echo '' 'it'\\''s'`);
  expect(shownCommand(["rm", "-rf", "~/x;y"])).toBe("rm -rf '~/x;y'");
});

it("shows characters that hide or reorder text as escapes", () => {
  expect(shownCommand(["echo", "safe‮exe.sh"])).toBe("echo 'safe\\u{202e}exe.sh'");
  expect(shownText("a​b\nc d")).toBe("a\\u{200b}b\\u{a}c\\u{a0}d");
  expect(shownText("plain text, ünïcode")).toBe("plain text, ünïcode");
});
