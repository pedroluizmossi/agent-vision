import i18next from "i18next";
import type { Job, PullReport } from "@/api";

// Os jobs do clone de projetos (ADR 0047): o que o daemon devolve em `result`.

const record = (value: unknown) => value && typeof value === "object" ? value as Record<string, unknown> : undefined;

/** O projeto que um job `projects.clone` cadastrou. */
export function clonedProjectId(job: Job): string | undefined {
  const id = record(job.result)?.project_id;
  return typeof id === "string" ? id : undefined;
}

/** O que a busca no remoto fez, numa frase; `undefined` para outros jobs ou sem resultado. */
export function pullDetail(job: Pick<Job, "kind" | "status" | "result">): string | undefined {
  if (job.kind !== "projects.fetch" || job.status !== "done" || !record(job.result)) return undefined;
  const report = job.result as PullReport;
  const branch = report.branch ?? "HEAD";
  if (report.kept) return i18next.t(`projects.fetch.kept.${report.kept}`, { branch, count: report.behind });
  return i18next.t(report.updated ? "projects.fetch.updated" : "projects.fetch.upToDate", { branch });
}
