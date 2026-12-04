import { flushSync, mount, tick, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import type { AccessLevel } from "../lib/protocol";
import AccessMenu from "./AccessMenu.svelte";

it("takes a second press for a level no sandbox limits, runs waiting work only when the button says so, and Escape closes only the box", async () => {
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
  expect(target.querySelector("[data-testid=access-sandbox]")?.textContent).toBe(
    "This Mac has no sandbox. Ovra cannot limit what a command does once it runs.",
  );

  // One press: Edit files counts here, and the waiting command stays waiting.
  level("edit_files")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("edit_files", { runWaiting: false, optIn: false, commands: false });

  // Work alone: the risk box first, the levels inert behind it.
  level("work_alone")?.click();
  flushSync();
  const box = target.querySelector<HTMLElement>("[data-testid=access-risk]");
  expect(box?.textContent).toMatch(/cannot limit what a command does once it runs/);
  expect(target.querySelector<HTMLElement>("[role=radiogroup]")?.inert).toBe(true);
  const confirm = target.querySelector<HTMLButtonElement>("[data-testid=access-confirm]");
  // The button stays short; the waiting work it also runs is said above it.
  expect(confirm?.textContent).toBe("Use Work alone");
  expect(target.querySelector("[data-testid=access-runs]")?.textContent).toBe("The 1 waiting command then runs.");
  // The box holds the focus, not its yes: a repeated Enter does not confirm. Its risk is read with it.
  expect(document.activeElement).toBe(box);
  const described = box?.getAttribute("aria-describedby")?.split(" ") ?? [];
  expect(document.getElementById(described[0] ?? "")?.textContent).toMatch(/cannot limit what a command does/);
  expect(document.getElementById(described.at(-1) ?? "")?.textContent).toBe("The 1 waiting command then runs.");
  box?.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true, cancelable: true }));
  flushSync();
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
  // The press under the risk sentence is also the yes to commands without a sandbox.
  expect(onchoose).toHaveBeenLastCalledWith("work_alone", { runWaiting: true, optIn: false, commands: true });
  unmount(menu);
  target.remove();
});

it("offers the second press again at Work alone while its commands still ask, and not once they run", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const onchoose = vi.fn(() => Promise.resolve());
  const open = (commands: boolean) =>
    mount(AccessMenu, {
      target,
      props: {
        heading: "New tasks start with",
        levels: ["ask_first", "edit_files", "work_alone"],
        current: "work_alone",
        here: { sandbox: false, computer: "this Mac" },
        counts: true,
        commands,
        project: "spark",
        commandsReach: "Commands then run for every task at Work alone in spark.",
        onchoose,
      },
    });
  const work = () => target.querySelector<HTMLButtonElement>(`[data-level="work_alone"]`);
  let menu = open(false);
  expect(work()?.textContent).toContain("runs commands that only read");
  work()?.click();
  flushSync();
  // The press reaches running tasks too, so the box says so instead of "running tasks keep their level".
  const box = target.querySelector("[data-testid=access-risk]")?.textContent;
  expect(box).toContain("every task at Work alone in spark");
  expect(box).not.toContain("already running keep");
  target.querySelector<HTMLButtonElement>("[data-testid=access-confirm]")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("work_alone", { runWaiting: false, optIn: false, commands: true });
  unmount(menu);

  menu = open(true);
  expect(work()?.textContent).toContain("Edits a copy and runs plain commands.");
  work()?.click();
  flushSync();
  expect(target.querySelector("[data-testid=access-risk]")).toBeNull();
  unmount(menu);
  target.remove();
});

it("lets the person lower a stored level that does not count yet, and says running tasks keep theirs", async () => {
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
      onchoose,
    },
  });
  const level = (id: string) => target.querySelector<HTMLButtonElement>(`[data-level="${id}"]`);
  expect(level("work_alone")?.textContent).toContain("Counts once levels are on");
  level("ask_first")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("ask_first", { runWaiting: false, optIn: false, commands: false });
  level("edit_files")?.click();
  flushSync();
  expect(target.querySelector("[data-testid=access-risk]")?.textContent).toContain("Running tasks keep their level.");
  unmount(menu);
  target.remove();
});

