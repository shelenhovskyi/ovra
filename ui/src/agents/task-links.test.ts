import { expect, it } from "vitest";
import { linkTasks, namedTitles } from "./task-links";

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

it("names a task whose title differs only in letter case, as the Coordinator writes it at a sentence's start", () => {
  const tasks = new Map([["gather facts about the process", { id: "g", works: false }]]);
  expect(namedTitles("«Gather facts about the process» left three questions.", tasks)).toEqual([
    "gather facts about the process",
  ]);
  const root = document.createElement("div");
  root.innerHTML = "<p>«Gather facts about the process» left three questions.</p>";
  linkTasks(root, tasks);
  expect(root.querySelector("a.task")?.getAttribute("href")).toBe("task:g");
  expect(root.querySelector("a.task")?.textContent).toBe("Gather facts about the process");
});
