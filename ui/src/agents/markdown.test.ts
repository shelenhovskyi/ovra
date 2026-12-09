import { expect, it, vi } from "vitest";
import { plainChat, renderChat, renderChatKept, tidyLists } from "./markdown";

it("shows lists, emphasis, code and headings", () => {
  const html = renderChat("## Plan\n\n- **one** and `two`\n- _three_\n\n```rust\nfn main() {}\n```");
  // Headings sit under the task's h3 in the page outline.
  expect(html).toContain('<h5 class="md-h2">Plan</h5>');
  expect(renderChat("# A\n\n### B")).toBe('<h4 class="md-h1">A</h4>\n<h6 class="md-h3">B</h6>');
  expect(html).toContain("<li><strong>one</strong> and <code>two</code></li>");
  expect(html).toContain("<em>three</em>");
  expect(html).toContain('<div class="md-code"><pre><code class="language-rust">fn main() {}\n</code></pre></div>');
});

it("never lets an agent's text add markup, scripts or remote images", () => {
  const html = renderChat(
    [
      "<script>alert(1)</script>",
      '<img src=x onerror="alert(1)">',
      '<iframe src="https://evil.example"></iframe>',
      "[click](javascript:alert(1))",
      "![tracker](https://evil.example/pixel.png)",
      '```"><img src=x onerror=alert(1)>\nx\n```',
    ].join("\n\n"),
  );
  const doc = new DOMParser().parseFromString(html, "text/html");
  expect(doc.querySelectorAll("script, img, iframe").length).toBe(0);
  for (const el of doc.body.querySelectorAll("*")) {
    for (const attr of el.attributes) expect(attr.name).not.toMatch(/^on/);
  }
  expect(doc.querySelector("a")?.getAttribute("href") ?? "").not.toMatch(/javascript/i);
  expect(html).toContain("[tracker]");
  expect(html).toContain("&lt;script&gt;");
});

it("shows where a link goes and keeps task-list boxes read-only", () => {
  const html = renderChat("[docs](https://example.com)\n\n- [x] done");
  const doc = new DOMParser().parseFromString(html, "text/html");
  expect(doc.querySelector("a")?.getAttribute("title")).toBe("https://example.com");
  expect(doc.querySelector("input")?.hasAttribute("disabled")).toBe(true);
});

it("keeps no target for links Ovra would not follow", () => {
  const doc = new DOMParser().parseFromString(renderChat("[m](mailto:a@b.c) [x](xmpp:a) [i](irc://h/c)"), "text/html");
  const links = [...doc.querySelectorAll("a")];
  expect(links.length).toBe(3);
  for (const a of links) expect(a.hasAttribute("href")).toBe(false);
});

it("gives screen readers the words without the Markdown marks", () => {
  const text =
    "# Summary\n\nFixed **two** bugs:\n\n- one\n- two\n\n| Step | Who |\n|---|---|\n| test | me |\n\n```rust\nfn main() {}\n```";
  expect(plainChat(text)).toBe("Summary Fixed two bugs: one two Step Who test me fn main() {}");
});

it("shows a numbered list as a list when the agent starts it under a line of text", () => {
  // Markdown lets only a list from 1 break into a paragraph: "2." and on ran into the text.
  expect(tidyLists("Next:\n2. Fix the race\n3. Fix the test")).toBe("Next:\n\n2. Fix the race\n3. Fix the test");
  // The first item in the middle of the line moves to a line of its own.
  expect(tidyLists("Can do now: 1. **Race** in it\n2. Slow test\n3. Typo")).toBe(
    "Can do now:\n\n1. **Race** in it\n2. Slow test\n3. Typo",
  );
  const doc = new DOMParser().parseFromString(renderChat("Can do now: 1. Race\nmore of it\n2. Slow test"), "text/html");
  expect([...doc.querySelectorAll("ol > li")].map((li) => li.textContent?.trim())).toEqual([
    "Race\nmore of it",
    "Slow test",
  ]);
});

it("leaves lists, numbers in text and code blocks as they are", () => {
  for (const text of [
    "1. one\n2. two\n3. three",
    "1. one\n   still one\n2. two",
    "- a\n- b\n\nIn 2. place",
    "```\nsteps:\n2. not a list\n```",
    "# Title\n2. after a heading",
  ]) {
    expect(tidyLists(text)).toBe(text);
  }
});

it("keeps a finished text's render: the second time it is not parsed again", () => {
  const text = "Kept **once**, read twice";
  const first = renderChatKept(text);
  expect(first).toBe(renderChat(text));
  const parse = vi.spyOn(DOMParser.prototype, "parseFromString");
  expect(renderChatKept(text)).toBe(first);
  expect(parse).not.toHaveBeenCalled();
  parse.mockRestore();
});

it("shows a code span that names a file as its name and line, the whole path on hover", () => {
  const doc = new DOMParser().parseFromString(
    renderChat(
      "Cause in `Modules/Record/RecordModel.swift:179`, see `spec.md:137,145`, `RecordSettingsBar.swift:28–44` and `.build/feedback/`.",
    ),
    "text/html",
  );
  const links = [...doc.querySelectorAll(".file")];
  expect(links.map((a) => a.textContent)).toEqual([
    "RecordModel.swift:179",
    "spec.md:137,145",
    "RecordSettingsBar.swift:28–44",
    "feedback/",
  ]);
  // A folder shows its name but is no link: the editor opens files.
  expect(links.map((a) => a.getAttribute("href"))).toEqual([
    "Modules/Record/RecordModel.swift:179",
    "spec.md:137",
    "RecordSettingsBar.swift:28",
    null,
  ]);
  expect(links[3]?.localName).toBe("span");
  expect(links[0]?.getAttribute("title")).toBe("Modules/Record/RecordModel.swift:179");
  expect(links[0]?.querySelector(".line")?.textContent).toBe(":179");
});

it("leaves code that is no path as code", () => {
  const html = renderChat(
    "`roll.radius: 12` `Spacing.sm` `.playing` `state == .ready` `origin/dev` `{A,B}.swift` `https://x.io/a.ts` `Node.js` `self.m`\n\n```\na/b.ts\n```\n\n[**`x.ts`**](https://example.com)",
  );
  expect(html).not.toContain('class="file"');
  expect(html).toContain("<code>Spacing.sm</code>");
  expect(html).toContain("<code>Node.js</code>");
  // Code in a link stays code: a press follows the link.
  expect(html).toContain(
    '<a href="https://example.com" title="https://example.com"><strong><code>x.ts</code></strong></a>',
  );
});

it("puts a table in a frame of its own, so the table fills it", () => {
  expect(renderChat("| a | b |\n| - | - |\n| 1 | 2 |")).toMatch(/^<div class="md-table"><table>\s*<thead>/);
});

it("shows a web link whose words are a ticket's number as a ticket", () => {
  const html = renderChat(
    "[63850](https://t.example/issues/63850), [#12](https://t.example/12), [IOS-412](https://t.example/IOS-412), [the bug 7](https://t.example/7), [63851](tests/a.ts)",
  );
  expect([...html.matchAll(/<a [^>]*class="ticket"[^>]*>([^<]+)</g)].map((m) => m[1])).toEqual([
    "63850",
    "#12",
    "IOS-412",
  ]);
});
