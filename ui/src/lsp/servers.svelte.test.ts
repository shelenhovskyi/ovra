import { expect, it, vi } from "vitest";
import { FakeLspCore } from "./fake-lsp";
import { type LanguageServerStatus, languageServers } from "./servers.svelte";

it("keeps its hints live after the component that asked for it first is gone", async () => {
  const core = new FakeLspCore();
  core.known = [
    { language: "go", name: "gopls", path: null, install: "go install golang.org/x/tools/gopls@latest", files: [] },
  ];
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  let lsp: LanguageServerStatus | undefined;
  // A component's effect asks first, then goes (a project switch unmounts it).
  const gone = $effect.root(() => {
    lsp = languageServers(core);
    $effect(() => {
      void lsp?.hints.length;
    });
  });
  await Promise.resolve();
  gone();
  await lsp?.show("p1");
  lsp?.needServer("go");
  expect(lsp?.hints.map((k) => k.name)).toEqual(["gopls"]);
  expect(warn.mock.calls.flat().join(" ")).not.toContain("derived_inert");
  warn.mockRestore();
});
