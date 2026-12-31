// @vitest-environment jsdom
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { AWAY_MS, watchPresence } from "@/lib/presence";

let visibility: DocumentVisibilityState;
beforeEach(() => {
  vi.useFakeTimers();
  visibility = "visible";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const show = (state: DocumentVisibilityState) => {
  visibility = state;
  document.dispatchEvent(new Event("visibilitychange"));
};

test("a janela escondida ou esquecida deixa de contar, e usar de novo volta a contar na hora", () => {
  const told: boolean[] = [];
  const presence = watchPresence((looking) => told.push(looking));
  expect(presence.looking()).toBe(true);
  show("hidden");
  // Escondida, um evento perdido não a traz de volta.
  window.dispatchEvent(new Event("pointermove"));
  show("visible");
  expect(told).toEqual([false, true]);

  // Em uso, ela conta; parada, deixa de contar depois do prazo.
  vi.advanceTimersByTime(AWAY_MS - 60_000);
  window.dispatchEvent(new Event("keydown"));
  vi.advanceTimersByTime(AWAY_MS - 60_000);
  expect(told).toHaveLength(2);
  vi.advanceTimersByTime(120_000);
  expect(told).toEqual([false, true, false]);
  window.dispatchEvent(new Event("pointermove"));
  expect(told).toEqual([false, true, false, true]);

  presence.stop();
  show("hidden");
  vi.advanceTimersByTime(AWAY_MS * 2);
  expect(told).toHaveLength(4);
});
