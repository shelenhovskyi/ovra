import { describe, expect, it } from "vitest";
import type { Transport } from "../lib/transport";
import { errorText, reportWindowErrors } from "./window-errors";

describe("reportWindowErrors", () => {
  it("sends the first twenty uncaught errors with their stacks, then stops", () => {
    const sent: string[] = [];
    const transport = {
      call: async (request: { params: { text: string } }) => {
        sent.push(request.params.text);
        return { type: "ok" };
      },
    } as unknown as Pick<Transport, "call">;
    const target = new EventTarget() as Window;
    const stop = reportWindowErrors(transport, target);
    const error = new TypeError("x is null");
    for (let i = 0; i < 25; i++) target.dispatchEvent(Object.assign(new Event("error"), { error }));
    target.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason: "late" }));
    stop();
    expect(sent).toHaveLength(20);
    expect(sent[0]).toContain("x is null");
  });

  it("says what a rejection without an error was", () => {
    expect(errorText(undefined, "fallback")).toBe("fallback");
    expect(errorText("plain words", "fallback")).toBe("plain words");
  });
});
