import { QueryClient } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { keys } from "@/lib/daemon/cache";
import { createPartialBuffer } from "@/lib/daemon/realtime";

let frames: FrameRequestCallback[] = [];
const runFrame = () => {
  const queue = frames;
  frames = [];
  for (const cb of queue) cb(performance.now());
};

beforeEach(() => {
  frames = [];
  vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
    frames.push(cb);
    return frames.length;
  });
  vi.stubGlobal("cancelAnimationFrame", () => {
    frames = [];
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test("agrupa vários parciais no mesmo quadro e descarta seq atrasada", () => {
  const qc = new QueryClient();
  const buffer = createPartialBuffer(qc);
  const writes: string[] = [];
  const unsubscribe = qc.getQueryCache().subscribe((event) => {
    if (event.type === "updated" && event.query.queryKey[0] === "partial") {
      const data = event.query.state.data as { text: string } | null;
      if (data) writes.push(data.text);
    }
  });

  buffer.push({ task_id: "t1", seq: 2, thinking: false, text: "a" });
  buffer.push({ task_id: "t1", seq: 3, thinking: false, text: "ab" });
  buffer.push({ task_id: "t1", seq: 2, thinking: false, text: "atrasado" });

  expect(qc.getQueryData(keys.partial("t1"))).toBeUndefined();
  expect(frames).toHaveLength(1);

  runFrame();
  unsubscribe();

  expect(writes).toEqual(["ab"]);
  expect(qc.getQueryData(keys.partial("t1"))).toEqual({ task_id: "t1", seq: 3, thinking: false, text: "ab" });
});

test("clear remove parcial pendente antes do quadro para não ressuscitar após o evento gravado", () => {
  const qc = new QueryClient();
  const buffer = createPartialBuffer(qc);

  buffer.push({ task_id: "t1", seq: 4, thinking: false, text: "parcial" });
  buffer.clear("t1", 5);
  runFrame();

  expect(qc.getQueryData(keys.partial("t1"))).toBeUndefined();
});

test("depois de um quadro caro, a leva seguinte espera na medida do custo, e leva o texto mais novo de todas", () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "performance"] });
  const qc = new QueryClient();
  const buffer = createPartialBuffer(qc);

  buffer.push({ task_id: "t1", seq: 1, thinking: false, text: "a" });
  runFrame();
  vi.advanceTimersByTime(67); // desenhar a leva levou 67 ms: 50 além do quadro
  runFrame();
  vi.advanceTimersByTime(1);

  buffer.push({ task_id: "t1", seq: 1, thinking: false, text: "ab" });
  buffer.push({ task_id: "t2", seq: 1, thinking: false, text: "x" });
  buffer.push({ task_id: "t1", seq: 1, thinking: false, text: "abc" });
  vi.advanceTimersByTime(90);
  expect(frames).toHaveLength(0);
  vi.advanceTimersByTime(20);
  expect(frames).toHaveLength(1);
  runFrame();
  expect(qc.getQueryData(keys.partial("t1"))).toMatchObject({ text: "abc" });
  expect(qc.getQueryData(keys.partial("t2"))).toMatchObject({ text: "x" });
});

test("cancel descarta parciais pendentes no desmontar", () => {
  const qc = new QueryClient();
  const buffer = createPartialBuffer(qc);

  buffer.push({ task_id: "t1", seq: 1, thinking: false, text: "oi" });
  buffer.cancel();
  runFrame();

  expect(qc.getQueryData(keys.partial("t1"))).toBeUndefined();
});
