// @vitest-environment node
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { afterEach, beforeAll, describe, expect, test } from "vitest";
import { Parser } from "web-tree-sitter";
import { fetchGrammarsWith } from "../grammar-fetch";
import { type Language, languageSource, languages } from "../languages";
import { HighlightClient } from "./client";
import { HighlightEngine, serve } from "./engine";
import type { FromWorker, LanguageSource, Port, Span, ToWorker } from "./protocol";

const require = createRequire(import.meta.url);
const ready = Parser.init();

/** The bytes of grammar `file`, read where the tests keep it. */
function grammarFile(file: string): Buffer {
  // A grammar built here sits in its language folder; the others come from npm packages.
  const kept = fileURLToPath(new URL(`../../../../languages/${file}`, import.meta.url));
  return readFileSync(existsSync(kept) ? kept : require.resolve(file));
}

// Grammars that are not built in come from the core. Here `source` reads
// them from disk, so the core's answer is left empty: a whole grammar
// through base64 and back cost Swift's test 25 ms (grammar-fetch.test.ts
// covers that path).
fetchGrammarsWith({ call: () => Promise.resolve({ type: "grammars.grammar", data: { base64: "" } }) } as never);

async function source(id: string): Promise<LanguageSource> {
  const language = languages.find((l) => l.id === id) as Language;
  const loaded = await languageSource(language);
  return { ...loaded, grammar: grammarFile(language.grammar) };
}

function named(text: string, spans: Span[]): string[] {
  return spans.map(([from, to, cls]) => `${text.slice(from, to)} ${cls}`);
}

beforeAll(() => ready);

// One engine for the tests below: it keeps each grammar and its compiled
// queries once loaded, so each language is loaded and compiled only once.
const engine = new HighlightEngine(ready);

describe("language packages", () => {
  test.each(languages.map((l) => l.id))("%s: grammar loads and every query compiles", async (id) => {
    await engine.open(1, await source(id), "");
    expect(engine.highlight(1, 0, 0)).toEqual([]);
  });
});

describe("HighlightEngine", () => {
  test("highlights a range with hierarchical classes", async () => {
    const text = 'fn main() { println!("hi"); }';
    await engine.open(1, await source("rust"), text);
    expect(named(text, engine.highlight(1, 0, text.length))).toMatchInlineSnapshot(`
      [
        "fn tok-keyword",
        "main tok-function",
        "( tok-punctuation tok-punctuation-bracket",
        ") tok-punctuation tok-punctuation-bracket",
        "{ tok-punctuation tok-punctuation-bracket",
        "println tok-function tok-function-macro",
        "! tok-function tok-function-macro",
        "( tok-punctuation tok-punctuation-bracket",
        ""hi" tok-string",
        ") tok-punctuation tok-punctuation-bracket",
        "; tok-punctuation tok-punctuation-delimiter",
        "} tok-punctuation tok-punctuation-bracket",
      ]
    `);
    expect(named(text, engine.highlight(1, 0, 2))).toEqual(["fn tok-keyword"]);
  });

  test("earlier query files win for the same node", async () => {
    const text = "let x: number = 1;";
    await engine.open(1, await source("typescript"), text);
    // `typescript/highlights.scm` comes first and calls `number` a builtin type.
    expect(named(text, engine.highlight(1, 0, text.length))).toContain("number tok-type tok-type-builtin");
  });

  test("incremental edits give the same tree as a fresh parse", async () => {
    const rust = await source("rust");
    const changes = [
      { from: 3, to: 4, insert: "main" },
      { from: 33, to: 33, insert: "\nfn b() -> u8 { 1 }" },
      { from: 0, to: 0, insert: "// \u2713\n" },
    ];
    let text = 'fn a() {}\nconst S: &str = "\u00e9";\n';
    await engine.open(1, rust, text);
    await engine.edit(1, changes);
    for (const { from, to, insert } of changes) text = text.slice(0, from) + insert + text.slice(to);
    expect(text).toBe('// \u2713\nfn main() {}\nconst S: &str = "\u00e9";\nfn b() -> u8 { 1 }\n');
    await engine.open(2, rust, text);
    expect(engine.syntax(1)).toBe(engine.syntax(2));
    expect(engine.highlight(1, 0, text.length)).toEqual(engine.highlight(2, 0, text.length));
  });
});

