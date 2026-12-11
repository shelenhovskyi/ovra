import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Project } from "../lib/protocol";
import { HUES, openProjects } from "../shell/open-projects.svelte";
import { projectIcons } from "../shell/project-icon.svelte";
import ProjectIconPicker from "./ProjectIconPicker.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  projectIcons().choose("p-dress", null);
});

const project: Project = {
  id: "p-dress",
  name: "spark-ios",
  root: "/w/spark-ios",
  last_opened_ms: null,
  trusted: false,
};

function show() {
  if (!openProjects().list.some((p) => p.id === project.id)) openProjects().join({ ...project });
  app = mount(ProjectIconPicker, { target, props: { top: 0, left: 0, project, onclose: () => {} } });
  flushSync();
}

const press = (selector: string) => {
  target.querySelector<HTMLButtonElement>(selector)?.click();
  flushSync();
};
const mark = () => target.querySelector(".now .pmark");

it("draws a picked symbol on the mark at once, and goes back to letters", () => {
  show();
  expect(mark()?.textContent).toBe("SI");
  press('[aria-label="Bug"]');
  expect(projectIcons().drawn("p-dress")).toEqual({ symbol: "bug" });
  expect(mark()?.querySelector("svg.symbol")).not.toBeNull();
  expect(target.querySelector('[aria-label="Bug"]')?.getAttribute("aria-pressed")).toBe("true");
  press("button.line:last-of-type");
  expect(mark()?.textContent).toBe("SI");
});

it("takes the first character typed as the emoji", () => {
  show();
  const field = target.querySelector<HTMLInputElement>("input.emoji");
  if (!field) throw new Error("no emoji field");
  field.value = "🚀 rocket";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(projectIcons().drawn("p-dress")).toEqual({ emoji: "🚀" });
  expect(mark()?.textContent).toBe("🚀");
});

it("gives the project the colour pressed", () => {
  show();
  const other = HUES.find((h) => h !== openProjects().hue("p-dress")) ?? 0;
  press(`.hue[style*="--hue: ${other}"]`);
  expect(openProjects().hue("p-dress")).toBe(other);
});

it("offers the project's own icon only when one was found", () => {
  show();
  expect(target.textContent).not.toContain("From the project");
});
