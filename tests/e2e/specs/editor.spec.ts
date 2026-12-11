import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { expect, loadProject, test } from "../test";

test("edit a file with highlighting and save it to disk", { tag: "@journey" }, async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-editor-"));
  writeFileSync(join(dir, "main.rs"), "fn main() {\n    run();\n}\n");

  await page.clock.install();
  await loadProject(page, dir, url, { side: { tab: "files", width: "full" } });
  await page.getByRole("treeitem", { name: /main\.rs/ }).click();
  await page.keyboard.press("ControlOrMeta+Alt+E");

  const editor = page.getByTestId("side-over");
  await expect(editor.locator(".cm-line").first()).toHaveText("fn main() {");
  await expect(editor.locator(".tok-keyword").first()).toHaveText("fn");

  await editor.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.insertText("// saved");
  await expect(page.getByTestId("editor-dirty")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+S");
  await expect(page.getByTestId("editor-dirty")).toBeHidden();
  expect(readFileSync(join(dir, "main.rs"), "utf8")).toBe("fn main() {\n    run();\n}\n// saved");

  // Brackets close as they are typed, and Enter between a pair indents.
  await page.keyboard.press("Enter");
  await page.keyboard.type("fn f() {");
  await page.keyboard.press("Enter");
  await page.keyboard.type("x;");
  await expect(editor.locator(".cm-line").nth(5)).toHaveText("    x;");
  await expect(editor.locator(".cm-line").nth(6)).toHaveText("}");
  await page.keyboard.press("ControlOrMeta+S");
  await expect(page.getByTestId("editor-dirty")).toBeHidden();

  // Local history kept the opened and both saved versions; picking one puts it back, unsaved.
  await page.keyboard.press("ControlOrMeta+Shift+P");
  await page.getByRole("combobox").fill("local history");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("option")).toHaveCount(3);
  await page.getByRole("option").last().click();
  await expect(editor.locator(".cm-line")).toHaveCount(4);
  await expect(page.getByTestId("editor-dirty")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Z");
  await expect(page.getByTestId("editor-dirty")).toBeHidden();

  // The breadcrumbs name the function around the cursor; its body folds and unfolds.
  await page.keyboard.press("ControlOrMeta+Home");
  // The symbols are read again 0.3 s after the last change.
  await page.clock.fastForward(300);
  await expect(page.getByRole("navigation", { name: "Breadcrumbs" }).locator(".symbol")).toHaveText("main");
  await page.keyboard.press("Control+Shift+BracketLeft");
  await expect(editor.locator(".cm-foldPlaceholder")).toBeVisible();
  await page.keyboard.press("Control+Shift+BracketRight");
  await expect(editor.locator(".cm-foldPlaceholder")).toBeHidden();
});

test("reopens the file that was open when the project was left", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-reopen-"));
  writeFileSync(join(dir, "notes.md"), "# Notes\n");

  // Resolves once the core has stored notes.md as the active file.
  const saved = new Promise<void>((resolve) => {
    page.on("websocket", (ws) => {
      let id: number | null = null;
      ws.on("framesent", ({ payload }) => {
        const frame = JSON.parse(String(payload));
        if (frame.method === "projects.set_state" && frame.params.state.active_file === "notes.md") id = frame.id;
      });
      ws.on("framereceived", ({ payload }) => {
        if (id !== null && JSON.parse(String(payload)).id === id) resolve();
      });
    });
  });

  await loadProject(page, dir, url, { side: { tab: "files", width: "full" } });
  await page.getByRole("treeitem", { name: /notes\.md/ }).click();
  await expect(page.getByTestId("side-over")).toContainText("Notes");
  await saved;

  // A reload opens the project again by itself, with its file.
  await page.reload();
  await expect(page.getByTestId("project-name")).toContainText(basename(dir));
  await expect(page.getByTestId("side-over")).toContainText("Notes");
});

