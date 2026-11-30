import { expect, test } from "vitest";
import { activeCount, isIdle, isSettled, ongoingCount, succeeded, type TaskStatus } from "@/api";
import { taskCountsDefaults } from "@/test/fixtures";

const ALL: TaskStatus[] = ["queued", "running", "waiting", "blocked", "review", "completed", "failed", "cancelled"];

test("a CLI está fechada em tudo menos na fila e rodando", () => {
  expect(ALL.filter(isIdle)).toEqual(["waiting", "blocked", "review", "completed", "failed", "cancelled"]);
});

test("esperar subtarefas ou ter entrega retida não é trabalho acabado", () => {
  expect(ALL.filter(isSettled)).toEqual(["review", "completed", "failed", "cancelled"]);
  expect(ALL.filter(succeeded)).toEqual(["review", "completed"]);
});

test("as contagens ativas somam o que ainda não acabou", () => {
  expect(activeCount(undefined)).toBe(0);
  expect(activeCount({ ...taskCountsDefaults, queued: 1, running: 2, waiting: 3, blocked: 4, review: 5 })).toBe(10);
});

test("em execução é o que saiu da fila e não acabou", () => {
  expect(ongoingCount(undefined)).toBe(0);
  expect(ongoingCount({ ...taskCountsDefaults, queued: 1, running: 2, waiting: 3, blocked: 4, review: 5, failed: 6 })).toBe(9);
});
