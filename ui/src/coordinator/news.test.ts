import { expect, it } from "vitest";
import type { CoordinatorEntry } from "../lib/protocol";
import cases from "../lib/protocol/coordinator-news.json";
import { isNews } from "./news";

it("counts as news exactly the lines the core counts (Said::is_news), for every kind", () => {
  for (const [n, { said, news }] of cases.cases.entries()) {
    const entry = { id: n + 1, at_ms: 0, ...said } as CoordinatorEntry;
    expect(isNews(entry), JSON.stringify(said)).toBe(news);
  }
});
