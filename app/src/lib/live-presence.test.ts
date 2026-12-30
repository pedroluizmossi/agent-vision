import { expect, test } from "vitest";
import { ARRIVE_MS, LEAVE_MS, mergeShown, settleShown } from "@/lib/live-presence";

const items = (...keys: string[]) => keys.map((key) => ({ key }));
const phases = (shown: ReturnType<typeof mergeShown>) => shown.map((entry) => `${entry.item.key} ${entry.phase}`);

test("quem chega se anuncia, e quem sai fica no lugar até ir embora", () => {
  const start = mergeShown([], items("a", "b", "c"), 0, true);
  expect(phases(start)).toEqual(["a here", "b here", "c here"]);
  const changed = mergeShown(start, items("a", "c", "d"), 1000);
  expect(phases(changed)).toEqual(["a here", "b leaving", "c here", "d arriving"]);
  expect(phases(settleShown(changed, 1000 + ARRIVE_MS))).toEqual(["a here", "b leaving", "c here", "d here"]);
  expect(phases(settleShown(changed, 1000 + LEAVE_MS))).toEqual(["a here", "c here", "d here"]);
  expect(settleShown(changed, 1001)).toBe(changed);
});

test("quem volta antes de ir embora fica, e uma troca grande não vira desfile", () => {
  const leaving = mergeShown(mergeShown([], items("a", "b"), 0, true), items("a"), 100);
  expect(phases(mergeShown(leaving, items("a", "b"), 200))).toEqual(["a here", "b here"]);
  expect(phases(mergeShown(leaving, items("x", "y", "z", "w"), 200))).toEqual(["x here", "y here", "z here", "w here"]);
});
