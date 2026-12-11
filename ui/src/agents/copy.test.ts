import { expect, it } from "vitest";
import { cleanCopies, copyable, htmlOf, markdownOf, selectedIn, textOf } from "./copy";
import { renderChat } from "./markdown";

const SOURCE = [
  "## Done",
  "",
  "Fixed **the race** in `src/a.ts:12` and _one_ [test](https://example.com/t).",
  "",
  "1. First",
  "2. Second with `code`",
  "",
  "- a",
  "  - nested",
  "",
  "> quoted",
  "",
  "```rust",
  "fn main() {}",
  "```",
  "",
  "| a | b |",
  "| --- | --- |",
  "| 1 | 2 |",
].join("\n");

function rendered(text: string): HTMLElement {
  const root = document.createElement("div");
  root.innerHTML = renderChat(text);
  return root;
}

it("gives an agent's answer back as the Markdown it was written in, file chips as their paths", () => {
  expect(markdownOf(copyable(rendered(SOURCE)))).toBe(
    [
      "## Done",
      "",
      "Fixed **the race** in `src/a.ts:12` and _one_ [test](https://example.com/t).",
      "",
      "1. First",
      "2. Second with `code`",
      "",
      "- a",
      "  - nested",
      "",
      "> quoted",
      "",
      "```rust",
      "fn main() {}",
      "```",
      "",
      "| a | b |",
      "| --- | --- |",
      "| 1 | 2 |",
    ].join("\n"),
  );
});

it("copies formatted: plain tags only in the HTML, and readable plain text beside it", () => {
  const body = copyable(rendered("Fixed **it** in `src/a.ts:12`.\n\n- one\n- two"));
  const html = htmlOf(body);
  expect(html).toBe(
    "<p>Fixed <strong>it</strong> in <code>src/a.ts:12</code>.</p>\n<ul>\n<li>one</li>\n<li>two</li>\n</ul>",
  );
  expect(html).not.toMatch(/class|style|title/);
  expect(textOf(body)).toBe("Fixed it in src/a.ts:12.\n\n• one\n• two");
});

it("leaves hidden labels and controls out, keeps the person's line breaks", () => {
  const li = document.createElement("li");
  li.innerHTML =
    '<span class="visually-hidden">You: </span><button data-find-skip>quoted</button><p data-copy-pre>first line\nsecond <span class="pill">a.ts</span></p><span class="acts" data-copy-skip><button>Reply</button></span>';
  const body = copyable(li);
  expect(textOf(body)).toBe("first line\nsecond a.ts");
  expect(htmlOf(body)).toBe("<p>first line<br>second a.ts</p>");
});

it("copies the selection cleaned on Mod+C, and leaves text fields to themselves", () => {
  const root = document.createElement("div");
  root.innerHTML =
    '<p class="who visually-hidden">Coordinator</p><div class="md"><p>Hello <strong>you</strong> there</p></div><input value="x">';
  document.body.append(root);
  const stop = cleanCopies(root);
  const strong = root.querySelector("strong") as HTMLElement;
  const range = document.createRange();
  range.setStart(root.querySelector("p.who")?.firstChild as Node, 0);
  range.setEnd(strong.firstChild as Node, 3);
  const selection = window.getSelection() as Selection;
  selection.removeAllRanges();
  selection.addRange(range);
  expect(textOf(selectedIn(root, selection) as Node)).toBe("Hello you");

  const data = new Map<string, string>();
  const copy = new Event("copy", { bubbles: true, cancelable: true }) as ClipboardEvent;
  Object.defineProperty(copy, "clipboardData", { value: { setData: (k: string, v: string) => data.set(k, v) } });
  strong.dispatchEvent(copy);
  expect(copy.defaultPrevented).toBe(true);
  expect(data.get("text/plain")).toBe("Hello you");
  expect(data.get("text/html")).toBe("<p>Hello <strong>you</strong></p>");

  const field = new Event("copy", { bubbles: true, cancelable: true }) as ClipboardEvent;
  Object.defineProperty(field, "clipboardData", { value: { setData: () => {} } });
  root.querySelector("input")?.dispatchEvent(field);
  expect(field.defaultPrevented).toBe(false);
  stop();
  root.remove();
  selection.removeAllRanges();
});

it("copies the steps' lines in their order; a closed fold gives its line, not what it hides", () => {
  const root = document.createElement("div");
  root.innerHTML =
    "<p>Code is in place.</p>" +
    "<details open><summary>Ran 2 commands</summary><details><summary>Ran <code>ls</code></summary><pre>a.txt</pre></details>" +
    "<details open><summary>Ran <code>pwd</code></summary><pre>/work</pre></details></details>" +
    "<p>Done.</p>";
  expect(textOf(copyable(root))).toBe("Code is in place.\n\nRan 2 commands\n\nRan ls\n\nRan pwd\n\n/work\n\nDone.");
});

/** What a Mod+C in `root` puts on the clipboard for `range`. */
function copied(root: HTMLElement, range: Range): Map<string, string> {
  const selection = window.getSelection() as Selection;
  selection.removeAllRanges();
  selection.addRange(range);
  const stop = cleanCopies(root);
  const data = new Map<string, string>();
  const copy = new Event("copy", { bubbles: true, cancelable: true }) as ClipboardEvent;
  Object.defineProperty(copy, "clipboardData", { value: { setData: (k: string, v: string) => data.set(k, v) } });
  root.dispatchEvent(copy);
  stop();
  selection.removeAllRanges();
  return data;
}

it("copies words selected within one run of text or within code as just those characters, everywhere", () => {
  // Owner, 2026-12-11: a line selected in a code block pasted with quotes around it.
  const root = rendered(
    `${SOURCE}\n\nRun \`uv run server.py\` on **the pod**, see [env.sh](env.sh).\n\n\`\`\`\nhttps://pod.example/?code=0uR9SaDIjpjf\n  indented  line\n\`\`\``,
  );
  document.body.append(root);
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  let checked = 0;
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const inPre = node.parentElement?.closest("pre") !== null;
    for (const [from, to] of [
      [0, node.length],
      [1, node.length - 1],
    ] as const) {
      if (to - from < 1 || !node.data.slice(from, to).trim()) continue;
      const range = document.createRange();
      range.setStart(node, from);
      range.setEnd(node, to);
      const seen = node.data.slice(from, to);
      const want = inPre ? seen : seen.replace(/\s+/g, " ");
      const data = copied(root, range);
      // Spaces at its ends aside, which a paste trims anyway.
      expect(data.get("text/plain")?.trim(), seen).toBe(want.trim());
      // No element of the page goes with it: no code mark, heading, link or quote to paste as marks.
      expect(data.get("text/html"), seen).not.toMatch(/<(?!br>)/);
      checked += 1;
    }
  }
  expect(checked).toBeGreaterThan(20);

  // A painted code line is several runs; it is still only its characters, line breaks and spaces kept.
  const pre = document.createElement("pre");
  pre.innerHTML =
    '<code class="language-sh"><span class="k">curl</span> <span class="s">\'https://h.example\'</span>\n  <span class="k">next</span></code>';
  root.append(pre);
  const range = document.createRange();
  range.setStart(pre.querySelector(".k")?.firstChild as Node, 0);
  range.setEnd(pre.querySelectorAll(".k")[1]?.firstChild as Node, 4);
  const data = copied(root, range);
  expect(data.get("text/plain")).toBe("curl 'https://h.example'\n  next");
  expect(data.get("text/html")).toBe("curl 'https://h.example'<br>  next");
  root.remove();
});
