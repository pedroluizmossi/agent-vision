import { expect, test } from "vitest";
import { stalledFor } from "@/lib/stall";

test("tarefa rodando sem evento além do limite conta como parada", () => {
  const now = Date.parse("2026-11-24T12:00:00Z");
  const activity = [{ id: "a", last_event_at: "2026-11-24T11:45:00Z" }, { id: "b", last_event_at: "2026-11-24T11:58:00Z" }];
  expect(stalledFor({ id: "a", status: "running" }, activity, 10, now)).toBe(15);
  expect(stalledFor({ id: "b", status: "running" }, activity, 10, now)).toBeNull();
  expect(stalledFor({ id: "a", status: "completed" }, activity, 10, now)).toBeNull();
  expect(stalledFor({ id: "a", status: "running" }, activity, 0, now)).toBeNull();
  expect(stalledFor({ id: "c", status: "running" }, activity, 10, now)).toBeNull();
});

test("esperando o usuário aprovar uma ferramenta não conta como parada", () => {
  const now = Date.parse("2026-11-24T12:00:00Z");
  const activity = [{ id: "a", last_event_at: "2026-11-24T11:45:00Z" }];
  expect(stalledFor({ id: "a", status: "running", waiting: "permission" }, activity, 10, now)).toBeNull();
  expect(stalledFor({ id: "a", status: "running", waiting: "background" }, activity, 10, now)).toBe(15);
});
