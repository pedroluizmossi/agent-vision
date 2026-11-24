import { afterEach, expect, test } from "vitest";
import { dndUntil, nextMorning, setDnd } from "@/lib/dnd";

afterEach(() => localStorage.clear());

test("não perturbe vale até o horário guardado", () => {
  const now = Date.now();
  expect(dndUntil(now)).toBeNull();
  setDnd(now + 60_000);
  expect(dndUntil(now)).toBe(now + 60_000);
  expect(dndUntil(now + 120_000)).toBeNull();
  setDnd(null);
  expect(dndUntil(now)).toBeNull();
});

test("amanhã cedo é o próximo 8h local", () => {
  const evening = new Date(2026, 10, 24, 22, 0).getTime();
  expect(new Date(nextMorning(evening)).getDate()).toBe(25);
  const dawn = new Date(2026, 10, 24, 6, 0).getTime();
  expect(nextMorning(dawn)).toBe(new Date(2026, 10, 24, 8, 0).getTime());
});
