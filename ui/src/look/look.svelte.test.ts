import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

beforeEach(() => vi.resetModules());

afterEach(() => {
  localStorage.clear();
  vi.resetModules();
  document.getElementById("ovra-theme")?.remove();
});

it("keeps only the person's own themes from storage, cleaned to data", async () => {
  localStorage.setItem(
    "ovra.look",
    JSON.stringify({
      appearance: "dark",
      theme: "own-a",
      themes: [
        { id: "own-a", name: "A", dark: { accent: "#112233", text: "red;}body{x:1" }, light: {} },
        { id: "paper", name: "Fake Paper", dark: { accent: "#000000" }, light: {} },
      ],
    }),
  );
  const { look } = await import("./look.svelte");
  expect(look.appearance).toBe("dark");
  expect(look.themes).toEqual([{ id: "own-a", name: "A", dark: { accent: "#112233" }, light: {} }]);
  expect(look.chosen.id).toBe("own-a");
});

it("draws the chosen scheme, the one being edited over it, and leaves a remote window its accent", async () => {
  const { look, startLook } = await import("./look.svelte");
  const root = document.createElement("html");
  root.dataset.remote = "";
  const stop = startLook(root);
  look.setAppearance("light");
  flushSync();
  expect(root.dataset.scheme).toBe("light");
  look.showScheme = "dark";
  flushSync();
  expect(root.dataset.scheme).toBe("dark");
  look.showScheme = null;
  const own = look.keep({ id: "own-b", name: "B", dark: {}, light: { accent: "#224466", s1: "#fafafa" } });
  look.choose(own.id);
  flushSync();
  expect(root.dataset.theme).toBe("own-b");
  const css = document.getElementById("ovra-theme")?.textContent ?? "";
  expect(css).toContain("--s1: #fafafa;");
  expect(css).not.toContain("--accent:");
  look.choose("paper");
  look.setAppearance("system");
  flushSync();
  expect(root.dataset.theme).toBeUndefined();
  expect(document.getElementById("ovra-theme")).toBeNull();
  stop();
});

it("follows a change another window saved", async () => {
  const { look, startLook } = await import("./look.svelte");
  const stop = startLook(document.createElement("html"));
  localStorage.setItem("ovra.look", JSON.stringify({ appearance: "light", theme: "dusk", themes: [] }));
  window.dispatchEvent(new StorageEvent("storage", { key: "ovra.look" }));
  expect(look.appearance).toBe("light");
  expect(look.themeId).toBe("dusk");
  stop();
});
