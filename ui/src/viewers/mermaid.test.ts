import { afterEach, expect, it, vi } from "vitest";
import { drawDiagrams, useMermaid } from "./mermaid";

afterEach(() => {
  document.body.replaceChildren();
});

function block(html: string): HTMLElement {
  const root = document.createElement("div");
  root.innerHTML = html;
  document.body.append(root);
  return root;
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

it("draws a mermaid block inside its own pre at the strict level, and loads nothing without one", async () => {
  const render = vi.fn(async (id: string, text: string) => ({
    svg: `<svg id="${id}"><marker id="${id}_arrow"></marker><text>${text.trim()}</text></svg>`,
  }));
  const initialize = vi.fn();
  const load = vi.fn(async () => ({ initialize, render }));
  useMermaid(load);
  drawDiagrams(block('<pre><code class="language-ts">let a</code></pre>'));
  await settle();
  expect(load).not.toHaveBeenCalled();

  const root = block('<p>See</p><pre><code class="language-mermaid">graph TD; A--&gt;B\n</code></pre>');
  drawDiagrams(root);
  await settle();
  const pre = root.querySelector("pre");
  expect(pre?.classList.contains("diagram")).toBe(true);
  expect(pre?.querySelector(".diagram-svg svg")?.textContent).toBe("graph TD; A-->B");
  expect(pre?.querySelector("code")).toBeNull();
  const config = initialize.mock.calls[0]?.[0];
  expect(config).toMatchObject({ securityLevel: "strict", htmlLabels: false, startOnLoad: false });
  expect(config.secure).toEqual(expect.arrayContaining(["securityLevel", "htmlLabels", "themeCSS", "theme"]));

  // The same diagram drawn again (a row drawn anew) comes from what was drawn, with ids of its own.
  const again = block('<pre><code class="language-mermaid">graph TD; A--&gt;B\n</code></pre>');
  drawDiagrams(again);
  await settle();
  expect([load.mock.calls.length, render.mock.calls.length]).toEqual([1, 1]);
  const first = pre?.querySelector("svg")?.id;
  const second = again.querySelector("svg")?.id;
  expect(second).not.toBe(first);
  expect(again.querySelector("marker")?.id).toBe(`${second}_arrow`);
});

it("tries to load the library again after a load failed", async () => {
  const render = vi.fn(async (id: string) => ({ svg: `<svg id="${id}"></svg>` }));
  const load = vi
    .fn()
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue({ initialize: () => {}, render });
  useMermaid(load);
  const failed = block('<pre><code class="language-mermaid">graph LR; A</code></pre>');
  drawDiagrams(failed);
  await settle();
  expect(failed.querySelector(".diagram-note")).not.toBeNull();
  const later = block('<pre><code class="language-mermaid">graph LR; B</code></pre>');
  drawDiagrams(later);
  await settle();
  expect(later.querySelector("pre.diagram svg")).not.toBeNull();
});

it("keeps the source with a quiet line when the diagram does not parse", async () => {
  useMermaid(async () => ({
    initialize: () => {},
    render: async () => {
      throw new Error("Parse error on line 1");
    },
  }));
  const root = block('<pre><code class="language-mermaid">graph ???</code></pre>');
  drawDiagrams(root);
  await settle();
  expect(root.querySelector("pre")?.classList.contains("diagram")).toBe(false);
  expect(root.querySelector(".diagram-note")?.textContent).toBe("Could not draw this diagram; its source:");
  expect(root.querySelector("code")?.textContent).toBe("graph ???");
});
