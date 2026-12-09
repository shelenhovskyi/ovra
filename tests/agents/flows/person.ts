// The person: looks at the window every few seconds and does what a person
// would to keep the work going, and writes down every press. Nothing here
// knows what the agents are doing except through the page.
import type { Locator, Page } from "@playwright/test";

export interface Press {
  at: number;
  kind: "allow" | "question" | "keep" | "other" | "navigate" | "typed";
  label: string;
  context: string;
  where: string;
}

/** What the person answers when an agent asks in words. */
export interface Answers {
  /** First matching pattern wins; else the suggested or first option. */
  words?: [RegExp, string][];
  /** Deny instead of Allow when the asked step matches. */
  deny?: RegExp;
  /** Keep finished work when Ovra asks (the default) or leave it waiting. */
  keep?: boolean;
  /** At the first approval, raise the task's access to this level instead of answering it. */
  raise?: string;
  /** Leave agents' questions unanswered (the person answers later, in words). */
  hold?: boolean;
}

/** An element's text as the person sees it: laid out, without visually hidden labels. */
// biome-ignore lint/performance/useDomNodeTextContent: textContent would add the hidden labels a person never reads.
export const shownText = (el: Element): string => (el as HTMLElement).innerText;

const FALLBACK = "Yes, go ahead with what you suggest.";

function squash(text: string, max = 400): string {
  return text.replace(/\s+/g, " ").trim().slice(0, max);
}

async function visible(l: Locator): Promise<boolean> {
  return l.isVisible().catch(() => false);
}

async function where(page: Page): Promise<string> {
  const head = page.locator("main h1, main h2, [data-testid=task-title]").first();
  return squash((await head.textContent({ timeout: 500 }).catch(() => "")) ?? "", 80);
}

function wordsFor(text: string, answers: Answers): string {
  for (const [pattern, reply] of answers.words ?? []) if (pattern.test(text)) return reply;
  return FALLBACK;
}

/**
 * Answers one thing on screen that waits for the person, if any; returns
 * what was pressed. One press per call, so the page can redraw in between.
 */