test("the editor's context menu finds in the file, Ctrl+G and file:line go to a line, and Go back returns", async ({
  page,
}) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-menu-"));
  writeFileSync(join(dir, "main.rs"), "fn main() {}\n");
  writeFileSync(join(dir, "long.rs"), Array.from({ length: 80 }, (_, i) => `// line ${i + 1}`).join("\n"));

  await loadProject(page, dir, url, { side: { tab: "files", width: "full" } });
  await page.getByRole("treeitem", { name: /main\.rs/ }).click();
  await page.keyboard.press("ControlOrMeta+Alt+E");
  const content = page.getByTestId("side-over").locator(".cm-content");
  await expect(content).toHaveText("fn main() {}");

  await content.click({ button: "right" });
  const menu = page.getByRole("menu");
  await expect(menu.getByRole("menuitem", { name: "Copy relative path", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(menu).toBeHidden();
  await expect(content).toBeFocused();

  await content.click({ button: "right" });
  await menu.getByRole("menuitem", { name: "Find", exact: true }).click();
  await expect(page.locator(".cm-search input[name=search]")).toBeFocused();

  await content.click();
  await page.keyboard.press("Control+G");
  await expect(page.locator(".cm-goto-line input")).toBeFocused();

  // The status bar's cursor follows the selection and opens "Go to line…" too.
  await page.keyboard.press("Escape");
  await content.click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.press("Shift+Home");
  const facts = page.getByTestId("file-status");
  // No indentation in the text: the tab size preference (4 by default) says.
  await expect(facts).toHaveText(/Ln 2, Col 1\s+Rust\s+Spaces: 4\s+LF/);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Shift+End");
  await expect(facts.getByRole("button")).toHaveText("Ln 1, Col 13 (12 selected)");
  await facts.getByRole("button").click();
  await expect(page.locator(".cm-goto-line input")).toBeFocused();

  // Go to file with a line, then back and forward; in the text, the editor's own Alt+Left gives way.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Alt+P");
  await page.getByRole("combobox").fill("long.rs:60:4");
  await expect(page.getByRole("option", { selected: true })).toContainText("long.rs Line 60, column 4");
  await page.keyboard.press("Enter");
  await expect(facts).toContainText("Ln 60, Col 4");
  await expect(content).toBeFocused();
  const [back, forward] =
    process.platform === "darwin" ? ["Control+Minus", "Control+Shift+Minus"] : ["Alt+ArrowLeft", "Alt+ArrowRight"];
  await page.keyboard.press(back);
  await expect(content).toHaveText("fn main() {}");
  await page.keyboard.press(forward);
  await expect(facts).toContainText("Ln 60, Col 4");
});

test("Mod+I edits the selected lines with the agent; each part keeps or undoes", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-inline-"));
  writeFileSync(join(dir, "main.rs"), "fn main() {\n    run();\n\n    stop();\n}\n");
  await loadProject(page, dir, url, { side: { tab: "files", width: "full" } });
  await page.getByRole("treeitem", { name: /main\.rs/ }).click();
  await page.keyboard.press("ControlOrMeta+Alt+E");
  const editor = page.getByTestId("side-over");
  await editor.locator(".cm-line").nth(1).click();
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("ControlOrMeta+I");
  const ask = page.getByRole("textbox", { name: "What to change in lines 2 to 4" });
  await ask.fill("shout");
  await ask.press("Enter");
  // The fake agent answers with the lines in capitals.
  await expect(editor.locator(".cm-line").nth(1)).toHaveText("    RUN();");
  const parts = page.getByTestId("inline-part");
  await expect(parts).toHaveCount(2);
  await parts.last().getByRole("button", { name: /^Undo/ }).click();
  await expect(editor.locator(".cm-line").nth(3)).toHaveText("    stop();");
  await parts.first().getByRole("button", { name: /^Keep/ }).click();
  await expect(parts).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+S");
  await expect(page.getByTestId("editor-dirty")).toBeHidden();
  expect(readFileSync(join(dir, "main.rs"), "utf8")).toBe("fn main() {\n    RUN();\n\n    stop();\n}\n");
});
