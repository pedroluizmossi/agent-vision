import { QueryClient } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { api, type Job } from "@/api";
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

test("o job que o daemon perdeu ao reiniciar rejeita, e o que só faltou numa leitura antiga continua", async () => {
  const qc = new QueryClient();
  const jobs = vi.spyOn(api, "jobs").mockResolvedValue([job({ id: "vivo" })]);
  upsertJob(qc, job({ id: "vivo" }));
  const alive = waitForJob(qc, "vivo");
  qc.setQueryData<Job[]>(JOBS_KEY, []);
  await vi.waitFor(() => expect(qc.getQueryData<Job[]>(JOBS_KEY)).toHaveLength(1));
  upsertJob(qc, job({ id: "vivo", status: "done" }));
  expect((await alive).status).toBe("done");

  jobs.mockResolvedValue([]);
  upsertJob(qc, job({ id: "perdido" }));
  const lost = waitForJob(qc, "perdido");
  qc.setQueryData<Job[]>(JOBS_KEY, []);
  await expect(lost).rejects.toThrow("The daemon restarted");
});
