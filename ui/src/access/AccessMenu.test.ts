import { flushSync, mount, tick, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import AccessMenu from "./AccessMenu.svelte";

it("takes a second press for a level nothing contains, runs waiting work only when the button says so, and Escape closes only the box", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const onchoose = vi.fn(() => Promise.resolve());
  const menu = mount(AccessMenu, {
    target,
    props: {
      heading: "What this task may do without asking",
      levels: ["ask_first", "edit_files", "work_alone"],
      current: "ask_first",
      here: { sandbox: false, computer: "this Mac" },
      counts: true,
      waiting: { count: 1, commands: true },
      onchoose,
    },
  });
  const level = (id: string) => target.querySelector<HTMLButtonElement>(`[data-level="${id}"]`);
  expect(target.querySelector("[data-testid=access-sandbox]")?.textContent).toMatch(/^This Mac has no sandbox yet/);

  // One press: Edit files counts here, and the waiting command stays waiting.
  level("edit_files")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("edit_files", { runWaiting: false, optIn: false });

  // Work alone: the risk box first, the levels inert behind it.
  level("work_alone")?.click();
  flushSync();
  const box = target.querySelector<HTMLElement>("[data-testid=access-risk]");
  expect(box?.textContent).toMatch(/nothing contains a command once it runs/);
  expect(target.querySelector<HTMLElement>("[role=radiogroup]")?.inert).toBe(true);
  const confirm = target.querySelector<HTMLButtonElement>("[data-testid=access-confirm]");
  expect(confirm?.textContent).toBe("Use Work alone and run the 1 waiting command");
  expect(document.activeElement).toBe(confirm);
  expect(onchoose).toHaveBeenCalledTimes(1);

  // Escape: the box goes, the focus returns to the level that opened it.
  const press = new KeyboardEvent("keydown", { code: "Escape", bubbles: true, cancelable: true });
  confirm?.dispatchEvent(press);
  flushSync();
  await Promise.resolve();
  expect(press.defaultPrevented).toBe(true);
  expect(target.querySelector("[data-testid=access-risk]")).toBeNull();
  expect(document.activeElement).toBe(level("work_alone"));

  level("work_alone")?.click();
  flushSync();
  target.querySelector<HTMLButtonElement>("[data-testid=access-confirm]")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("work_alone", { runWaiting: true, optIn: false });
  unmount(menu);
  target.remove();
});

it("lets the person lower a stored level that does not count yet, and says when running tasks move with the project's level", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const onchoose = vi.fn(() => Promise.resolve());
  const menu = mount(AccessMenu, {
    target,
    props: {
      heading: "New tasks in spark start with",
      levels: ["ask_first", "edit_files", "work_alone"],
      current: "ask_first",
      stored: "work_alone",
      here: { sandbox: false, computer: "this Mac" },
      counts: false,
      project: "spark",
      follow: 2,
      onchoose,
    },
  });
  const level = (id: string) => target.querySelector<HTMLButtonElement>(`[data-level="${id}"]`);
  expect(level("work_alone")?.textContent).toContain("Counts once levels are on");
  level("ask_first")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("ask_first", { runWaiting: false, optIn: false });
  level("edit_files")?.click();
  flushSync();
  expect(target.querySelector("[data-testid=access-risk]")?.textContent).toContain(
    "2 running tasks follow this level and move to Edit files too.",
  );
  unmount(menu);
  target.remove();
});
