// Prototype for a conversation that keeps its end in view by itself: the
// scroller is a `flex-direction: column-reverse` box around one child that
// holds the entries in their usual order. Its scroll position counts from
// the end (0 at the end, negative above it), so the browser keeps the end
// where it is as content changes, with no script and without scroll
// anchoring, which WebKit (the macOS app's engine) does not have. Today
// `ui/src/kit/follow-end.ts` re-pins the end from scroll and size events and
// guesses who moved the view.
//
//   node tests/e2e/ux/column-reverse.ts [--browser chromium|webkit]
//
// Plays the moves a conversation makes against both layouts, in both engines
// unless one is named, WebKit twice: as Playwright builds it (scroll anchoring
// on, an unshipped feature) and as Safari 26 ships it (no scroll anchoring,
// the macOS app's case). Prints where the view ended up:
//
//   column   the layout today, a plain block scroller with the browser's own
//            scroll anchoring and no script (what followEnd has to mend)
//   reverse  the column-reverse box, no script
//
// "end" scenarios start at the end and must stay there (gap 0); "read"
// scenarios start with the person scrolled up and must leave the line they
// read where it was (moved 0). Needs no app: the page is built here.

import { type Browser, chromium, type Page, webkit } from "@playwright/test";

type Layout = "column" | "reverse";

/** Safari has no scroll anchoring yet; Playwright's WebKit turns the unshipped feature on, so "mac" turns it off. */
let mac = false;

const PAGE = (layout: Layout) => `<!doctype html>
<style>
  ${mac ? "* { overflow-anchor: none; }" : ""}
  body { margin: 0; font: 14px/20px sans-serif; }
  #log { height: 400px; overflow-y: auto; ${layout === "reverse" ? "display: flex; flex-direction: column-reverse;" : ""} }
  #log > .inner { padding: 8px; }
  .entry { margin: 0 0 8px; }
  .fold { overflow: hidden; }
</style>
<div id="log" tabindex="0"><div class="inner" id="inner"></div></div>
<script>
  const inner = document.getElementById("inner");
  for (let i = 0; i < 60; i++) {
    const p = document.createElement("p");
    p.className = "entry";
    p.id = "e" + i;
    p.textContent = "Entry " + i + " " + "words ".repeat(20 + (i % 7) * 6);
    inner.append(p);
  }
  const fold = document.createElement("div");
  fold.className = "fold";
  fold.id = "fold";
  fold.style.height = "120px";
  inner.insertBefore(fold, document.getElementById("e40"));
  const stream = document.createElement("p");
  stream.className = "entry";
  stream.id = "stream";
  stream.textContent = "streaming ";
  inner.append(stream);
</script>`;

/** Distance from the view's bottom to the content's end, px. */
const gap = (page: Page) =>
  page.evaluate(() => {
    const log = document.getElementById("log") as HTMLElement;
    const reverse = getComputedStyle(log).flexDirection === "column-reverse";
    return Math.round(reverse ? -log.scrollTop : log.scrollHeight - log.clientHeight - log.scrollTop);
  });

/** Puts the view `up` px above the end, as a person's wheel would. */
async function scrollUp(page: Page, up: number): Promise<void> {
  await page.hover("#log");
  // To the end first: the reverse box starts there, the column does not.
  await page.evaluate(() => {
    const log = document.getElementById("log") as HTMLElement;
    const reverse = getComputedStyle(log).flexDirection === "column-reverse";
    log.scrollTop = reverse ? 0 : log.scrollHeight;
  });
  await frames(page);
  await page.mouse.wheel(0, -up);
  await page.waitForFunction((up) => {
    const log = document.getElementById("log") as HTMLElement;
    const reverse = getComputedStyle(log).flexDirection === "column-reverse";
    const g = reverse ? -log.scrollTop : log.scrollHeight - log.clientHeight - log.scrollTop;
    return Math.abs(g - up) < 2;
  }, up);
}

const frames = (page: Page) =>
  page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));

/** Waits until the view stops moving (keys scroll smoothly). */
const settled = (page: Page) =>
  page.evaluate(
    () =>
      new Promise<void>((done) => {
        const log = document.getElementById("log") as HTMLElement;
        let last = Number.NaN;
        let still = 0;
        const look = () => {
          still = log.scrollTop === last ? still + 1 : 0;
          last = log.scrollTop;
          if (still >= 10) done();
          else requestAnimationFrame(look);
        };
        look();
      }),
  );

/** Where entry `id` is against the view's top, px. */
const top = (page: Page, id: string) =>
  page.evaluate((id) => {
    const log = document.getElementById("log") as HTMLElement;
    return Math.round(
      (document.getElementById(id) as HTMLElement).getBoundingClientRect().top - log.getBoundingClientRect().top,
    );
  }, id);

/** The entry at the view's middle, which the person reads. */
const reading = (page: Page) =>
  page.evaluate(() => {
    const log = document.getElementById("log") as HTMLElement;
    const r = log.getBoundingClientRect();
    const at = document.elementFromPoint(r.left + 20, r.top + r.height / 2);
    return at?.closest(".entry")?.id ?? "";
  });

type Move = { name: string; kind: "end" | "read"; run: (page: Page) => Promise<void> };

