import { act, render } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Task } from "@/api";
import { TaskDuration, TreeDuration } from "@/components/LiveTime";
import { duration } from "@/lib/format";
import { taskDefaults } from "./test/fixtures";

const START = "2026-12-01T10:00:00Z";
const make = (patch: Partial<Task>) => ({ ...taskDefaults, id: "t", started_at: START, finished_at: null, ...patch }) as Task;
const advance = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(START));
});
afterEach(() => vi.useRealTimers());

test("a duração anda sozinha, sem redesenhar quem a mostra", () => {
  const task = make({ status: "running" });
  let renders = 0;
  function Host() {
    renders++;
    return <p><TaskDuration task={task} /></p>;
  }
  const { container } = render(<Host />);
  const initial = renders;
  advance(5000);
  expect(container.textContent).toBe(duration(task, Date.parse(START) + 5000));
  expect(renders).toBe(initial);
});

test("tarefa acabada mostra a duração final", () => {
  const task = make({ status: "completed", finished_at: "2026-12-01T10:00:07Z" });
  const { container } = render(<TaskDuration task={task} />);
  const shown = container.textContent;
  advance(60_000);
  expect(container.textContent).toBe(shown);
});

test("o tempo da árvore corre enquanto uma subtarefa roda", () => {
  const done = make({ status: "completed", finished_at: "2026-12-01T10:00:07Z" });
  const { container, rerender } = render(<TreeDuration tasks={[done, make({ id: "s", status: "running" })]} />);
  advance(20_000);
  const running = container.textContent;
  advance(3000);
  expect(container.textContent).not.toBe(running);
  rerender(<TreeDuration tasks={[done]} />);
  const settled = container.textContent;
  advance(60_000);
  expect(container.textContent).toBe(settled);
});

test("retomada, a tarefa volta a andar de segundo em segundo", () => {
  const { container, rerender } = render(<TaskDuration task={make({ status: "completed", finished_at: START })} />);
  const task = make({ status: "running" });
  rerender(<TaskDuration task={task} />);
  advance(2000);
  expect(container.textContent).toBe(duration(task, Date.parse(START) + 2000));
});
