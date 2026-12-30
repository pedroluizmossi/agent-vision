// Os subagentes que a CLI da tarefa abriu, pelo histórico dela (`GET /api/tasks/{id}/subagents`), e a ligação de cada
// um com a chamada da conversa que o abriu. O daemon não avisa pelo WebSocket: a lista é relida enquanto a tarefa roda.
import { useEffect, useRef } from "react";
import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { api, isIdle, type CliSubagent, type Task, type TaskStatus } from "@/api";
import type { ConversationSubagent, SubagentStatus } from "./subagents";
import { transcriptMessages } from "./transcript";

/** De quanto em quanto tempo a lista é relida com a tarefa rodando. */
const REFRESH_MS = 3_000;

export const SUBAGENT_DOT: Record<SubagentStatus, TaskStatus> = {
  running: "running",
  completed: "completed",
  failed: "failed",
  stopped: "cancelled",
};

const EMPTY: CliSubagent[] = [];

/** A consulta da lista, igual para quem olha uma tarefa ou várias de uma vez. */
export const cliSubagentsQuery = (task: Pick<Task, "id" | "status">) => queryOptions({
  queryKey: ["cli-subagents", task.id],
  queryFn: () => api.taskSubagents(task.id),
  refetchInterval: isIdle(task.status) ? false : REFRESH_MS,
  staleTime: REFRESH_MS,
  retry: false,
});

export function useCliSubagents(task: Pick<Task, "id" | "status">): { list: CliSubagent[]; loaded: boolean } {
  const running = !isIdle(task.status);
  const query = useQuery({
    ...cliSubagentsQuery(task),
    // O turno pode ter acabado entre uma tela e outra, e a tarefa parada não relê sozinha.
    refetchOnMount: "always",
  });
  // O começo e o fim do turno releem: no fim, é a última leitura.
  const { refetch } = query;
  const before = useRef(running);
  useEffect(() => {
    if (before.current === running) return;
    before.current = running;
    void refetch();
  }, [running, refetch]);
  // Uma lista guardada de antes não serve para dizer que um subagente não existe.
  return { list: query.data ?? EMPTY, loaded: query.isSuccess && !query.isFetching && !query.isStale };
}

/** A conversa de um subagente: relida quando a lista diz que ele gravou algo novo. */
export function useCliSubagentConversation(taskId: string, subagent: CliSubagent) {
  return useQuery({
    queryKey: ["cli-subagent-conversation", taskId, subagent.id, subagent.last_event_at, subagent.state, subagent.last?.text],
    queryFn: async () => {
      const events = await api.taskSubagentConversation(taskId, subagent.id);
      const fallback = subagent.started_at ?? subagent.last_event_at;
      return transcriptMessages(events.map((event, seq) => ({ ...event, seq, ts: event.ts ?? fallback })));
    },
    placeholderData: keepPreviousData,
    staleTime: Infinity,
    gcTime: 10_000,
    retry: false,
  });
}

/**
 * Os subagentes que uma chamada abriu. O id da chamada (Claude Code) ou o da sessão (Codex, Antigravity e o Claude Code
 * em segundo plano) não erram; o nome (Oh My Pi) é o do arquivo dele, único na conversa.
 */
export function subagentsOf(call: Pick<ConversationSubagent, "id" | "sessions" | "opened">, list: readonly CliSubagent[]): CliSubagent[] {
  // Primeiro a sessão: o Antigravity repete o id da chamada depois que a conversa volta a uma mensagem.
  if (call.sessions.length > 0) return list.filter((s) => call.sessions.includes(s.id));
  const exact = list.filter((s) => s.call_id === call.id);
  if (exact.length > 0) return exact;
  return list.filter((s) => !s.call_id && s.name != null && call.opened.includes(s.name));
}

/**
 * O estado é o do daemon, que junta o histórico e o log: ele sabe se um subagente em segundo plano acabou e se um que já
 * tinha acabado voltou ao trabalho. A resposta da chamada só decide quando ele parou sem o fim gravado e quem o abriu esperou por ela.
 */
export function subagentStatus(subagent: CliSubagent, call?: ConversationSubagent): SubagentStatus {
  if (subagent.state !== "stopped" || !call || call.launched) return subagent.state;
  return call.status === "completed" || call.status === "failed" ? call.status : subagent.state;
}

/** Quanto ele trabalhou até agora, em ms. */
export function subagentDuration(subagent: CliSubagent, status: SubagentStatus, now: number): number | null {
  if (!subagent.started_at) return null;
  return Math.max(0, (status === "running" ? now : Date.parse(subagent.last_event_at)) - Date.parse(subagent.started_at));
}

export interface SubagentRow {
  key: string;
  title: string;
  agentType: string | null;
  names: string[];
  status: SubagentStatus;
  /** A chamada na conversa; sem ela, um subagente aberto por outro. */
  call?: ConversationSubagent;
  /** O que o histórico diz dele; sem isso não há conversa para abrir. */
  subagent?: CliSubagent;
}

/** As linhas da lista de subagentes: as chamadas da conversa, na ordem, e depois os que só o histórico mostra. */
export function subagentRows(calls: readonly ConversationSubagent[], list: readonly CliSubagent[]): SubagentRow[] {
  const shown = new Set<string>();
  const rows: SubagentRow[] = [];
  const add = (subagent: CliSubagent, call?: ConversationSubagent, alone = false) => {
    if (shown.has(subagent.id)) return;
    shown.add(subagent.id);
    rows.push({
      key: subagent.id,
      title: (alone ? call?.title : null) ?? subagent.title ?? subagent.name ?? subagent.agent_type ?? subagent.id,
      agentType: subagent.agent_type ?? call?.agentType ?? null,
      names: subagent.name ? [subagent.name] : [],
      status: subagentStatus(subagent, call),
      call,
      subagent,
    });
  };
  for (const call of calls) {
    const linked = subagentsOf(call, list);
    if (linked.length === 0) rows.push({ key: call.id, title: call.title, agentType: call.agentType, names: call.names, status: call.status, call });
    for (const subagent of linked) add(subagent, call, linked.length === 1);
  }
  for (const subagent of list) add(subagent);
  return rows;
}
