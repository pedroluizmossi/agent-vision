import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type Task } from "@/api";
import type { BotInput, BotLinkInput, BotRunInput } from "@/api";
import { keys } from "./cache";

export const BOT_POLL_MS = 30_000;
const EVENTS_LIMIT = 100;

export function useBots(enabled = true) {
  return useQuery({ queryKey: keys.bots, queryFn: () => api.bots(), enabled, retry: false });
}

export function useBot(id: string) {
  return useQuery({ queryKey: keys.bot(id), queryFn: () => api.bot(id), retry: false });
}

export function useBotEvents(botId: string, enabled = true) {
  return useQuery({
    queryKey: keys.botEvents(botId),
    queryFn: () => api.botEvents(botId, { limit: EVENTS_LIMIT }),
    enabled,
    retry: false,
    refetchInterval: BOT_POLL_MS,
  });
}

/** Cria (sem `id`) ou muda um bot. */
export function useSaveBot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: BotInput }) => (id ? api.updateBot(id, input) : api.createBot(input)),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

export function useDeleteBot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteBot(id),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.bots });
      // O daemon desliga os agendamentos dele.
      void qc.invalidateQueries({ queryKey: keys.schedules });
    },
  });
}

// `BOT_POLL_MS`, e as execuções de um bot ou agendamento, de pouco em pouco enquanto alguma roda.
const RUNS_LIVE_MS = 5_000;

// Só `running` muda sozinho a qualquer momento; `queued`, `waiting` e `blocked` esperam o usuário ou a hora marcada.
export const runsInterval = (tasks: Task[] | undefined) => (tasks?.some((task) => task.status === "running") ? RUNS_LIVE_MS : BOT_POLL_MS);

/** O resumo dos bots, com as execuções recentes de cada um; relê de pouco em pouco enquanto algum tem execução em andamento. */
export function useBotSummaries(enabled = true) {
  return useQuery({
    queryKey: keys.botSummaries,
    queryFn: () => api.botSummaries(),
    enabled,
    retry: false,
    refetchInterval: (query) => (query.state.data?.some((summary) => (summary.running ?? 0) > 0) ? RUNS_LIVE_MS : BOT_POLL_MS),
  });
}

export function useBotRuns(botId: string, enabled = true) {
  return useQuery({
    queryKey: keys.botRuns(botId),
    queryFn: () => api.botRuns(botId),
    enabled,
    retry: false,
    refetchInterval: (query) => runsInterval(query.state.data),
  });
}

/** Pede ao bot; a tarefa aberta entra no cache das tarefas pelo barramento, como qualquer outra. */
export function useRunBot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ botId, input }: { botId: string; input: BotRunInput }) => api.runBot(botId, input),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

export function useLinks(enabled = true) {
  return useQuery({ queryKey: keys.links, queryFn: () => api.links(), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

/** Cria (sem `id`) ou muda um vínculo; a mudança vale para todos os bots que o usam. */
export function useSaveLink() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, input }: { id: string | null; input: BotLinkInput }) => (id ? api.updateLink(id, input) : api.createLink(input)),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.links });
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

export function useDeleteLink() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.deleteLink(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.links }),
  });
}
