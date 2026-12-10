// @vitest-environment node
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";
import pins from "../../../languages/downloads.json";
import { grammarUrls } from "./grammars";
import { commentTokens, languageFor, languages } from "./languages";

describe("languages", () => {
  test("comment markers follow the language; JSON and plain text have none", () => {
    const markers = (path: string) => commentTokens(languageFor(path));
    expect([markers("a.py"), markers("a.rs")?.line, markers("a.css")?.line]).toEqual([{ line: "#" }, "//", undefined]);
    expect([markers("a.json"), markers("notes.txt")]).toEqual([null, null]);
  });

  test("every language package names a grammar that is built in or pinned, never both", () => {
    expect(languages.map((l) => l.id).sort()).toEqual([
      "bash",
      "c",
      "cpp",
      "csharp",
      "css",
      "go",
      "html",
      "java",
      "javascript",
      "json",
      "kotlin",
      "php",
      "python",
      "ruby",
      "rust",
      "swift",
      "toml",
      "tsx",
      "typescript",
      "yaml",
    ]);
    for (const language of languages) {
      const built = language.grammar in grammarUrls;
      expect(built !== language.grammar in pins, language.id).toBe(true);
    }
    expect(Object.keys(pins).every((file) => languages.some((l) => l.grammar === file))).toBe(true);
  });

  test("each pin is the grammar the tests check: same size and SHA-256", () => {
    const require = createRequire(import.meta.url);
    for (const [file, pin] of Object.entries(pins)) {
      const kept = fileURLToPath(new URL(`../../../languages/${file}`, import.meta.url));
      const bytes = readFileSync(existsSync(kept) ? kept : require.resolve(file));
      const sha256 = createHash("sha256").update(bytes).digest("hex");
      // On a grammar bump, put this size and hash in languages/downloads.json and move its URLs to the new version.
      expect({ file, size: bytes.length, sha256 }).toEqual({ file, size: pin.size, sha256: pin.sha256 });
      expect(
        pin.urls.every((url) => url.startsWith("https://")),
        file,
      ).toBe(true);
    }
  });

  test.each([
    ["src/main.rs", "rust"],
    ["ui/App.TSX", "tsx"],
    ["types.d.ts", "typescript"],
    ["config/.babelrc", "json"],
    ["App/BuySubscriptionScreen.swift", "swift"],
    ["include/a.h", "c"],
    ["Gemfile", "ruby"],
    ["ci.yml", "yaml"],
    ["README", null],
    [".gitignore", null],
    ["notes.txt", null],
  ])("%s -> %s", (path, id) => {
    expect(languageFor(path)?.id ?? null).toBe(id);
  });
});
