import { describe, expect, it } from "vitest";
import { plainError } from "./plain-error";

describe("plainError", () => {
  it("says passing service failures in plain words", () => {
    expect(plainError("API Error: 529 Overloaded")).toBe("Claude's servers are busy right now.");
    expect(plainError("API Error: 503 Service Unavailable")).toBe("Claude's service had an error.");
    expect(plainError("Request timed out")).toBe("The connection to Claude timed out.");
    expect(plainError("Connection error.")).toBe("The connection to Claude dropped.");
  });

  it("keeps other errors' own words without the API prefix or JSON", () => {
    expect(
      plainError(
        'API Error: 400 {"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long"}}',
      ),
    ).toBe("Prompt is too long.");
    expect(plainError("claude exited with code 2")).toBe("Claude exited with code 2.");
    expect(plainError("")).toBe("Something went wrong.");
  });
});
