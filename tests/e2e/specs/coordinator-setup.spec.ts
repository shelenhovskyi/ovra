import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// Set up the Coordinator (docs/specs/coordinator-setup.md): from More, in
// place of the conversation; Pace kept by the core, an agent template
// written to the project's .ovra/agents, and back to the conversation.
test("More > Set up the Coordinator changes Pace, adds an agent and goes back", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-setup-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  await expect(field).toBeVisible();

  await centre.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Set up the Coordinator…" }).click();
  const setup = centre.getByTestId("setup-page");
  await expect(setup).toBeVisible();
  await expect(field).toBeHidden();

  const pace = setup.getByRole("radiogroup", { name: "Pace" });
  await pace.getByRole("radio", { name: "Max" }).click();
  await expect(pace.getByRole("radio", { name: "Max" })).toHaveAttribute("aria-checked", "true");
  await expect(setup).toContainText("Uses your plan about 3× faster");

  await setup.getByTestId("setup-add-agent").click();
  const sheet = centre.getByRole("dialog", { name: "New agent" });
  await sheet.getByRole("textbox", { name: "Name" }).fill("builder");
  await sheet.getByRole("textbox", { name: "When to use" }).fill("Code changes with tests");
  await sheet.getByRole("button", { name: "Save" }).click();
  await expect(sheet).toBeHidden();
  const agents = setup.getByTestId("setup-agents");
  // A project's template counts once the person trusts the project.
  await expect(agents).toContainText("builder");
  await expect(agents).toContainText("Used once you trust this project.");
  const file = join(dir, ".ovra/agents/builder.md");
  expect(existsSync(file)).toBe(true);
  expect(readFileSync(file, "utf8")).toContain("Code changes with tests");

  // Kept: it reads the same after going back and coming again.
  await page.keyboard.press("Escape");
  await expect(field).toBeVisible();
  await centre.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Set up the Coordinator…" }).click();
  await expect(setup.getByRole("radiogroup", { name: "Pace" }).getByRole("radio", { name: "Max" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  await centre.getByTestId("setup-back").click();
  await expect(field).toBeVisible();
});
