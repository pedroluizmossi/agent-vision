// O plano que o agent mantém enquanto trabalha (ADR 0030), montado da conversa: a `update_plan` do agent-vision (Claude
// Code), as chamadas `TaskCreate` e `TaskUpdate` da própria CLI (o número vem no resultado do `TaskCreate`), o
// `TodoWrite` de versões antigas e o evento `plan` das outras CLIs, que traz a lista inteira. Vale a ordem em que aparecem.
// O agent às vezes esquece de marcar os passos: por isso o plano também tem uma fase, que sai do fim dos turnos.
import type { UIMessage } from "@tanstack/ai";
import { isSettled, type PlanItem, type PlanStatus, type Task } from "@/api";
import { askedQuestion } from "@/lib/asked-question";
import { metadataOf } from "@/lib/transcript";

const STATUSES: ReadonlySet<string> = new Set(["pending", "in_progress", "completed"]);
const asStatus = (v: unknown): PlanStatus | null => (typeof v === "string" && STATUSES.has(v) ? (v as PlanStatus) : null);
const text = (v: unknown): string | null => (typeof v === "string" && v.trim() ? v.trim() : null);

type Entry = PlanItem & { id?: string };

const UPDATE_PLAN = "mcp__agent_vision__update_plan";
const ASK = "mcp__agent_vision__question_create";

/**
 * `active`: o agent o segue, ou o trabalho ainda está pendente. `ended`: um turno acabou bem e deixou passos sem marcar.
 * `stale`: outro turno acabou bem sem mexer nele, ou todos os passos foram feitos; não aparece mais.
 */
export type PlanPhase = "active" | "ended" | "stale";

export interface AgentPlan {
  /** A mensagem em que esta lista nasceu: continua a mesma enquanto só o andamento muda. */
  id: string;
  items: PlanItem[];
  phase: PlanPhase;
}

/** O que a conversa sozinha não diz sobre o trabalho pendente. */
export interface PlanContext {
  task?: Pick<Task, "status" | "questions">;
  /** As subtarefas da conversa, em qualquer nível. */
  subtasks?: ReadonlyArray<Pick<Task, "status" | "created_at" | "finished_at">>;
}

const ANSWER = /^Resposta à pergunta #(\d+) /;

const complete = (plan: readonly PlanItem[]) => plan.every((item) => item.status === "completed");

const same = (a: readonly PlanItem[] | null, b: readonly PlanItem[] | null) =>
  a?.length === b?.length && !!a?.every((item, i) => item.text === b![i]!.text && item.status === b![i]!.status);

/** É outra lista, e não o andamento da anterior: tem um passo novo, ou a anterior já tinha acabado. */
const renewed = (before: readonly PlanItem[] | null, now: readonly PlanItem[]) =>
  !before?.length || complete(before) || now.some((item) => !before.some((old) => old.text === item.text));

/**
 * Se, no fim do turno da mensagem `at`, o trabalho seguia pendente: uma pergunta aberta, uma subtarefa ou algo em segundo
 * plano rodando. Vale o que havia naquela hora, e não o de agora: senão a subtarefa de outro assunto traria de volta um
 * plano velho. No último turno de um trabalho assentado, só conta o que continua aberto.
 */
function pendingAfter(messages: ReadonlyArray<UIMessage>, at: number, { task, subtasks = [] }: PlanContext): boolean {
  const turn = metadataOf(messages[at]!)?.turn;
  const last = at === messages.length - 1;
  const settled = last && (!task || isSettled(task.status));
  if (last && (task?.status === "waiting" || task?.status === "blocked")) return true;
  if (turn?.background === "running" ? !settled : !!turn?.background && last && !settled) return true;
  if (messages[at + 1] && metadataOf(messages[at + 1]!)?.cliTurn) return true;
  const ended = Date.parse(turn?.endedAt ?? "");
  const before = (ts: string) => Date.parse(ts) <= ended;
  return (
    (task?.questions ?? []).some((q) => {
      if (!before(q.created_at)) return false;
      if (q.state === "open") return true;
      // A resposta é uma mensagem da conversa: antes dela, a pergunta ainda estava aberta.
      return messages.findIndex((m) => m.role === "user" && m.parts.some((p) => p.type === "text" && ANSWER.exec(p.content)?.[1] === String(q.number))) > at;
    }) ||
    subtasks.some((sub) => before(sub.created_at) && (!isSettled(sub.status) || (!settled && !!sub.finished_at && !before(sub.finished_at))))
  );
}

/** Os passos antes de `current` (a partir de 1) feitos, ele em andamento e o resto por fazer. */
const placed = (steps: Entry[], current: number): Entry[] =>
  steps.map((item, i) => ({ ...item, status: i + 1 < current ? "completed" : i + 1 === current ? "in_progress" : "pending" }));

/**
 * Uma chamada aceita da `update_plan` (`orchestration.rs` do core confere o pedido). O daemon não guarda o plano: um
 * `current` fora da lista só dá para recusar aqui.
 */
function updated(plan: Entry[] | null, input: Record<string, unknown>): Entry[] | null {
  const steps = Array.isArray(input.steps) ? input.steps.map(text) : null;
  if (steps && (steps.length === 0 || steps.includes(null))) return plan;
  const current = typeof input.current === "number" && input.current >= 1 ? input.current : null;
  if (steps) return placed(steps.map((label) => ({ text: label!, status: "pending" })), current ?? 1);
  if (!plan) return null;
  if (current) return current > plan.length ? plan : placed(plan, current);
  if (input.advance !== true) return plan;
  const at = plan.findIndex((item) => item.status !== "completed");
  return at < 0 ? plan : placed(plan, at + 2);
}

