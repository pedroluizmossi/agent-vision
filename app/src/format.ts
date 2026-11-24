import type { Task } from "./api";

export function duration(task: Task, now: number): string {
  if (!task.started_at) return "—";
  const start = Date.parse(task.started_at);
  const end = task.finished_at ? Date.parse(task.finished_at) : now;
  const s = Math.max(0, Math.floor((end - start) / 1000));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
  return `${Math.floor(s / 3600)}h ${String(Math.floor((s % 3600) / 60)).padStart(2, "0")}m`;
}

export function timeOfDay(iso: string): string {
  return new Date(iso).toLocaleTimeString("pt-BR", { hour12: false });
}

export function relative(iso: string, now: number): string {
  const s = Math.floor((now - Date.parse(iso)) / 1000);
  if (s < 60) return "agora";
  if (s < 3600) return `há ${Math.floor(s / 60)} min`;
  if (s < 86400) return `há ${Math.floor(s / 3600)} h`;
  return new Date(iso).toLocaleDateString("pt-BR");
}

export function basename(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? path;
}

export const shortId = (id: string) => id.slice(0, 8);

export function cost(usd: number | null): string | null {
  return usd == null ? null : `US$ ${usd.toFixed(usd < 1 ? 4 : 2)}`;
}

/** Resumo de uma chamada de ferramenta: o campo mais informativo do input. */
export function toolSummary(input: unknown): string {
  if (input == null) return "";
  if (typeof input === "object" && !Array.isArray(input)) {
    const obj = input as Record<string, unknown>;
    for (const key of ["command", "file_path", "path", "pattern", "url", "query", "description"]) {
      if (typeof obj[key] === "string") return obj[key] as string;
    }
  }
  return JSON.stringify(input);
}
