import { flushSync, mount, unmount } from "svelte";
import { expect, test } from "vitest";
import FileStatus from "./FileStatus.svelte";
import { editorPrefs } from "./prefs.svelte";
import { clearFacts, publishFacts } from "./status.svelte";

test("the status bar says No wrap only while lines do not wrap, and one press wraps them again", () => {
  const target = document.body.appendChild(document.createElement("div"));
  const app = mount(FileStatus, { target });
  const owner = {};
  publishFacts(owner, { cursor: null, language: "Swift", indent: "Tab", lineEnding: "LF" });
  editorPrefs.wordWrap = true;
  flushSync();
  const toggle = () => target.querySelector<HTMLButtonElement>("[data-testid=wrap-toggle]");
  expect(toggle()).toBeNull();
  editorPrefs.wordWrap = false;
  flushSync();
  expect(toggle()?.textContent).toBe("No wrap");
  toggle()?.click();
  flushSync();
  expect([editorPrefs.wordWrap, toggle()]).toEqual([true, null]);
  clearFacts(owner);
  unmount(app);
  target.remove();
});
