import { QueryClient } from "@tanstack/react-query";
import { expect, test } from "vitest";
import type { Job } from "@/api";
import { JOBS_KEY, upsertJob, waitForJob } from "@/lib/jobs";

const job = (patch: Partial<Job>): Job => ({
  id: "j1", kind: "sessions.scan", target: "", status: "running", started_at: "2026-11-29T10:00:00Z",
  cancellable: false, cancel_requested: false, ...patch,
});

test("upsert mantém a lista do mais novo para o mais antigo e não volta um job terminado para rodando", () => {
  const qc = new QueryClient();
  upsertJob(qc, job({ id: "a", started_at: "2026-11-29T10:00:00Z" }));
  upsertJob(qc, job({ id: "b", started_at: "2026-11-29T11:00:00Z" }));
  expect(qc.getQueryData<Job[]>(JOBS_KEY)!.map((j) => j.id)).toEqual(["b", "a"]);
  upsertJob(qc, job({ id: "a", status: "done" }));
  // A resposta da rota chegou depois do fim pelo WebSocket.
  upsertJob(qc, job({ id: "a" }));
  expect(qc.getQueryData<Job[]>(JOBS_KEY)!.find((j) => j.id === "a")!.status).toBe("done");
});

test("esperar um job resolve no fim e rejeita com o motivo da falha", async () => {
  const qc = new QueryClient();
  upsertJob(qc, job({ id: "ok" }));
  const ok = waitForJob(qc, "ok");
  upsertJob(qc, job({ id: "ok", status: "done", result: { files: 2 } }));
  expect((await ok).result).toEqual({ files: 2 });

  upsertJob(qc, job({ id: "ruim" }));
  const bad = waitForJob(qc, "ruim");
  upsertJob(qc, job({ id: "ruim", status: "failed", error: "sem chave" }));
  await expect(bad).rejects.toThrow("sem chave");
});
