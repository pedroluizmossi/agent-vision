import type { EventKind } from "@/api";
import { toolSummary } from "@/lib/format";

export type StepKind = "user" | "tool" | "message" | "thinking" | "result" | "error";

export interface TimelineStep {
  id: string;
  kind: StepKind;
  seq: number;
  /** Milissegundos desde o início da tarefa. */
  start: number;
  duration: number;
  /** Passo ainda sem fim, numa tarefa em execução. */
  running: boolean;
  isError: boolean;
  /** Nome da ferramenta (`tool`). */
  name: string | null;
  /** Entrada da ferramenta, texto da mensagem ou do erro, numa linha. */
  summary: string;
  costUsd: number | null;
  durationMs: number | null;
}

export interface ToolUsage {
  name: string;
  calls: number;
  total: number;
}

export interface TimelineSummary {
  total: number;
  toolCalls: number;
  /** Ferramentas mais chamadas, até `top`. */
  tools: ToolUsage[];
  slowest: TimelineStep | null;
}

type TimelineEvent = EventKind & { seq: number; ts: string };

export interface TimelineOptions {
  /** Início da tarefa (ms desde a época); sem ele vale o primeiro evento. */
  origin?: number | null;
  /** Tarefa em execução: passos sem fim crescem até `now`. */
  running: boolean;
  now: number;
  /** Instrução inicial, para tarefas sem `user_message` gravado. */
  prompt?: string;
}

const time = (ts: string) => {
  const ms = Date.parse(ts);
  return Number.isFinite(ms) ? ms : null;
};

const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

export interface Timeline {
  steps: TimelineStep[];
  /** Do início ao último evento, ou até agora se a tarefa roda. */
  total: number;
}

export function buildTimeline(events: readonly TimelineEvent[], options: TimelineOptions): Timeline {
  const ordered = events
    .map((event) => ({ event, at: time(event.ts) }))
    .filter((entry): entry is { event: TimelineEvent; at: number } => entry.at != null)
    .sort((a, b) => a.event.seq - b.event.seq);
  const first = ordered[0]?.at;
  const origin = options.origin ?? first ?? options.now;
  const last = ordered.reduce((max, { at }) => Math.max(max, at), origin);
  // Tarefa encerrada termina no último evento; em execução, agora.
  const finish = options.running ? Math.max(options.now, last) : last;

  const steps: TimelineStep[] = [];
  const step = (
    kind: StepKind,
    seq: number,
    at: number,
    end: number | null,
    extra: Partial<TimelineStep> = {},
  ): void => {
    const running = end == null && options.running;
    const stop = end ?? finish;
    steps.push({
      id: `s-${seq}`,
      kind,
      seq,
      start: at - origin,
      duration: Math.max(0, stop - at),
      running,
      isError: false,
      name: null,
      summary: "",
      costUsd: null,
      durationMs: null,
      ...extra,
    });
  };

  if (options.prompt && !ordered.some(({ event }) => event.type === "user_message")) {
    step("user", 0, origin, first ?? null, { summary: oneLine(options.prompt) });
  }

  const matched = new Set<number>();
  ordered.forEach(({ event, at }, index) => {
    const next = ordered[index + 1]?.at ?? null;
    switch (event.type) {
      case "user_message":
        return step("user", event.seq, at, next, { summary: oneLine(event.text) });
      case "message":
        return step("message", event.seq, at, next, { summary: oneLine(event.text) });
      case "thinking":
        return step("thinking", event.seq, at, next, { summary: oneLine(event.text) });
      case "error":
        return step("error", event.seq, at, at, { summary: oneLine(event.message), isError: true });
      case "result":
        return step("result", event.seq, at, at, {
          summary: oneLine(event.text ?? ""),
          isError: event.is_error,
          costUsd: event.cost_usd,
          durationMs: event.duration_ms,
        });
      case "tool_call": {
        // Com id, o fim é o resultado de mesmo id; sem id, o primeiro resultado sem id ainda livre.
        const resultIndex = ordered.findIndex(
          (other, i) =>
            i > index &&
            !matched.has(i) &&
            other.event.type === "tool_result" &&
            other.event.id === event.id,
        );
        const result = resultIndex >= 0 ? ordered[resultIndex] : null;
        if (result) matched.add(resultIndex);
        const isError = result?.event.type === "tool_result" && result.event.is_error;
        const end = result?.at ?? (event.id == null || !options.running ? next : null);
        return step("tool", event.seq, at, end, {
          name: event.name,
          summary: oneLine(toolSummary(event.input)),
          isError,
        });
      }
      default:
        return;
    }
  });
  return { steps, total: Math.max(0, finish - origin) };
}

export function summarizeTimeline(
  steps: readonly TimelineStep[],
  options: { total: number; top?: number },
): TimelineSummary {
  const usage = new Map<string, ToolUsage>();
  let slowest: TimelineStep | null = null;
  let toolCalls = 0;
  for (const step of steps) {
    if (step.kind !== "tool" || step.name == null) continue;
    toolCalls += 1;
    const entry = usage.get(step.name) ?? { name: step.name, calls: 0, total: 0 };
    entry.calls += 1;
    entry.total += step.duration;
    usage.set(step.name, entry);
    if (!slowest || step.duration > slowest.duration) slowest = step;
  }
  const tools = [...usage.values()]
    .sort((a, b) => b.calls - a.calls || b.total - a.total || a.name.localeCompare(b.name))
    .slice(0, options.top ?? 5);
  return { total: options.total, toolCalls, tools, slowest };
}
