import { expect, test } from "bun:test";
import { fileFits, planFits } from "./fit";

test("a model at or under the plan loads", () => {
  expect(planFits(2, 2)).toBe(true);
  expect(planFits(1, 2)).toBe(true);
  expect(planFits(4, 2)).toBe(false);
  expect(planFits(4, null)).toBe(true);
});

test("a file past three quarters of RAM is only marked", () => {
  expect(fileFits(10 * 1_073_741_824, 15.5)).toBe(true);
  expect(fileFits(20.5 * 1_073_741_824, 15.5)).toBe(false);
  expect(fileFits(20.5 * 1_073_741_824, null)).toBe(true);
});
