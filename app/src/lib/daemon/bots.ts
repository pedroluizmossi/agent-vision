import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, type Task } from "@/api";
import { trackStartedJob } from "@/lib/jobs";
import type { BotInput, BotLinkInput, BotRunInput, RequestDetail } from "@/api";
import { keys } from "./cache";

// Bot de documentação (ADR 0033). O daemon não avisa as mudanças do bot pelo barramento: as mutações releem
// as chaves do bot, o fim do job `docbot_analysis` também (`lib/jobs.ts`), o pedido com análise rodando é
// relido de pouco em pouco (para cobrir o job que terminou com esta tela fechada) e as telas do bot, enquanto
// abertas, releem a cada `BOT_POLL_MS` o que a vigia do daemon muda sozinha (merge, release, edição pronta).
const ANALYSIS_POLL_MS = 3_000;
export const BOT_POLL_MS = 30_000;
const EVENTS_LIMIT = 100;

export function useBots(enabled = true) {
  return useQuery({ queryKey: keys.bots, queryFn: () => api.bots(), enabled, retry: false });
}

export function useBot(id: string) {
  return useQuery({ queryKey: keys.bot(id), queryFn: () => api.bot(id), retry: false });
}

export function useBotRequests(botId: string, enabled = true) {
  return useQuery({ queryKey: keys.botRequests(botId), queryFn: () => api.botRequests(botId), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

export function useBotRequest(id: string | null) {
  return useQuery({
    queryKey: keys.botRequest(id ?? ""),
    queryFn: () => api.botRequest(id ?? ""),
    enabled: id !== null,
    retry: false,
    placeholderData: (previous) => (previous?.request.id === id ? previous : undefined),
    refetchInterval: (query) => (query.state.data?.analyses.some((a) => a.status === "running") ? ANALYSIS_POLL_MS : BOT_POLL_MS),
  });
}

export function useBotPending(botId: string, enabled = true) {
  return useQuery({ queryKey: keys.botPending(botId), queryFn: () => api.botPending(botId), enabled, retry: false, refetchInterval: BOT_POLL_MS });
}

export function useBotEvents(botId: string, request: string | null, enabled = true) {
  return useQuery({
    queryKey: keys.botEvents(botId, request),
    queryFn: () => api.botEvents(botId, { request: request ?? undefined, limit: EVENTS_LIMIT }),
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
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

/** Abre o pedido de um PR e começa a análise; o job entra no cache dos jobs (Atividade). */
export function useAnalyzeDocPull() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ botId, url, force }: { botId: string; url: string; force?: boolean }) => api.analyzeDocPull(botId, { url, force }),
    onSuccess: ({ job }) => {
      if (job) trackStartedJob(qc, job);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

/** As mutações de pedido e de lacuna, lidas do cache pelo parecer e pelos cartões (`lib/mutation-state.ts`). */
export const DOC_REQUEST_KEY = ["doc-request"] as const;
export const GAP_ACTION_KEY = ["gap-action"] as const;

export function useAnalyzeBotRequest() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: [...DOC_REQUEST_KEY, "analyze"],
    mutationFn: ({ id, force }: { id: string; force?: boolean }) => api.analyzeBotRequest(id, force),
    onSuccess: ({ job }) => {
      if (job) trackStartedJob(qc, job);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

/** Relê o PR, os PRs publicados e as tarefas de edição agora, sem esperar a vigia do daemon. */
export function useRefreshBotRequest() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => api.refreshBotRequest(id),
    onSuccess: (detail: RequestDetail) => {
      qc.setQueryData(keys.botRequest(detail.request.id), detail);
      void qc.invalidateQueries({ queryKey: keys.bots });
    },
  });
}

export function useMarkBotRequestReleased() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: [...DOC_REQUEST_KEY, "released"],
    mutationFn: (id: string) => api.markBotRequestReleased(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

export type GapAction =
  | { kind: "prepare"; id: string }
  | { kind: "ignore"; id: string; reason: string }
  | { kind: "feedback"; id: string; useful: boolean }
  | { kind: "publish"; id: string; confirm?: boolean };

/**
 * As ações sobre uma lacuna; todas releem o bot (pedido, pendências e histórico), também quando falham: publicar
 * recusado porque a edição mudou já grava a lista nova de arquivos.
 */
export function useGapAction() {
  const qc = useQueryClient();
  return useMutation({
    mutationKey: GAP_ACTION_KEY,
    mutationFn: (action: GapAction) => {
      switch (action.kind) {
        case "prepare":
          return api.prepareGap(action.id);
        case "ignore":
          return api.ignoreGap(action.id, action.reason);
        case "feedback":
          return api.gapFeedback(action.id, action.useful);
        case "publish":
          return api.publishGap(action.id, action.confirm ?? false);
      }
    },
    onSettled: () => qc.invalidateQueries({ queryKey: keys.bots }),
  });
}

// Bots genéricos, vínculos e agendamentos (ADR 0034). Também sem aviso pelo barramento: as telas releem a cada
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
