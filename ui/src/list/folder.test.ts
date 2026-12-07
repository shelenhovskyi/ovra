import { expect, it } from "vitest";
import { folderOf } from "./folder";

it("names the folder a project sits in, on any OS", () => {
  expect(folderOf("/Users/h/Projects/ai_flow/aidd-desk")).toBe("ai_flow");
  expect(folderOf("/Users/h/Projects/ai_flow/aidd-desk/")).toBe("ai_flow");
  expect(folderOf("C:\\Users\\h\\code\\ios")).toBe("code");
  expect(folderOf("/ios")).toBe("/");
  expect(folderOf("/")).toBe("/");
});
