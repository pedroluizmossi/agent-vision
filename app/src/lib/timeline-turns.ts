// A linha do tempo por turnos: um bloco por pedido do usuário ou por vez em que o agent voltou sozinho. O tempo parado
// entre um e outro não entra em nenhum deles, e é isso que deixa as barras legíveis numa conversa longa.
import type { TaskEvent } from "@/api";
import { requestSummary } from "@/lib/command-results";
import { growStep, type Timeline, type TimelineStep } from "@/lib/timeline";

export interface TimelineTurn {
  id: string;
  seq: number;
  /** `user`: um pedido. `agent`: o agent voltou sozinho (um comando em segundo plano, a entrega de uma subtarefa). */
  kind: "user" | "agent";
  /** O pedido, ou o aviso que trouxe o agent de volta. */
  text: string;
  /** Milissegundos desde o início da conversa. */
  start: number;
  duration: number;
  running: boolean;
  costUsd: number;
  errors: number;
  steps: TimelineStep[];
}

/** Eventos que não são trabalho do turno: chegam com ele parado, ou só acompanham os outros. */
const PASSIVE: ReadonlySet<string> = new Set([
  "status", "background_tasks", "context", "plan", "stderr", "raw", "terminal", "settings_changed", "rewound", "worktree_closed", "notice", "turn_notes", "delivery", "watched", "chat_command",
]);

const oneLine = (text: string) => text.replace(/\s+/g, " ").trim();

/** Divide os passos de `buildTimeline` em turnos, pelos mesmos eventos. */
export function buildTurns(events: readonly TaskEvent[], timeline: Timeline, options: { running: boolean; prompt?: string }): TimelineTurn[] {
  const turns: (TimelineTurn & { resting: boolean })[] = [];
  let open = false;
  const begin = (kind: TimelineTurn["kind"], seq: number, start: number, text: string) => {
    turns.push({ id: `t-${seq}`, seq, kind, text: oneLine(text), start, duration: 0, running: false, costUsd: 0, errors: 0, steps: [], resting: false });
    open = true;
  };
  if (options.prompt && !events.some((event) => event.type === "user_message")) begin("user", 0, 0, options.prompt);

  for (const event of [...events].sort((a, b) => a.seq - b.seq)) {
    const at = Date.parse(event.ts) - timeline.origin;
    if (!Number.isFinite(at)) continue;
    if (event.type === "user_message") begin("user", event.seq, at, (event.author ? `${event.author.name}: ` : "") + requestSummary(event.text));
    else if (event.type === "cli_turn") begin("agent", event.seq, at, event.summary ?? "");
    else if (event.type === "status") {
      if (event.status === "running") {
        if (!open) begin("agent", event.seq, at, "");
        continue;
      }
      const last = turns.at(-1);
      // Cancelar ou falhar encerra o que rodava ali; nos outros estados, o turno acabou no último passo.
      if (open && last && (event.status === "cancelled" || event.status === "failed")) last.duration = Math.max(last.duration, at - last.start);
      open = false;
    } else if (!PASSIVE.has(event.type)) {
      if (!open && turns.length === 0) begin("agent", event.seq, at, "");
      const last = turns.at(-1)!;
      last.duration = Math.max(last.duration, at - last.start);
      last.resting = event.type === "result";
    }
  }

  for (const step of timeline.steps) {
    const turn = turns.findLast((other) => other.seq <= step.seq) ?? turns[0];
    if (!turn) continue;
    if (step.costUsd) turn.costUsd += step.costUsd;
    // O pedido e o aviso já são o título do bloco.
    if (step.seq === turn.seq && (step.kind === "user" || step.kind === "cliTurn")) continue;
    if (step.isError) turn.errors += 1;
    turn.steps.push(step);
  }
  // O bloco vazio é o `running` gravado antes do pedido que o abriu.
  const kept = turns.filter((turn, i) => turn.kind === "user" || turn.steps.length > 0 || (i === turns.length - 1 && options.running));
  return kept.map(({ resting, ...turn }, i) => {
    const running = options.running && open && !resting && i === kept.length - 1;
    return running ? { ...turn, running, duration: Math.max(turn.duration, timeline.total - turn.start) } : turn;
  });
}

