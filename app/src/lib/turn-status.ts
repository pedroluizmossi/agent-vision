import { createContext } from "react";
import type { MessagePart, UIMessage } from "@tanstack/ai";
import type { ProviderRetry } from "@/bindings/core";
import type { Task } from "@/api";
import { toolDetail } from "@/lib/tool-label";
import { workKind } from "@/lib/work-summary";
import { metadataOf } from "@/lib/transcript";

/**
 * O que o turno faz agora, para a linha acima do campo da conversa: uma coisa por vez, da que mais pede atenção
 * (o agent espera você) à mais genérica (trabalhando). `null` com a tarefa parada ou ainda na fila.
 */
export type TurnStatus =
  | { kind: "permission" }
  /** O agent está livre: só espera o que deixou rodando. `call`: o turno segue aberto por ela. */
  | { kind: "background"; call?: RunningCall; others?: RunningCall[] }
  | { kind: "retry"; retry: ProviderRetry }
  | { kind: "thinking" }
  | { kind: "writing" }
  /** `others`: as que ainda rodam junto. `ended`: já acabou, e a linha a segura. */
  | ({ kind: "tool"; others?: RunningCall[]; ended?: boolean } & RunningCall)
  | { kind: "working" };

/** Uma chamada em andamento. */
export interface RunningCall {
  id: string;
  /** A mensagem em que ela está, para levar até ela. */
  message: string;
  name: string;
  input?: unknown;
  detail: string;
  /** Quando ela começou. */
  since?: string;
  /** A chamada que abriu o subagente que a fez. */
  parent?: string;
}

type ToolCall = Extract<MessagePart, { type: "tool-call" }>;

export type PartialMode = "thinking" | "writing" | null;

export function turnStatus(
  task: Pick<Task, "status" | "waiting" | "retry"> & Partial<Pick<Task, "started_at">>,
  messages: ReadonlyArray<UIMessage>,
  partialMode?: PartialMode,
): TurnStatus | null {
  if (task.status !== "running") return null;
  if (task.waiting === "permission") return { kind: "permission" };
  if (task.waiting === "background") {
    // Uma pergunta no meio da espera abre outra resposta, e o comando ficou na de antes. Sem passar do turno: o que uma
    // tarefa cancelada deixou sem resultado não roda mais.
    const started = task.started_at ? Date.parse(task.started_at) : 0;
    let found: ReturnType<typeof openCalls> = { others: [] };
    for (let i = messages.length - 1; i >= 0 && !found.shown; i--) {
      const calls = openCalls(messages[i]);
      if (calls.shown && (i === messages.length - 1 || Date.parse(calls.shown.since ?? "") >= started)) found = calls;
    }
    const { shown, others } = found;
    return { kind: "background", ...(shown && { call: shown }), ...(others.length > 0 && { others }) };
  }
  if (task.retry) return { kind: "retry", retry: task.retry };
  if (partialMode) return { kind: partialMode };
  const last = messages.at(-1);
  if (!last || last.role !== "assistant") return { kind: "working" };
  const streaming = metadataOf(last)?.streaming;
  if (streaming?.thinking) return { kind: "thinking" };
  if (streaming) return { kind: "writing" };
  const { shown, others } = openCalls(last);
  if (!shown) return { kind: "working" };
  return { kind: "tool", ...shown, ...(others.length > 0 && { others }) };
}

/** As chamadas da resposta que ainda não acabaram: a que a linha mostra e as que rodam junto. */
function openCalls(last: UIMessage | undefined): { shown?: RunningCall; others: RunningCall[] } {
  if (last?.role !== "assistant") return { others: [] };
  const answered = new Set(last.parts.flatMap((p) => (p.type === "tool-result" ? [p.toolCallId] : [])));
  // Nas conversas gravadas até a 0.24, `file_change` e `web_search` do Codex nunca recebem resultado.
  const open = last.parts.filter((p): p is ToolCall =>
    p.type === "tool-call" && !answered.has(p.id) && p.name !== "file_change" && p.name !== "web_search");
  const { parents, spans } = metadataOf(last) ?? {};
  // O subagente que está usando uma ferramenta aparece por ela: contar os dois diria que rodam duas coisas.
  const busy = new Set(open.flatMap((call) => parents?.[call.id] ?? []));
  const calls = open.filter((call) => !busy.has(call.id)).map((call): RunningCall => ({
    id: call.id, message: last.id, name: call.name, input: call.input, detail: toolDetail(call.input),
    ...(spans?.[call.id]?.start && { since: spans[call.id]!.start }), ...(parents?.[call.id] && { parent: parents[call.id] }),
  }));
  const shown = holding(calls);
  return { shown, others: calls.filter((call) => call !== shown) };
}

/**
 * A chamada que segura o agent: o comando mais antigo dele, que uma leitura curta ao lado não tira da linha; sem comando, a última
 * coisa que ele começou. O trabalho de um subagente só aparece se o agent não faz nada por conta própria.
 */
function holding(calls: RunningCall[]): RunningCall | undefined {
  const own = calls.filter((call) => !call.parent);
  const pick = (from: RunningCall[]) => from.find((call) => workKind(call.name) === "command") ?? from.at(-1);
  return pick(own) ?? pick(calls);
}

export interface CallInLine {
  /** A chamada que a linha mostra, com o comando e o tempo. */
  call: string | null;
  /** A linha já diz que o agent trabalha. */
  busy: boolean;
}

/**
 * O que a linha acima do campo já mostra: a conversa não repete o comando, o sinal de andamento dele nem o **Trabalhando…**.
 * O valor padrão vale onde não há essa linha (sessão local, subagente).
 */
export const CallInStatusLine = createContext<CallInLine>({ call: null, busy: false });
