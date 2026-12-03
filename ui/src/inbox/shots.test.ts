import { describe, expect, it } from "vitest";
import { recordingsLabel, seconds, shotCaption, shotsLabel } from "./shots";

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

  it("names recordings by their length, or counts them", () => {
    const one = { id: 1, url: "http://localhost:5173/", title: "Shop", frames: 4, ms: 12_400 };
    expect(recordingsLabel([one])).toBe("Recording from the agent's browser, 12 s");
    expect(recordingsLabel([one, { ...one, id: 2 }])).toBe("2 recordings from the agent's browser");
    expect(seconds(0)).toBe("0 s");
    expect(seconds(200)).toBe("1 s");
  });
});