/** Os turnos em outro `total`: quem não tem nada em andamento continua sendo o mesmo objeto. */
export function turnsAt(turns: TimelineTurn[], total: number): TimelineTurn[] {
  return turns.map((turn) => {
    if (!turn.running && !turn.steps.some((step) => step.running)) return turn;
    return {
      ...turn,
      duration: turn.running ? Math.max(turn.duration, total - turn.start) : turn.duration,
      steps: turn.steps.map((step) => growStep(step, total)),
    };
  });
}

/** Passo com tempo próprio. Texto e pensamento chegam prontos: o tempo depois deles é do passo seguinte. */
export const isTimed = (step: TimelineStep) =>
  step.kind === "tool" || step.kind === "question" || step.kind === "permission" || step.kind === "background" || step.kind === "compacted" || step.kind === "retry";

/** A barra de um passo é comparada com o mais longo do turno. Um segundo é o mínimo, para 20 ms não encher a coluna. */
export const longestStep = (turn: TimelineTurn) => turn.steps.reduce((max, step) => (isTimed(step) && !step.queued ? Math.max(max, step.duration) : max), 1000);

export type StripKind = "tool" | "error" | "compacted" | "waiting";

export interface StripPart {
  kind: StripKind;
  /** De 0 a 1, na duração do turno. */
  from: number;
  to: number;
}

const STRIP_CELLS = 480;
const PAINT: Partial<Record<TimelineStep["kind"], [StripKind, number]>> = {
  tool: ["tool", 1], compacted: ["compacted", 2], question: ["waiting", 4], permission: ["waiting", 4],
};

/**
 * Em que o tempo do turno foi gasto; o que nenhuma parte cobre é o modelo. Cada passo ocupa ao menos uma célula, para o
 * rápido ainda aparecer. O comando em segundo plano corre ao lado do resto e fica de fora.
 */
export function stripOf(turn: TimelineTurn): StripPart[] {
  const cells: ([StripKind, number] | undefined)[] = Array(STRIP_CELLS).fill(undefined);
  const length = Math.max(1, turn.duration);
  for (const step of turn.steps) {
    const paint = step.queued ? undefined : step.kind === "tool" && step.isError ? (["error", 3] as [StripKind, number]) : PAINT[step.kind];
    const from = step.start - turn.start;
    if (!paint || from > length || from + step.duration < 0) continue;
    const first = Math.min(STRIP_CELLS - 1, Math.max(0, Math.floor((from / length) * STRIP_CELLS)));
    const last = Math.min(STRIP_CELLS, Math.max(first + 1, Math.ceil(((from + step.duration) / length) * STRIP_CELLS)));
    for (let i = first; i < last; i += 1) if ((cells[i]?.[1] ?? 0) < paint[1]) cells[i] = paint;
  }
  const parts: StripPart[] = [];
  cells.forEach((cell, i) => {
    if (!cell) return;
    const previous = parts.at(-1);
    const from = i / STRIP_CELLS;
    if (previous?.kind === cell[0] && previous.to === from) previous.to = (i + 1) / STRIP_CELLS;
    else parts.push({ kind: cell[0], from, to: (i + 1) / STRIP_CELLS });
  });
  return parts;
}

/** Chamadas seguidas que acabaram em menos disto cabem num grupo. */
const QUICK_MS = 1000;

export interface QuickGroup {
  id: string;
  steps: TimelineStep[];
  duration: number;
}

/** Junta as chamadas rápidas seguidas. A que falhou ou ainda roda nunca some num grupo. */
export function groupQuick(steps: readonly TimelineStep[]): (TimelineStep | QuickGroup)[] {
  const out: (TimelineStep | QuickGroup)[] = [];
  let quick: TimelineStep[] = [];
  const flush = () => {
    if (quick.length < 2) out.push(...quick);
    else out.push({ id: `g-${quick[0]!.seq}`, steps: quick, duration: quick.reduce((sum, step) => sum + step.duration, 0) });
    quick = [];
  };
  for (const step of steps) {
    if (step.kind === "tool" && !step.isError && !step.running && step.duration < QUICK_MS) quick.push(step);
    else {
      flush();
      out.push(step);
    }
  }
  flush();
  return out;
}
