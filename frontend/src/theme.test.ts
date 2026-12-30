import { expect, test } from "vitest";
import { coverRadius } from "./theme";

test("coverRadius reaches the farthest corner of the area", () => {
  expect(coverRadius(0, 0, 30, 40)).toBe(50);
  expect(coverRadius(30, 40, 30, 40)).toBe(50);
});
