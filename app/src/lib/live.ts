import type { TaskEvent } from "@/api";
import { toolSummary } from "@/lib/format";

export type LiveLine = { seq: number; kind: "user" | "agent" | "tool" | "error" | "result" | "thinking"; text: string };

/** Linhas curtas para o mural: o que a tarefa disse e fez por último, sem saídas longas. */
export function liveLines(events: TaskEvent[], limit = 24): LiveLine[] {
  const lines: LiveLine[] = [];
  for (const e of events) {
    const clip = (text: string) => text.replace(/\s+/g, " ").trim().slice(0, 400);
    if (e.type === "user_message") lines.push({ seq: e.seq, kind: "user", text: clip(e.text) });
    else if (e.type === "message") lines.push({ seq: e.seq, kind: "agent", text: clip(e.text) });
    else if (e.type === "thinking") lines.push({ seq: e.seq, kind: "thinking", text: clip(e.text) });
    else if (e.type === "tool_call") lines.push({ seq: e.seq, kind: "tool", text: clip(`${e.name} ${toolSummary(e.input)}`) });
    else if (e.type === "tool_result" && e.is_error) lines.push({ seq: e.seq, kind: "error", text: clip(e.output) });
    else if (e.type === "error") lines.push({ seq: e.seq, kind: "error", text: clip(e.message) });
    else if (e.type === "result" && e.text) lines.push({ seq: e.seq, kind: "result", text: clip(e.text) });
  }
  return lines.filter((l) => l.text).slice(-limit);
}

/** Minutos inteiros desde `iso` (0 para datas futuras ou inválidas). */
export function minutesSince(iso: string, now: number): number {
  const at = Date.parse(iso);
  return Number.isFinite(at) ? Math.max(0, Math.floor((now - at) / 60_000)) : 0;
}

/**
 * Keys estáveis para linhas do mural: o `seq` do evento, ou horário, tipo e texto (linhas das sessões locais,
 * que vêm sem `seq`). Uma linha nova ganha key nova e entra com a animação; as que ficam não animam de novo.
 */
export function lineKeys(lines: ReadonlyArray<{ kind: string; text: string; seq?: number | null; at?: string | null }>): string[] {
  const seen = new Map<string, number>();
  return lines.map((line) => {
    const base = line.seq != null ? `s${line.seq}` : `${line.at ?? ""}|${line.kind}|${line.text}`;
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return n ? `${base}#${n}` : base;
  });
}

type ActivityLine = { kind: string; text: string; seq?: number | null; at?: string | null };

/** Um item do cartão do mural: uma fala, ou um bloco de chamadas de ferramenta seguidas. */
export type ActivityItem<L extends ActivityLine> =
  | { key: string; kind: "tools"; tools: { key: string; name: string; detail: string; line: L }[] }
  | { key: string; kind: "line"; line: L };

/**
 * Agrupa as chamadas de ferramenta seguidas num bloco só, para a fala do agent não se misturar com elas.
 * O nome da ferramenta é a primeira palavra da linha; o resto é o resumo.
 */
export function activityItems<L extends ActivityLine>(lines: ReadonlyArray<L>): ActivityItem<L>[] {
  const keys = lineKeys(lines);
  const items: ActivityItem<L>[] = [];
  lines.forEach((line, i) => {
    const key = keys[i]!;
    if (line.kind !== "tool") {
      items.push({ key, kind: "line", line });
      return;
    }
    const space = line.text.indexOf(" ");
    const tool = {
      key,
      name: space < 0 ? line.text : line.text.slice(0, space),
      detail: space < 0 ? "" : line.text.slice(space + 1),
      line,
    };
    const last = items.at(-1);
    if (last?.kind === "tools") last.tools.push(tool);
    else items.push({ key: `tools:${key}`, kind: "tools", tools: [tool] });
  });
  return items;
}

/**
 * Ordem fixa do mural: quem começou antes vem antes, e o empate (ou quem não tem início conhecido, que vai
 * para o fim) se resolve pelo id. Nunca pela última atividade, senão os cartões trocam de lugar a cada linha
 * de log de qualquer agent.
 */
export function byStart<T extends { id: string; started_at: string | null }>(a: T, b: T): number {
  if (a.started_at !== b.started_at) {
    if (a.started_at === null) return 1;
    if (b.started_at === null) return -1;
    return Date.parse(a.started_at) - Date.parse(b.started_at);
  }
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}