describe("tests query", () => {
  async function found(id: string, text: string): Promise<string[]> {
    await engine.open(3, await source(id), text);
    return engine.tests(3).map((t) => `${t.line} ${[...t.scopes, t.name].join(" / ")}`);
  }

  test("Rust: fns with a test attribute, in their modules", async () => {
    const text = [
      "#[cfg(test)]",
      "mod tests {",
      '    #[tokio::test(flavor = "current_thread")]',
      "    // why",
      "    #[should_panic]",
      "    async fn a() {}",
      "    fn helper() {}",
      "    #[cfg(test)]",
      "    fn b() {}",
      "    mod inner { #[test] fn c() {} }",
      "}",
    ].join("\n");
    expect(await found("rust", text)).toEqual(["6 tests / a", "10 tests / inner / c"]);
  });

  test("TypeScript: test and it with plain names, in describe blocks", async () => {
    const text = [
      'describe("cart", () => {',
      '  it.only("adds \\"one\\"", () => {});',
      "  test(`totals`, () => {});",
      // A name with a substitution in it is not a plain name.
      // biome-ignore lint/suspicious/noTemplateCurlyInString: the text is source code
      "  test(`with ${x}`, () => {});",
      "});",
      'test("top", () => {});',
    ].join("\n");
    expect(await found("typescript", text)).toEqual(['2 cart / adds "one"', "3 cart / totals", "6 top"]);
  });

  test("Python, Go and Swift", async () => {
    expect(
      await found("python", "class TestA:\n    def test_x(self): pass\ndef test_y(): pass\ndef helper(): pass"),
    ).toEqual(["2 TestA / test_x", "3 test_y"]);
    expect(
      await found("go", "package a\nfunc TestX(t *testing.T) {}\nfunc TestMain(m *testing.M) {}\nfunc Testify() {}"),
    ).toEqual(["2 TestX"]);
    expect(
      await found("swift", "final class CartTests: XCTestCase {\n  func testAdd() {}\n  func helper() {}\n}"),
    ).toEqual(["2 CartTests / testAdd"]);
  });

  test("a language without a tests query finds none", async () => {
    expect(await found("json", "{}")).toEqual([]);
  });
});

describe("serve + HighlightClient", () => {
  const channels: MessageChannel[] = [];
  afterEach(() => {
    for (const channel of channels.splice(0)) {
      channel.port1.close();
      channel.port2.close();
    }
  });

  function connect(engine: HighlightEngine): HighlightClient {
    const channel = new MessageChannel();
    channels.push(channel);
    serve(engine, channel.port1 as unknown as Port<ToWorker, FromWorker>);
    return new HighlightClient(channel.port2 as unknown as Port<FromWorker, ToWorker>);
  }

  test("messages are handled in order across the channel", async () => {
    const client = connect(new HighlightEngine(ready));
    const doc = client.open(await source("json"), "{}");
    doc.edit([{ from: 1, to: 1, insert: '"a": 1' }]);
    const spans = await doc.highlight(0, 100);
    expect(named('{"a": 1}', spans)).toEqual([
      '"a" tok-string tok-string-special tok-string-special-key',
      "1 tok-number",
    ]);
    doc.close();
    await expect(doc.highlight(0, 1)).rejects.toThrow("document 1 is not open");
    const rust = client.open(await source("rust"), "#[test]\nfn a() {}");
    expect(await rust.tests()).toEqual([{ name: "a", scopes: [], line: 2 }]);
  });

  test("a grammar that fails to load is reported to highlight requests", async () => {
    const client = connect(new HighlightEngine(ready));
    const doc = client.open({ id: "broken", grammar: new Uint8Array([0, 1, 2]), queries: [] }, "x");
    doc.edit([{ from: 0, to: 1, insert: "y" }]);
    await expect(doc.highlight(0, 1)).rejects.toThrow();
  });
});