it("gives Full access only from the second press, says what still asks, and offers it only where the core lists it", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const onchoose = vi.fn(() => Promise.resolve());
  const open = (project: string | null, levels: AccessLevel[]) =>
    mount(AccessMenu, {
      target,
      props: {
        heading: "New tasks start with",
        levels,
        current: "edit_files",
        here: { sandbox: true, computer: "this computer" },
        counts: true,
        project,
        stay: ["/data"],
        onchoose,
      },
    });
  const $ = (id: string) => target.querySelector<HTMLButtonElement>(`[data-testid=${id}]`);
  const all: AccessLevel[] = ["ask_first", "edit_files", "work_alone", "full_access"];
  let menu = open("spark", all);
  $("access-level-full_access")?.click();
  flushSync();
  const box = $("access-risk")?.textContent ?? "";
  expect(box).toContain("anything you can and use the network");
  expect(box).toContain("Keys, pushes and Ovra's own settings still ask. So do your stricter folders: /data.");
  expect(box).toContain("Scheduled tasks run at Work alone.");
  expect(onchoose).not.toHaveBeenCalled();
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=access-risk] button")]
    .find((b) => b.textContent === "Cancel")
    ?.click();
  flushSync();
  expect(onchoose).not.toHaveBeenCalled();
  $("access-level-full_access")?.click();
  flushSync();
  expect($("access-confirm")?.textContent).toBe("Give full access");
  $("access-confirm")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("full_access", { runWaiting: false, optIn: false, commands: false });
  unmount(menu);

  // A task's box: no schedule line; a core that does not list it (a remote machine): no row at all.
  menu = open(null, all);
  $("access-level-full_access")?.click();
  flushSync();
  expect($("access-risk")?.textContent).not.toContain("Scheduled");
  unmount(menu);
  menu = open(null, all.slice(0, 3));
  expect($("access-level-full_access")).toBeNull();
  unmount(menu);

  // Bypass, after Full access, apart from the ladder: its box says what Full access still asks runs too.
  menu = open("spark", [...all, "bypass"]);
  const rows = [...target.querySelectorAll("[role=radio]")].map((r) => r.getAttribute("data-level"));
  expect(rows.slice(-2)).toEqual(["full_access", "bypass"]);
  $("access-level-bypass")?.click();
  flushSync();
  const bypass = $("access-risk")?.textContent ?? "";
  expect(bypass).toContain("Nothing asks");
  expect(bypass).toContain("Only your Deny rules still refuse.");
  expect(bypass).not.toContain("still ask.");
  expect($("access-confirm")?.textContent).toBe("Use Bypass");
  $("access-confirm")?.click();
  await tick();
  expect(onchoose).toHaveBeenLastCalledWith("bypass", { runWaiting: false, optIn: false, commands: false });
  unmount(menu);
  target.remove();
});

it("offers the sandbox in Full access's box where it is off, and turning it on closes the box without a level", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  const onchoose = vi.fn(() => Promise.resolve());
  const onsandbox = vi.fn(() => Promise.resolve());
  const open = (offer: boolean) =>
    mount(AccessMenu, {
      target,
      props: {
        heading: "New tasks start with",
        levels: ["ask_first", "edit_files", "work_alone", "full_access"],
        current: "edit_files",
        here: { sandbox: false, computer: "this Mac" },
        counts: true,
        onchoose,
        onsandbox: offer ? onsandbox : null,
      },
    });
  const $ = (id: string) => target.querySelector<HTMLButtonElement>(`[data-testid=${id}]`);
  let menu = open(false);
  $("access-level-full_access")?.click();
  flushSync();
  expect($("access-sandbox-offer")).toBeNull();
  expect($("access-sandbox-on")).toBeNull();
  unmount(menu);

  menu = open(true);
  // Not for the ladder's levels: only beside Full access.
  $("access-level-work_alone")?.click();
  flushSync();
  expect($("access-sandbox-on")).toBeNull();
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=access-risk] button")]
    .find((b) => b.textContent === "Cancel")
    ?.click();
  flushSync();
  $("access-level-full_access")?.click();
  flushSync();
  expect($("access-sandbox-offer")?.textContent).toContain("commands stay in their folders");
  $("access-sandbox-on")?.click();
  await tick();
  await tick();
  expect(onsandbox).toHaveBeenCalledTimes(1);
  expect(onchoose).not.toHaveBeenCalled();
  expect($("access-risk")).toBeNull();
  unmount(menu);
  target.remove();
});
