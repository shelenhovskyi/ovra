import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { PANES } from "./panes.svelte";

// The user guide's Settings page (docs/guide/settings.md) is what agents
// answer from when the person asks where a setting is (the about_ovra
// tool), so it names every pane Settings has, and no pane it no longer has.
const guide = readFileSync(`${import.meta.dirname}/../../../docs/guide/settings.md`, "utf8");
const headings = [...guide.matchAll(/^## (.+)$/gm)].map((m) => m[1]);

it("the guide has a section for every Settings pane and none for a gone one", () => {
  expect([...headings].sort()).toEqual(PANES.map((pane) => pane.title).sort());
});

it("the guide puts each pane under the group page Settings shows it under", () => {
  const sections = guide.split(/^## /m).slice(1);
  for (const pane of PANES.filter((p) => p.under)) {
    const parent = PANES.find((p) => p.id === pane.under)?.title;
    const section = sections.find((s) => s.startsWith(`${pane.title}\n`));
    expect(section, pane.title).toContain(`Under ${parent}`);
  }
});
