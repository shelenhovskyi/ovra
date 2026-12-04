import { afterEach, expect, it } from "vitest";
import { focusWhenDrawn } from "./drawn";

afterEach(() => document.body.replaceChildren());

const button = (id: string): HTMLButtonElement => {
  const b = document.createElement("button");
  b.id = id;
  return b;
};
const settle = () => new Promise((done) => queueMicrotask(() => done(null)));

it("the holder keeps the focus until the thing is drawn, then the thing takes it", async () => {
  const holder = button("holder");
  document.body.append(holder);
  focusWhenDrawn(() => document.querySelector<HTMLElement>("#thing"), holder);
  expect(document.activeElement).toBe(holder);
  document.body.append(button("thing"));
  await settle();
  expect(document.activeElement?.id).toBe("thing");
});

it("leaves the focus where the person moved it meanwhile", async () => {
  const holder = button("holder");
  const elsewhere = button("elsewhere");
  document.body.append(holder, elsewhere);
  focusWhenDrawn(() => document.querySelector<HTMLElement>("#thing"), holder);
  elsewhere.focus();
  document.body.append(button("thing"));
  await settle();
  expect(document.activeElement).toBe(elsewhere);
});
