// O plano que o agent mantém enquanto trabalha (ADR 0030), montado da conversa: a `update_plan` do agent-vision (Claude
// Code), as chamadas `TaskCreate` e `TaskUpdate` da própria CLI (o número vem no resultado do `TaskCreate`), o
// `TodoWrite` de versões antigas e o evento `plan` das outras CLIs, que traz a lista inteira. Vale a ordem em que aparecem.
import type { UIMessage } from "@tanstack/ai";
import type { PlanItem, PlanStatus } from "@/api";
import { askedQuestion } from "@/lib/asked-question";
import { metadataOf } from "@/lib/transcript";

const STATUSES: ReadonlySet<string> = new Set(["pending", "in_progress", "completed"]);
const asStatus = (v: unknown): PlanStatus | null => (typeof v === "string" && STATUSES.has(v) ? (v as PlanStatus) : null);
const text = (v: unknown): string | null => (typeof v === "string" && v.trim() ? v.trim() : null);

type Entry = PlanItem & { id?: string };

const UPDATE_PLAN = "mcp__agent_vision__update_plan";
const ASK = "mcp__agent_vision__question_create";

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
export function planOf(messages: ReadonlyArray<UIMessage>): PlanItem[] | null {
  let plan: Entry[] | null = null;
  const creating = new Map<string, PlanItem>();
  // Chamadas da `update_plan` à espera do resultado. Elas já valem no que se mostra (`shown`): o Claude Code só as executa
  // quando a chamada anterior da mesma mensagem acaba, o que pode levar minutos. A recusada deixa de valer ao voltar.
  const updating = new Map<string, Record<string, unknown>>();
  for (const message of messages) {
    if (message.role !== "assistant") continue;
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
        } else if (part.name === "TaskCreate") {
          const label = text(input.subject);
          if (label) creating.set(part.id, { text: label, status: "pending" });
        } else if (part.name === "TaskUpdate" && plan) {
          const id = typeof input.taskId === "string" || typeof input.taskId === "number" ? String(input.taskId) : null;
          const at = plan.findIndex((item) => item.id === id);
          if (at < 0) continue;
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
          plan = updated(plan, input);
          moved = true;
          continue;
        }
        const created = creating.get(part.toolCallId);
        if (!created) continue;
        creating.delete(part.toolCallId);
        const id = /Task #(\w+) created/.exec(typeof part.content === "string" ? part.content : "")?.[1];
        if (id) plan = [...(plan ?? []), { ...created, id }];
      }
    }
    const snapshot = metadataOf(message)?.plan;
    if (snapshot) plan = snapshot.map((item) => ({ ...item }));
    const outcome = metadataOf(message)?.turn?.outcome;
    const finished = !!outcome && !outcome.isError && !outcome.stop && !asked && !askedQuestion(ending);
    if (moved && finished && plan?.at(-1)?.status === "in_progress") plan = placed(plan, plan.length + 1);
    // O turno acabou sem o resultado: a chamada não rodou.
    if (outcome) updating.clear();
  }
  let shown = plan;
  for (const input of updating.values()) shown = updated(shown, input);
  return shown && shown.length > 0 ? shown.map(({ text: label, status }) => ({ text: label, status })) : null;
}
