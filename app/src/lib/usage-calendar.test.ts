import { expect, test } from "vitest";
import { calendarWeeks } from "@/lib/usage-calendar";

test("o calendário começa na segunda e gradua os dias pelo maior", () => {
  // 2026-11-25 é quarta-feira.
  const days = ["2026-11-25", "2026-11-26", "2026-11-27", "2026-11-28", "2026-11-29", "2026-11-30", "2026-12-01"]
    .map((day, i) => ({ day, total: [0, 1, 2, 4, 0, 3, 8][i] }));
  const weeks = calendarWeeks(days);
  expect(weeks).toHaveLength(2);
  expect(weeks[0].slice(0, 2)).toEqual([null, null]);
  expect(weeks[0][2]).toEqual({ day: "2026-11-25", total: 0, level: 0 });
  expect(weeks[0][3]?.level).toBe(1);
  expect(weeks[0][5]?.level).toBe(2);
  expect(weeks[1][0]).toEqual({ day: "2026-11-30", total: 3, level: 2 });
  expect(weeks[1][1]?.level).toBe(4);
  expect(weeks[1]).toHaveLength(7);
  expect(weeks[1][6]).toBeNull();
});
