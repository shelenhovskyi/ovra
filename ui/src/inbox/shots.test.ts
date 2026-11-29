import { describe, expect, it } from "vitest";
import { shotCaption, shotsLabel } from "./shots";

describe("agent screenshots", () => {
  it("counts them in one quiet line", () => {
    expect(shotsLabel(1)).toBe("1 screenshot from the agent's browser");
    expect(shotsLabel(3)).toBe("3 screenshots from the agent's browser");
  });

  it("names a page by its title, else its address", () => {
    expect(shotCaption({ id: 1, url: "http://localhost:5173/a", title: " Shop " })).toBe("Shop");
    expect(shotCaption({ id: 1, url: "http://localhost:5173/a", title: "" })).toBe("localhost:5173/a");
    expect(shotCaption({ id: 1, url: "", title: "" })).toBe("Untitled page");
  });
});
