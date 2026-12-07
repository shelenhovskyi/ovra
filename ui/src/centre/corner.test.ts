import { expect, it } from "vitest";
import { cornerButton } from "./corner";

it("opens the side on the changes once there are some, else on the activity, and says when the side is open", () => {
  const closed = { open: false, tab: "changes", scope: "task", width: "side" } as const;
  expect(cornerButton(30, closed)).toEqual({ label: "Changes", count: 30, tab: "changes", open: false });
  expect(cornerButton(30, { ...closed, open: true })).toMatchObject({ open: true });
  expect(cornerButton(0, { ...closed, open: true })).toEqual({
    label: "Activity",
    count: null,
    tab: "activity",
    open: true,
  });
  // On another tab too: the rail is beside it then.
  expect(cornerButton(30, { ...closed, open: true, tab: "preview" })).toMatchObject({ open: true });
});