export async function actOnce(page: Page, answers: Answers, t0: number): Promise<Press | null> {
  const at = Math.round((Date.now() - t0) / 1000);
  const here = await where(page);

  // 1. An approval: the primary Allow button of an approval box.
  const allow = page.getByRole("button", { name: /^(Allow once|Allow|Allow all|Open it|Run it)\b/ });
  for (const button of await allow.all()) {
    if (!(await visible(button))) continue;
    if (answers.raise) {
      const level = answers.raise;
      answers.raise = undefined;
      // The task's access is in its More menu ("Access: Edit files…").
      const more = page.getByRole("button", { name: "More", exact: true }).first();
      if (await visible(more)) {
        await more.click();
        await page
          .getByRole("menuitem", { name: /^Access:/ })
          .first()
          .click();
        await page
          .getByRole("radio", { name: new RegExp(`^${level}`) })
          .first()
          .click();
        await page.waitForTimeout(600);
        const confirm = page.getByRole("button", { name: new RegExp(`^(Use ${level}|Give full access)`) }).first();
        const box = squash(
          await page
            .getByRole("radiogroup")
            .first()
            .locator("xpath=..")
            .evaluate(shownText)
            .catch(() => ""),
        );
        if (await visible(confirm)) await confirm.click();
        await page.keyboard.press("Escape");
        return { at, kind: "other", label: `raise access to ${level}`, context: box, where: here };
      }
    }
    const card = button.locator(
      "xpath=ancestor::*[self::section or self::footer or contains(@class,'footer') or contains(@class,'approval') or contains(@class,'parts')][1]",
    );
    const context = squash((await card.evaluate(shownText).catch(() => "")) || (await button.evaluate(shownText)));
    // The box arms itself after a moment; a press before that does nothing.
    await page
      .waitForFunction((el) => el?.getAttribute("aria-disabled") !== "true", await button.elementHandle(), {
        timeout: 5000,
      })
      .catch(() => {});
    if (answers.deny?.test(context)) {
      const deny = card.getByRole("button", { name: "Deny", exact: true }).first();
      await deny.click();
      return { at, kind: "allow", label: "Deny", context, where: here };
    }
    const label = squash(await button.evaluate(shownText), 60);
    await button.click();
    return { at, kind: "allow", label, context, where: here };
  }

  // 2. A task's question cards (footer "Asks you").
  for (const card of answers.hold ? [] : await page.getByTestId("task-ask").all()) {
    if (!(await visible(card))) continue;
    const context = squash(await card.evaluate(shownText));
    const apply = card.getByRole("button", { name: "Apply", exact: true }).first();
    if (await visible(apply)) {
      await apply.click();
      return { at, kind: "allow", label: "Apply", context, where: here };
    }
    const suggested = card.locator(".options button.btn.primary").first();
    const options = card.locator(".options button.btn:not([data-testid=task-ask-words])");
    const pick = (await visible(suggested)) ? suggested : options.first();
    if (await visible(pick)) {
      const label = squash(await pick.evaluate(shownText), 80);
      await pick.click();
      return { at, kind: "question", label, context, where: here };
    }
    const words = card.getByTestId("task-ask-words");
    if (await visible(words)) {
      await words.click();
      const reply = wordsFor(context, answers);
      await page.keyboard.insertText(reply);
      await page.keyboard.press("ControlOrMeta+Enter");
      return { at, kind: "question", label: `typed: ${reply}`, context, where: here };
    }
  }

  // 3. The Coordinator's "Questions for you" rows.
  const questions = page.getByTestId("coordinator-questions");
  if (!answers.hold && (await visible(questions))) {
    const send = questions.getByRole("button", { name: /^Send \d+ answers?$/ });
    for (const row of await questions.locator("button[data-row]").all()) {
      if (!(await visible(row))) continue;
      const state = squash(
        await row
          .locator(".a")
          .evaluate(shownText)
          .catch(() => ""),
      );
      if (!/^(Reply|Needs your OK)$/.test(state)) continue;
      const context = squash((await row.getAttribute("title")) ?? (await row.evaluate(shownText)));
      if ((await row.getAttribute("aria-expanded")) !== "true") await row.click();
      // A setting the agent asks for (an access level, a site, a folder): the person agrees.
      const apply = questions.getByRole("button", { name: "Apply", exact: true }).first();
      if (await visible(apply)) {
        await apply.click();
        return {
          at,
          kind: "allow",
          label: `Apply: ${squash(
            await row
              .locator(".q")
              .evaluate(shownText)
              .catch(() => ""),
            80,
          )}`,
          context,
          where: here,
        };
      }
      const radios = questions.getByRole("radio");
      const suggested = radios.filter({ hasText: "Suggested" }).first();
      if (await visible(suggested)) {
        const label = squash(await suggested.evaluate(shownText), 80);
        await suggested.click();
        return { at, kind: "question", label, context, where: here };
      }
      if (await visible(radios.first())) {
        const label = squash(await radios.first().evaluate(shownText), 80);
        await radios.first().click();
        return { at, kind: "question", label, context, where: here };
      }
      const reply = wordsFor(context, answers);
      await questions.locator("textarea").first().fill(reply);
      return { at, kind: "question", label: `typed: ${reply}`, context, where: here };
    }
    if (await visible(send)) {
      const label = squash(await send.evaluate(shownText), 40);
      await send.click();
      return { at, kind: "other", label, context: "send answers", where: here };
    }
  }

  // 4. A row under "These wait for you" that opens in place (an approval, a review).
  for (const wait of await page.getByTestId("coordinator-wait").all()) {
    const opener = wait.locator("[aria-expanded=false]").first();
    if (!(await visible(opener))) continue;
    const context = squash(await wait.evaluate(shownText));
    await opener.click();
    return { at, kind: "navigate", label: "open the waiting row", context, where: here };
  }

  // 5. A task the Coordinator proposes and waits to start.
  const waits = page.getByTestId("coordinator-waits");
  const start = waits.getByRole("button", { name: "Start", exact: true }).first();
  if (await visible(start)) {
    const context = squash(await waits.evaluate(shownText));
    await start.click();
    return { at, kind: "other", label: "Start (proposal)", context, where: here };
  }

  // 6. Settings an agent asks for, or anything else Ovra put a primary button on.
  if (answers.keep !== false) {
    const keep = page.getByRole("button", { name: /^(Keep|Keep all \d+|Keep changes|Keep anyway)$/ });
    for (const button of await keep.all()) {
      if (!(await visible(button))) continue;
      if ((await button.getAttribute("aria-disabled")) === "true" || (await button.isDisabled())) continue;
      const context = squash(
        await button
          .locator("xpath=ancestor::*[self::section or self::footer or self::div][2]")
          .evaluate(shownText)
          .catch(() => ""),
      );
      await button.click();
      return {
        at,
        kind: "keep",
        label: squash(await button.evaluate(shownText).catch(() => "Keep"), 40),
        context,
        where: here,
      };
    }
  }
  return null;
}
