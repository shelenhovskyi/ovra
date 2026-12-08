import { fakePhoneAccess } from "../phone-fake";
import { expect, test } from "../test";

test("phone access is turned on in Settings, shows a pairing code and says so in the top bar", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const emit = await fakePhoneAccess(page);
  await page.goto(url);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  // Phone sits under Devices.
  await settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: "Devices" }).click();
  await settings.getByTestId("open-phone").click();
  const pane = settings.getByTestId("phone-pane");
  const enabled = pane.getByTestId("phone-enabled");
  // Off until the person turns it on.
  await expect(enabled).not.toBeChecked();
  await expect(page.getByTestId("phone-indicator")).toHaveCount(0);

  await enabled.check();
  await expect(pane.getByTestId("phone-url")).toHaveText("Phones open https://192.168.1.20:52044");
  await expect(page.getByTestId("phone-indicator")).toHaveText("Phone access on");
  await pane.getByTestId("phone-pair").click();
  const pairing = pane.getByTestId("phone-pairing");
  // The certificate page comes first; the pairing code once the phone trusts it.
  await expect(pairing.getByRole("img", { name: "QR code for Ovra's certificate" })).toBeVisible();
  emit({ type: "remote.certificate_trusted" });
  await expect(pairing.getByRole("img", { name: "QR code for pairing a phone" })).toBeVisible();
  await expect(pane.getByTestId("phone-pairing-left")).toContainText(/4:5\d|5:00/);

  // The phone asks: the question comes over Settings on a dimmed window,
  // and Tab keeps to its two answers.
  emit({ type: "remote.pairing_request", data: { id: "r1", name: "iPhone", code: "4490" } });
  const prompt = page.getByRole("alertdialog", { name: "Let “iPhone” connect?" });
  const deny = prompt.getByRole("button", { name: "Deny" });
  await expect(deny).toBeFocused();
  await expect(page.getByTestId("pairing-scrim")).toBeVisible();
  const covered = await page.evaluate(() => {
    const at = (x: number, y: number) =>
      document.elementFromPoint(x, y)?.closest("[data-testid]")?.getAttribute("data-testid");
    const box = document.querySelector("[data-testid=pairing-prompt]")?.getBoundingClientRect();
    if (!box) return [];
    return [at(box.x + box.width / 2, box.y + box.height / 2), at(4, window.innerHeight - 4)];
  });
  expect(covered).toEqual(["pairing-prompt", "pairing-scrim"]);
  await page.keyboard.press("Tab");
  await expect(prompt.getByRole("button", { name: "Allow" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(deny).toBeFocused();
  await deny.click();
  await expect(prompt).toHaveCount(0);
  await expect(page.getByTestId("pairing-scrim")).toHaveCount(0);

  await enabled.uncheck();
  await expect(pairing).toHaveCount(0);
  await expect(page.getByTestId("phone-indicator")).toHaveCount(0);
});
