// Os passos da linha do tempo de uma tarefa, montados dos eventos do log. Fica de fora só o que é ruído (`stderr`,
// `raw`), o que a conversa já mostra (`plan`), o contexto de cada turno (`context`) e o que não vai para o log.
import { panelsAsText } from "./agent-panel-text";
import type { CancelledBy, EventKind, SettingChange, TaskStatus } from "@/api";
import { requestSummary } from "@/lib/command-results";
import { toolSummary } from "@/lib/format";
import { QUESTION_TOOL, questionsOf } from "@/lib/questions";
import { turnNoteText } from "@/lib/turn-notes";
import { LEADING_CD } from "@/lib/work-steps";

export type StepKind =
  | "user" | "tool" | "message" | "thinking" | "result" | "error"
  | "model" | "question" | "permission" | "delivery" | "watched" | "panelFix" | "cliTurn" | "rewound"
  | "terminalOpen" | "terminalClosed" | "notice" | "background" | "cancelled" | "failed"
  | "retry" | "compacted" | "interrupted" | "settings" | "merged" | "discarded";

export interface TimelineStep {
  id: string;
  kind: StepKind;
  seq: number;
  /** Milissegundos desde o início da tarefa. */
  start: number;
  duration: number;
  /** Passo ainda sem fim, numa tarefa em execução. */
  running: boolean;
  /** Chamada que ainda espera a anterior acabar: a CLI não começou a executá-la. */
  queued?: boolean;
  isError: boolean;
  /** Nome da ferramenta (`tool`). */
  name: string | null;
  /** Entrada da ferramenta, texto da mensagem ou do erro, numa linha. */
  summary: string;
  costUsd: number | null;
  durationMs: number | null;
  /** A troca de modelo (`model`), com os ids da CLI. */
  models?: { from: string; to: string };
  /** Quantas subtarefas foram entregues (`delivery`) ou arquivos voltaram (`rewound`). */
  count?: number;
  /** Quem pediu o cancelamento (`cancelled`). */
  cancelledBy?: CancelledBy;
  /** O esforço e a autonomia que mudaram (`settings`). */
  changes?: SettingChange[];
  /** Os tokens da conversa antes e depois da compactação (`compacted`). */
  tokens?: { before?: number; after?: number };
  /** O número do pull request mesclado que encerrou a worktree (`merged`). */
  mergedPull?: number;
  /** O número da nova tentativa e o máximo (`retry`). */
  attempt?: { number: number; max?: number };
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
  /**
   * Início do último turno (ms desde a época; o daemon regrava `started_at` a cada um). Só vale quando é anterior ao
   * primeiro evento: senão os turnos de antes ficariam com tempo negativo.
   */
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

/** O turno acabou: nada que ele abriu continua rodando. */
const SETTLED: ReadonlySet<TaskStatus> = new Set(["review", "completed", "failed", "cancelled"]);

/**
 * Ferramentas que respondem na hora. Quando uma delas demora ao lado de outra chamada, o tempo foi espera: o Claude Code
 * recebe várias chamadas numa mensagem e só executa a seguinte quando a anterior acaba. O log não diz quando a execução
 * começou, e nas outras ferramentas (`Bash`) a demora pode ser delas mesmo.
 */
const INSTANT: ReadonlySet<string> = new Set(["mcp__agent_vision__update_plan", "Read", "Edit", "Write"]);

export interface Timeline {
  steps: TimelineStep[];
  /** O instante (ms desde a época) de que os passos contam. */
  origin: number;
  /** Do início ao último evento, ou até agora se a tarefa roda. */
  total: number;
}

export function buildTimeline(events: readonly TimelineEvent[], options: TimelineOptions): Timeline {
  const ordered = events
    .map((event) => ({ event, at: time(event.ts) }))
    .filter((entry): entry is { event: TimelineEvent; at: number } => entry.at != null)
    .sort((a, b) => a.event.seq - b.event.seq);
  const first = ordered[0]?.at;
  const origin = Math.min(options.origin ?? Infinity, first ?? options.origin ?? options.now);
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

  /** O índice do primeiro evento depois de `index` que passa em `test` (-1 se não há), sem reler os de antes. */
  const nextIndex = (index: number, test: (event: TimelineEvent, i: number) => boolean) => {
    for (let i = index + 1; i < ordered.length; i++) if (test(ordered[i]!.event, i)) return i;
    return -1;
  };
  /** Quando acontece esse evento. */
  const after = (index: number, test: (event: TimelineEvent) => boolean) => ordered[nextIndex(index, test)]?.at ?? null;
  const settles = (event: TimelineEvent) => event.type === "status" && SETTLED.has(event.status);

  const matched = new Set<number>();
  /** Chamadas sem resultado até aqui, com quem as fez e o índice do resultado (-1 se não há). */
  const open = new Map<string, { parent?: string; result: number }>();
  const background = new Set<string>();
  let model: string | null = null;
  const useModel = (seq: number, at: number, used: string | null | undefined) => {
    if (!used?.trim()) return;
    if (model && model !== used) step("model", seq, at, at, { id: `s-${seq}-model`, models: { from: model, to: used } });
    model = used;
  };
  // O modelo vem no começo do turno; só a CLI que não o diz ali (Oh My Pi) vale pelo `result`. Os dois juntos dariam
  // trocas falsas, com o apelido num e o id completo no outro.
  const modelAtStart = ordered.some(({ event }) => event.type === "session_started" && event.model?.trim());

  ordered.forEach(({ event, at }, index) => {
    const next = ordered[index + 1]?.at ?? null;
    if (event.type === "tool_result" && event.id != null) open.delete(event.id);
    if (settles(event)) open.clear();
    switch (event.type) {
      case "user_message":
        return step("user", event.seq, at, next, { summary: oneLine(requestSummary(event.text)), ...(event.author && { name: event.author.name }) });
      case "message":
        return step("message", event.seq, at, next, { summary: oneLine(panelsAsText(event.text)) });
      case "thinking":
        return step("thinking", event.seq, at, next, { summary: oneLine(event.text) });
      case "error":
        return step("error", event.seq, at, at, { summary: oneLine(event.message), isError: true });
      case "result":
        if (!modelAtStart) useModel(event.seq, at, event.model);
        return step("result", event.seq, at, at, {
          summary: oneLine(panelsAsText(event.text ?? "")),
          isError: event.is_error,
          costUsd: event.cost_usd,
          durationMs: event.duration_ms,
        });
      case "tool_call": {
        // Com id, o fim é o resultado de mesmo id; sem id, o primeiro resultado sem id ainda livre.
        const resultIndex = nextIndex(index, (other, i) => other.type === "tool_result" && other.id === event.id && !matched.has(i));
        const result = resultIndex >= 0 ? ordered[resultIndex] : null;
        if (result) matched.add(resultIndex);
        const isError = result?.event.type === "tool_result" && result.event.is_error;
        // Interrompida num turno que já acabou, não está mais em andamento.
        const end = result?.at ?? (event.id == null || !options.running ? next : after(index, settles));
        let start = at;
        let queued = false;
        if (INSTANT.has(event.name)) {
          for (const other of open.values()) {
            if (other.parent !== event.parent) continue;
            if (other.result < 0) queued ||= end == null && options.running;
            else if (resultIndex < 0 || other.result < resultIndex) start = Math.max(start, ordered[other.result]!.at);
          }
        }
        if (event.id != null) open.set(event.id, { parent: event.parent, result: resultIndex });
        return step("tool", event.seq, start, end, {
          name: event.name,
          // Quase todo comando começa entrando na pasta, e isso esconderia o que ele faz.
          summary: oneLine(toolSummary(event.input).replace(LEADING_CD, "")),
          isError,
          ...(queued ? { queued } : {}),
        });
      }
      case "session_started":
        return useModel(event.seq, at, event.model);
      case "status":
        // As outras mudanças de estado acompanham todo turno e não dizem nada a mais.
        if (event.status === "cancelled" || event.status === "failed") {
          step(event.status, event.seq, at, at, { isError: event.status === "failed", cancelledBy: event.cancelled_by });
        }
        return;
      case "interrupted":
        return step("interrupted", event.seq, at, at, { isError: true });
      case "settings_changed": {
        // O modelo já aparece quando a CLI o informa.
        const changes = event.changes.filter((change) => change.setting !== "model");
        if (changes.length > 0) step("settings", event.seq, at, at, { changes });
        return;
      }
      case "worktree_closed":
        return step(event.state === "merged" ? "merged" : "discarded", event.seq, at, at, { summary: event.commit?.slice(0, 8) ?? "", mergedPull: event.pull?.number });
      case "compacted":
        // O aviso vem no fim: a barra cobre o tempo que a compactação levou.
        return step("compacted", event.seq, Math.max(origin, at - (event.duration_ms ?? 0)), at, {
          tokens: { before: event.before, after: event.after },
        });
      case "retry":
        // Até o próximo evento: a espera e a tentativa.
        return step("retry", event.seq, at, next, {
          summary: oneLine(event.reason ?? ""),
          attempt: event.attempt == null ? undefined : { number: event.attempt, max: event.max },
        });
      case "permission_request": {
        const decision = ordered[nextIndex(index, (other) => other.type === "permission_decision" && other.request_id === event.request_id)];
        const answers = decision?.event.type === "permission_decision" ? Object.values(decision.event.answers ?? {}) : [];
        const question = event.tool === QUESTION_TOOL;
        const asked = question
          ? (questionsOf(event.input) ?? []).map((q) => q.question).join(" · ")
          : `${event.tool} ${toolSummary(event.input)}`;
        return step(question ? "question" : "permission", event.seq, at, decision?.at ?? after(index, settles), {
          summary: oneLine(answers.length ? `${asked} → ${answers.join(" · ")}` : asked),
        });
      }
      case "delivery":
        return step("delivery", event.seq, at, at, {
          summary: oneLine([...event.items.map((item) => item.summary ?? ""), ...(event.notes ?? []).map((note) => note.text)].filter(Boolean).join(" · ")),
          count: new Set([...event.items, ...(event.notes ?? [])].map((from) => from.child)).size,
        });
      case "watched":
        return step("watched", event.seq, at, at, { summary: oneLine(event.items.map((item) => item.title).join(" · ")) });
      case "panel_refused":
        return step("panelFix", event.seq, at, at, { summary: oneLine(event.problems.join(" · ")) });
      case "cli_turn":
        return step("cliTurn", event.seq, at, at, { summary: oneLine(event.summary ?? "") });
      case "rewound": {
        const target = ordered.find((other) => other.event.seq === event.to)?.event;
        return step("rewound", event.seq, at, at, {
          summary: target?.type === "user_message" ? oneLine(requestSummary(target.text)) : "",
          count: event.files?.length ?? 0,
        });
      }
      case "terminal":
        return step(event.open ? "terminalOpen" : "terminalClosed", event.seq, at, at);
      case "notice":
        return step("notice", event.seq, at, at, { summary: oneLine(event.text) });
      case "chat_command":
        return step("notice", event.seq, at, at, { summary: oneLine(`/${event.command} ${event.text ?? ""}`) });
      case "turn_notes":
        return step("notice", event.seq, at, at, { summary: oneLine(event.notes.map(turnNoteText).join(" · ")) });
      case "background_tasks": {
        // Cada evento traz a lista inteira: o comando começa onde aparece e acaba onde some.
        const listed = new Set(event.tasks.map((task) => task.task_id));
        for (const id of background) if (!listed.has(id)) background.delete(id);
        for (const task of event.tasks) {
          if (background.has(task.task_id)) continue;
          background.add(task.task_id);
          const end = after(index, (other) => settles(other)
            || (other.type === "background_tasks" && !other.tasks.some((t) => t.task_id === task.task_id)));
          step("background", event.seq, at, end, {
            id: `s-${event.seq}-${task.task_id}`,
            summary: oneLine(task.description ?? task.kind ?? ""),
          });
        }
        return;
      }
      default:
        return;
    }
  });
  return { steps, origin, total: Math.max(0, finish - origin) };
}

/** O passo em andamento cresce até `total`; os outros continuam os mesmos objetos. */
export const growStep = (step: TimelineStep, total: number): TimelineStep =>
  step.running ? { ...step, duration: Math.max(0, total - step.start) } : step;

/** A mesma linha do tempo em `now`: só os passos em andamento mudam, e os outros continuam sendo os mesmos objetos. */
export function timelineAt(timeline: Timeline, now: number): Timeline {
  const total = Math.max(timeline.total, now - timeline.origin);
  if (total === timeline.total) return timeline;
  return {
    ...timeline,
    total,
    steps: timeline.steps.map((step) => growStep(step, total)),
  };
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
    usage.set(step.name, entry);
    if (step.queued) continue;
    entry.total += step.duration;
    if (!slowest || step.duration > slowest.duration) slowest = step;
  }
  const tools = [...usage.values()]
    .sort((a, b) => b.calls - a.calls || b.total - a.total || a.name.localeCompare(b.name))
    .slice(0, options.top ?? 5);
  return { total: options.total, toolCalls, tools, slowest };
}
