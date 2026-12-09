import { expect, it } from "vitest";
import { linkTasks } from "./task-links";

it("links quoted titles of known tasks only, outside code and links, and keeps the dot up to date", () => {
  const root = document.createElement("div");
  root.innerHTML =
    '<p>«Share hub» and “Board” wait; "Other" is not a task.</p><p><code>"Share hub"</code> <a href="x">"Board"</a></p>';
  const tasks = new Map([
    ["Share hub", { id: "a", works: true }],
    ["Board", { id: "b", works: false }],
  ]);
  linkTasks(root, tasks);
  const links = () =>
    [...root.querySelectorAll("a.task")].map((a) => [a.textContent, a.getAttribute("href"), a.className]);
  expect(links()).toEqual([
    ["Share hub", "task:a", "task works"],
    ["Board", "task:b", "task"],
  ]);
  expect(root.querySelector("p")?.textContent).toBe('«Share hub» and “Board” wait; "Other" is not a task.');
  linkTasks(root, new Map([["Share hub", { id: "a", works: false }]]));
  expect(links()[0]?.[2]).toBe("task");
});