/** O plano mais recente da conversa, ou `null` se o agent não montou nenhum. */
export function planOf(messages: ReadonlyArray<UIMessage>, context: PlanContext = {}): AgentPlan | null {
  let plan: Entry[] | null = null;
  let id = "";
  let phase: PlanPhase = "active";
  const creating = new Map<string, PlanItem>();
  // Chamadas da `update_plan` à espera do resultado. Elas já valem no que se mostra (`shown`): o Claude Code só as executa
  // quando a chamada anterior da mesma mensagem acaba, o que pode levar minutos. A recusada deixa de valer ao voltar.
  const updating = new Map<string, Record<string, unknown>>();
  for (const [index, message] of messages.entries()) {
    if (message.role !== "assistant") continue;
    const before: Entry[] | null = plan;
    // O agent mexeu no plano neste turno, mesmo que para repetir a lista.
    let touched = false;
    const parents = metadataOf(message)?.parents;
    // O passo final da `update_plan` fecha com o turno, se o plano andou nele e ele não parou para perguntar.
    let moved = false;
    let asked = false;
    let ending = "";
    for (const part of message.parts) {
      if (part.type === "tool-call") {
        const input = (part.input ?? {}) as Record<string, unknown>;
        if (part.name === UPDATE_PLAN) {
          // O subagent usa o mesmo servidor: o plano dele não é o da conversa.
          if (!parents?.[part.id]) updating.set(part.id, input);
        } else if (part.name === ASK) {
          asked = true;
        } else if (part.name === "TodoWrite" && Array.isArray(input.todos)) {
          plan = input.todos.flatMap((raw) => {
            const todo = raw as Record<string, unknown>;
            const label = text(todo.content);
            return label ? [{ text: label, status: asStatus(todo.status) ?? "pending" }] : [];
          });
          touched = true;
        } else if (part.name === "TaskCreate") {
          const label = text(input.subject);
          if (label) creating.set(part.id, { text: label, status: "pending" });
        } else if (part.name === "TaskUpdate" && plan) {
          const number = typeof input.taskId === "string" || typeof input.taskId === "number" ? String(input.taskId) : null;
          const at = plan.findIndex((item) => item.id === number);
          if (at < 0) continue;
          touched = true;
          if (input.status === "deleted") {
            plan = plan.filter((_, i) => i !== at);
            continue;
          }
          const item = plan[at]!;
          plan = plan.with(at, { ...item, status: asStatus(input.status) ?? item.status, text: text(input.subject) ?? item.text });
        }
      } else if (part.type === "text") {
        ending = part.content;
      } else if (part.type === "tool-result") {
        const input = updating.get(part.toolCallId);
        if (input) {
          updating.delete(part.toolCallId);
          if (part.state === "error") continue;
          const next = updated(plan, input);
          if (next !== plan) touched = true;
          plan = next;
          moved = true;
          continue;
        }
        const created = creating.get(part.toolCallId);
        if (!created) continue;
        creating.delete(part.toolCallId);
        const number = /Task #(\w+) created/.exec(typeof part.content === "string" ? part.content : "")?.[1];
        if (!number) continue;
        plan = [...(plan ?? []), { ...created, id: number }];
        touched = true;
      }
    }
    const snapshot = metadataOf(message)?.plan;
    if (snapshot) {
      plan = snapshot.map((item) => ({ ...item }));
      // A CLI pode mandar de novo a mesma lista sem o agent ter pedido.
      if (!same(before, plan)) touched = true;
    }
    const outcome = metadataOf(message)?.turn?.outcome;
    const finished = !!outcome && !outcome.isError && !outcome.stop && !asked && !askedQuestion(ending);
    if (moved && finished && plan?.at(-1)?.status === "in_progress") plan = placed(plan, plan.length + 1);
    // O turno acabou sem o resultado: a chamada não rodou.
    if (outcome) updating.clear();
    if (touched && plan) {
      phase = "active";
      if (renewed(before, plan)) id = message.id;
    }
    if (!plan || !outcome) continue;
    if (complete(plan)) phase = "stale";
    else if (!outcome.isError && !outcome.stop && !metadataOf(message)?.turn?.interrupted && !askedQuestion(ending) && !pendingAfter(messages, index, context)) {
      if (phase === "active") phase = "ended";
      // O turno que o daemon abre para corrigir um painel ainda é do pedido anterior.
      else if (!metadataOf(message)?.fixesPanel) phase = "stale";
    }
  }
  let shown = plan;
  for (const input of updating.values()) shown = updated(shown, input);
  if (!shown?.length) return null;
  if (shown !== plan) {
    phase = "active";
    if (renewed(plan, shown)) id = messages.findLast((m) => m.role === "assistant")!.id;
  }
  return { id, items: shown.map(({ text: label, status }) => ({ text: label, status })), phase };
}

/** O plano que aparece acima do campo: nem velho, nem dispensado, e com passo por fazer ou o agent trabalhando. */
export function visiblePlan(plan: AgentPlan | null, task: Pick<Task, "dismissed_plan">, running: boolean): AgentPlan | null {
  if (!plan || plan.phase === "stale" || plan.id === task.dismissed_plan) return null;
  return running || !complete(plan.items) ? plan : null;
}