const MOVES: Move[] = [
  {
    name: "a line streams in at the end",
    kind: "end",
    run: async (page) => {
      for (let i = 0; i < 10; i++) {
        await page.evaluate(() => {
          (document.getElementById("stream") as HTMLElement).textContent += "more words ".repeat(12);
        });
        await frames(page);
      }
    },
  },
  {
    name: "a new entry is added at the end",
    kind: "end",
    run: (page) =>
      page.evaluate(() => {
        const p = document.createElement("p");
        p.className = "entry";
        p.textContent = "A new answer ".repeat(40);
        (document.getElementById("inner") as HTMLElement).append(p);
      }),
  },
  {
    name: "the streamed text is replaced by a shorter final answer",
    kind: "end",
    run: (page) =>
      page.evaluate(() => {
        (document.getElementById("stream") as HTMLElement).textContent = "Final answer, short.";
      }),
  },
  {
    name: "a block far above folds shut and opens again (reflow)",
    kind: "end",
    run: async (page) => {
      await page.evaluate(() => {
        (document.getElementById("fold") as HTMLElement).style.height = "0px";
      });
      await frames(page);
      await page.evaluate(() => {
        (document.getElementById("fold") as HTMLElement).style.height = "300px";
      });
    },
  },
  {
    name: "the last entry empties for a frame, then fills (step fold)",
    kind: "end",
    run: async (page) => {
      await page.evaluate(() => {
        (document.getElementById("e59") as HTMLElement).style.display = "none";
      });
      await frames(page);
      await page.evaluate(() => {
        (document.getElementById("e59") as HTMLElement).style.display = "";
      });
    },
  },
  {
    name: "text streams in at the end while the person reads above",
    kind: "read",
    run: async (page) => {
      for (let i = 0; i < 10; i++) {
        await page.evaluate(() => {
          (document.getElementById("stream") as HTMLElement).textContent += "more words ".repeat(12);
        });
        await frames(page);
      }
    },
  },
  {
    name: "a block above what the person reads grows",
    kind: "read",
    run: (page) =>
      page.evaluate(() => {
        (document.getElementById("e2") as HTMLElement).textContent += " grown".repeat(200);
      }),
  },
  {
    name: "a block below what the person reads grows",
    kind: "read",
    run: (page) =>
      page.evaluate(() => {
        (document.getElementById("e58") as HTMLElement).textContent += " grown".repeat(200);
      }),
  },
];

async function measure(browser: Browser, layout: Layout, move: Move): Promise<string> {
  const page = await browser.newPage({ viewport: { width: 800, height: 600 } });
  try {
    await page.setContent(PAGE(layout));
    if (move.kind === "end") {
      await page.evaluate(() => {
        const log = document.getElementById("log") as HTMLElement;
        if (getComputedStyle(log).flexDirection !== "column-reverse") log.scrollTop = log.scrollHeight;
      });
      await frames(page);
      await move.run(page);
      await frames(page);
      const g = await gap(page);
      return g === 0 ? "kept the end" : `LOST the end: ${g} px above it`;
    }
    await scrollUp(page, 900);
    const id = await reading(page);
    const before = await top(page, id);
    await move.run(page);
    await frames(page);
    const moved = (await top(page, id)) - before;
    return moved === 0 ? "held still" : `MOVED ${moved} px`;
  } finally {
    await page.close();
  }
}

/** What the engine offers: scroll anchoring, and where a fresh reverse box starts. */
async function facts(browser: Browser): Promise<string> {
  const page = await browser.newPage({ viewport: { width: 800, height: 600 } });
  await page.setContent(PAGE("reverse"));
  const out = await page.evaluate(() => {
    const log = document.getElementById("log") as HTMLElement;
    return {
      anchoring: getComputedStyle(log).overflowAnchor !== "none",
      startsAtEnd: log.scrollTop === 0 && log.scrollHeight > log.clientHeight,
      firstInTabOrder: (document.querySelector(".entry") as HTMLElement).id,
    };
  });
  // End and Home on the focused box: End must go to the end.
  await page.focus("#log");
  await page.keyboard.press("Home");
  await settled(page);
  const home = await gap(page);
  await page.keyboard.press("End");
  await settled(page);
  const end = await gap(page);
  const height = await page.evaluate(() => {
    const log = document.getElementById("log") as HTMLElement;
    return log.scrollHeight - log.clientHeight;
  });
  await page.close();
  return `scroll anchoring ${out.anchoring ? "yes" : "no"}; reverse box opens at its end: ${out.startsAtEnd}; Home goes ${home} of ${height} px above the end, End ${end} px`;
}

const named = process.argv.includes("--browser") ? process.argv[process.argv.indexOf("--browser") + 1] : null;
const engines = { chromium, webkit } as const;
const runs: [keyof typeof engines, boolean][] = [
  ["chromium", false],
  ["webkit", false],
  ["webkit", true],
];
for (const [name, asMac] of runs.filter(([name]) => !named || name === named)) {
  mac = asMac;
  const browser = await engines[name].launch();
  console.log(`\n${name}${asMac ? " without scroll anchoring, as Safari 26 ships" : ""}: ${await facts(browser)}`);
  for (const move of MOVES) {
    const column = await measure(browser, "column", move);
    const reverse = await measure(browser, "reverse", move);
    console.log(`  ${move.name}\n    column: ${column}\n    reverse: ${reverse}`);
  }
  await browser.close();
}
