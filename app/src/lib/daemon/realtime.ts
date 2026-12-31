import type { PartialMode } from "@/lib/turn-status";
import { APPROVALS_KEY, freshBotRequest, invalidateAssistantActions, mayCloseRequest } from "@/lib/assistant";
import { useEffect, useState } from "react";
import i18next from "i18next";
import { QueryClient, notifyManager, queryOptions, skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import { notifyApproval, notifyCostAlert, notifyTaskFinished, notifyWorkflow, notifyWorkItemChanges } from "@/lib/notify";
import { api, isIdle, isSettled, type BusMessage, type PendingApproval, type Task, type TaskEvent, type TaskPartial, type ToolsReport } from "@/api";
import { takeEarlySocket } from "@/lib/early";
import { openQuestions } from "@/lib/asked-question";
import { refreshTaskCommands } from "@/lib/command-results";
import { COMMS_KEY } from "@/lib/comms";
import { invalidateSessions } from "@/lib/session-sync";
import { codexFileChanges } from "@/lib/work-summary";
import { upsertJob, useJobTransitions } from "@/lib/jobs";
import { PACKAGES_KEY, STORE_KEY } from "@/lib/packages";
import { PLUGIN_USAGE_KEY, PLUGINS_KEY } from "@/lib/plugins";
import { publishMcpAppToolResult } from "@/lib/mcp-apps";
import { embeddedQuery, tauri } from "@/lib/tauri";
import { watchPresence } from "@/lib/presence";
import { applyWorkWatch, changeText } from "@/lib/work-watch";
import { SERVICES_KEY, SERVICE_PREFS_KEY, invalidateServiceSuggestions } from "@/lib/services";
import { WORKFLOWS_KEY } from "@/lib/workflows";
import { upsertLimits } from "@/lib/limits";
import type { AgentLimits } from "@/api";
import { ACTIVITY_TAIL, keys } from "./cache";
import { eventsQuery, cachedTask } from "./tasks";
import { daemonProcess } from "./process";
import { invalidateProjects, invalidateProviders } from "./projects";
import { workflowKeys } from "./workflows";
import { upsertTask, removeTask } from "./task-sync";

// A central mostra só o tipo e a hora local de recebimento das últimas mensagens.
// O cache só existe enquanto a aba ao vivo tem um observador.
const trafficKey = ["docs-traffic"] as const;
type Receipt = { kind: BusMessage["kind"]; at: string };

export function useBusReceipts() {
  return useQuery<Receipt[]>({
    queryKey: trafficKey, queryFn: skipToken, gcTime: 0, initialData: [],
  }).data;
}

/** O que um quadro leva sem trabalho nenhum: só o que passa disso é custo do texto. */
const FRAME_MS = 17;
/** Descanso depois de cada leva, em vezes o custo dela, e o máximo. O texto fica com um terço do tempo da página. */
const REST_TIMES = 2;
const MAX_REST_MS = 250;

/**
 * Agrupa parciais (`task_partial`) por quadro de pintura (`requestAnimationFrame`) para evitar
 * múltiplos re-renders de Markdown dentro do mesmo quadro durante streaming rápido.
 *
 * Com muitas conversas à vista (os chats do Canvas do Ao vivo), um quadro já não basta para desenhar a leva: a seguinte espera
 * na medida do que a anterior custou. Todas continuam andando juntas, em passos maiores, e sobra tempo para rolar, arrastar e digitar.
 */
export function createPartialBuffer(qc: QueryClient) {
  const pending = new Map<string, TaskPartial>();
  let frame: number | null = null;
  let rest: ReturnType<typeof setTimeout> | null = null;
  let restUntil = 0;

  const isStale = (partial: TaskPartial) => {
    const events = qc.getQueryData<TaskEvent[]>(keys.events(partial.task_id));
    return Boolean(events && (events.at(-1)?.seq ?? 0) > partial.seq);
  };

  const flush = () => {
    frame = null;
    if (pending.size === 0) return;
    const batch = [...pending.values()];
    pending.clear();
    const start = performance.now();
    notifyManager.batch(() => {
      for (const partial of batch) {
        if (!isStale(partial)) qc.setQueryData(keys.partial(partial.task_id), partial);
      }
    });
    // O React desenha depois daqui, e o navegador pinta no quadro seguinte: o custo só se sabe depois dele.
    if (typeof requestAnimationFrame === "function") requestAnimationFrame(() => setTimeout(() => {
      const end = performance.now();
      restUntil = end + Math.min(MAX_REST_MS, Math.max(0, end - start - FRAME_MS) * REST_TIMES);
    }));
  };

  const schedule = () => {
    rest = null;
    if (typeof requestAnimationFrame === "function") frame = requestAnimationFrame(flush);
    else flush();
  };

  return {
    push(partial: TaskPartial) {
      if (isStale(partial)) return;
      const queued = pending.get(partial.task_id);
      if (queued && queued.seq > partial.seq) return;
      pending.set(partial.task_id, partial);
      if (frame !== null || rest !== null) return;
      const wait = restUntil - performance.now();
      if (wait > 0) rest = setTimeout(schedule, wait);
      else schedule();
    },
    clear(id: string, seq = Number.POSITIVE_INFINITY) {
      const queued = pending.get(id);
      if (queued && queued.seq < seq) pending.delete(id);
      const current = qc.getQueryData<TaskPartial | null>(keys.partial(id));
      if (current && current.seq < seq) qc.setQueryData(keys.partial(id), null);
    },
    cancel() {
      if (frame !== null && typeof cancelAnimationFrame === "function") cancelAnimationFrame(frame);
      frame = null;
      if (rest !== null) clearTimeout(rest);
      rest = null;
      pending.clear();
    },
  };
}

type PartialBuffer = ReturnType<typeof createPartialBuffer>;

function partialQuery(id: string) {
  return queryOptions<TaskPartial | null>({
    queryKey: keys.partial(id),
    queryFn: () => null,
    enabled: false,
    initialData: null,
    staleTime: Number.POSITIVE_INFINITY,
  });
}

/** Só o transcript precisa receber cada pedaço da resposta. */
export function useTaskPartial(id: string) {
  return useQuery(partialQuery(id)).data;
}

function partialMode(partial: TaskPartial | null): PartialMode {
  return partial?.text ? (partial.thinking ? "thinking" : "writing") : null;
}

export function useTaskPartialMode(id: string) {
  return useQuery({ ...partialQuery(id), select: partialMode }).data;
}

type RecoverConversation = (id: string, through?: number) => void;

function appendEvent(qc: QueryClient, partials: PartialBuffer, event: TaskEvent, recover: RecoverConversation) {
  // A parcial sai e o evento entra numa notificação só: a resposta ao vivo vira o texto gravado no mesmo
  // render, sem um quadro vazio no meio (que recriaria o texto e o animaria de novo).
  notifyManager.batch(() => {
    partials.clear(event.task_id, event.seq);
    const recent = qc.getQueryData<TaskEvent[]>(keys.activity(event.task_id));
    if (recent && event.seq > (recent.at(-1)?.seq ?? 0)) {
      qc.setQueryData(keys.activity(event.task_id), [...recent, event].slice(-ACTIVITY_TAIL));
    }
    const key = keys.events(event.task_id);
    const old = qc.getQueryData<TaskEvent[]>(key);
    const last = old?.at(-1)?.seq ?? 0;
    if (event.seq <= last) return;
    if (event.type === "tool_result" && !event.is_error && old) {
      const call = old.find((e) => e.type === "tool_call" && e.id === event.id);
      if (call && call.type === "tool_call") {
        const tools = qc.getQueryData<ToolsReport>(["task-tools", event.task_id])?.tools;
        publishMcpAppToolResult(event.task_id, call.name, call.input, event.output, tools);
      }
    }
    if (old && event.seq === last + 1) qc.setQueryData(key, [...old, event]);
    else recover(event.task_id, event.seq);
  });
}

async function refreshCodexEdits(qc: QueryClient, id: string) {
  const key = keys.events(id);
  const events = qc.getQueryData<TaskEvent[]>(key);
  if (!events) return;
  const start = events.findLastIndex((event) => event.type === "user_message" || event.type === "delivery" || event.type === "watched");
  const after = start > 0 ? events[start - 1]?.seq : undefined;
  if (!events.slice(Math.max(0, start)).some((event) =>
    event.type === "tool_call" && event.name === "file_change"
    && codexFileChanges(event.input).some((file) => file.added == null || file.removed == null),
  )) return;
  const fetched = await api.events(id, after);
  const counts = new Map(fetched.flatMap((event) =>
    event.type === "tool_call" && event.name === "file_change"
    && codexFileChanges(event.input).some((file) => file.added != null && file.removed != null)
      ? [[event.seq, event] as const] : [],
  ));
  if (counts.size) qc.setQueryData<TaskEvent[]>(key, (current) =>
    current?.map((event) => counts.get(event.seq) ?? event),
  );
}

/** Relê os pedidos da conversa. O de um bot vira aviso, uma vez: ninguém está na conversa dele para ver. */
async function refreshRequests(qc: QueryClient, taskId: string, told: Set<string>) {
  const before = qc.getQueryData<PendingApproval[]>(APPROVALS_KEY);
  await invalidateAssistantActions(qc, taskId);
  const fresh = freshBotRequest(before, qc.getQueryData<PendingApproval[]>(APPROVALS_KEY), taskId);
  if (!fresh || told.has(fresh.action.id)) return;
  told.add(fresh.action.id);
  notifyApproval(fresh.task, fresh.action.summary);
}

function invalidateBusQueries(qc: QueryClient) {
  void qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== "events" });
}

function resync(qc: QueryClient, seqs: Record<string, number>, recover: RecoverConversation) {
  invalidateBusQueries(qc);
  for (const [key, events] of qc.getQueriesData<TaskEvent[]>({ queryKey: ["events"] })) {
    const id = key[1] as string;
    // O daemon só informa as ativas. Uma conversa ausente pode ter terminado durante o atraso.
    if (events || id in seqs || qc.getQueryState(key)?.fetchStatus === "fetching") recover(id, seqs[id]);
  }
}

function contiguous(events: TaskEvent[], last: number) {
  return events.every((event, index) => event.seq === last + index + 1);
}

/** Uma recuperação por conversa, com o maior seq anunciado enquanto o REST está em voo. */
function conversationRecovery(qc: QueryClient, partials: PartialBuffer, disposed: () => boolean): RecoverConversation {
  const pending = new WeakMap<object, { through: number; refresh: boolean }>();
  return (id, through) => {
    const key = keys.events(id);
    const query = qc.getQueryCache().find({ queryKey: key });
    if (!query || disposed()) return;
    const cached = () => qc.getQueryData<TaskEvent[]>(key);
    const current = () => !disposed() && qc.getQueryCache().find({ queryKey: key }) === query;
    const latest = () => cached()?.at(-1)?.seq ?? 0;
    if (through !== undefined && cached() && through <= latest()) return;
    const active = pending.get(query);
    if (active) {
      active.through = Math.max(active.through, through ?? 0);
      active.refresh ||= through === undefined;
      return;
    }
    const recovery = { through: through ?? 0, refresh: through === undefined };
    pending.set(query, recovery);

    const publish = (events: TaskEvent[]) => notifyManager.batch(() => {
      partials.clear(id, events.at(-1)?.seq ?? 0);
      qc.setQueryData(key, events);
    });

    const run = async () => {
      try {
        // Compartilha a primeira leitura com o componente. Depois dela, o cache já tem um cursor.
        if (!cached()) await qc.ensureQueryData(eventsQuery(id));
        while (current() && (recovery.refresh || recovery.through > latest())) {
          const target = recovery.through;
          const after = latest();
          recovery.refresh = false;
          const missing = await api.events(id, after).catch(() => undefined);
          if (!current()) return;
          const have = cached() ?? [];
          const last = have.at(-1)?.seq ?? 0;
          const fresh = missing?.filter((event) => event.seq > last);
          if (fresh && contiguous(fresh, last) && (fresh.at(-1)?.seq ?? last) >= target) {
            if (fresh.length) publish([...have, ...fresh]);
            continue;
          }

          // Se o delta falhar ou vier incompleto, relê a conversa. O WS pode ter avançado enquanto isso.
          const full = await api.events(id);
          if (!current()) return;
          const fullLast = full.at(-1)?.seq ?? 0;
          if (!contiguous(full, 0) || Math.max(fullLast, latest()) < target) throw new Error("Eventos incompletos");
          publish([...full, ...(cached() ?? []).filter((event) => event.seq > fullLast)]);
        }
      } catch {
        // Mantém o prefixo válido e permite nova tentativa ao montar ou receber outro aviso.
        if (current()) void qc.invalidateQueries({ queryKey: key, refetchType: "none" });
      } finally {
        pending.delete(query);
      }
    };
    void run();
  };
}

/**
 * Tarefas cujos eventos este cliente usa: as que têm a conversa (`events`) ou a atividade recente
 * (`activity`) no cache do Query, com tela aberta ou não (o cache precisa continuar em dia até ser
 * descartado). O daemon só manda os `task_event` delas.
 */
function watchedTasks(qc: QueryClient): string[] {
  const ids = new Set<string>();
  for (const query of qc.getQueryCache().getAll()) {
    const [kind, id] = query.queryKey;
    // Uma consulta desligada também está no cache, com o id vazio enquanto não há tarefa.
    if ((kind === "events" || kind === "activity") && typeof id === "string" && id) ids.add(id);
  }
  return [...ids].sort();
}

export type Connection = "connecting" | "online" | "offline";

/** O código com que o daemon se despede quando alguém pediu para ele parar (`routes/ws.rs`). */
const GOING_AWAY = 1001;
/** Depois de o app dizer que o daemon abriu, ou que não deu, quanto a primeira conexão tem para chegar. */
const OPENED_GRACE_MS = 2000;
const OPENING_RETRY_MS = 300;

export function useDaemonSync(): Connection {
  const qc = useQueryClient();
  const [connection, setConnection] = useState<Connection>("connecting");
  useJobTransitions();

  useEffect(() => {
    let ws: WebSocket | null = null;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let attempt = 0;
    let disposed = false;
    let open = false;
    let openingUntil = 0;
    const partials = createPartialBuffer(qc);
    const recover = conversationRecovery(qc, partials, () => disposed);
    // Os pedidos de bots já avisados: dois avisos do daemon seguidos leem a mesma lista.
    const told = new Set<string>();
    // A última lista enviada nesta conexão; `null` força o envio (conexão nova).
    let watched: string | null = null;

    const watch = () => {
      // 1 = OPEN (o número, para valer também com o WebSocket trocado nos testes).
      if (ws?.readyState !== 1) return;
      const tasks = watchedTasks(qc);
      const next = tasks.join(",");
      if (next === watched) return;
      watched = next;
      ws.send(JSON.stringify({ kind: "watch", tasks }));
    };
    const tellPresence = (looking: boolean) => {
      if (ws?.readyState === 1) ws.send(JSON.stringify({ kind: "presence", looking }));
    };
    const presence = watchPresence(tellPresence);
    // Uma conversa entrou no cache ou saiu dele: a lista muda.
    const unwatch = qc.getQueryCache().subscribe((event) => {
      if (event.type !== "added" && event.type !== "removed") return;
      const [kind] = event.query.queryKey;
      if (kind === "events" || kind === "activity") watch();
    });

    const connect = () => {
      retry = undefined;
      const early = takeEarlySocket();
      ws = early?.socket ?? new WebSocket(api.wsUrl(), api.wsProtocols());
      const opened = () => {
        attempt = 0;
        open = true;
        openingUntil = 0;
        daemonProcess.connected();
        watched = null;
        watch();
        tellPresence(presence.looking());
        setConnection("online");
      };
      ws.onopen = () => {
        opened();
        invalidateBusQueries(qc);
      };
      const receive = (msg: MessageEvent<string>) => {
        const bus = JSON.parse(msg.data) as BusMessage;
        if (qc.getQueryData(trafficKey)) {
          qc.setQueryData<Receipt[]>(trafficKey, (old) =>
            [{ kind: bus.kind, at: new Date().toISOString() }, ...(old ?? []).slice(0, 5)]);
        }
        if (bus.kind === "task_updated") {
          const before = qc.getQueryData<Task | null>(keys.task(bus.data.id)) ?? cachedTask(qc, bus.data.id);
          upsertTask(qc, bus.data);
          if (isIdle(bus.data.status)) {
            partials.clear(bus.data.id);
            if (before && !isIdle(before.status) && bus.data.agent === "codex") {
              void refreshCodexEdits(qc, bus.data.id).catch(() => {});
            }
          }
          if (mayCloseRequest(before, bus.data, qc.getQueryData(APPROVALS_KEY))) void qc.invalidateQueries({ queryKey: APPROVALS_KEY });
          // Só avisa a transição que este cliente viu acontecer, não o que já estava parado.
          if (before && !isSettled(before.status)) notifyTaskFinished(bus.data);
          if (before) notifyCostAlert(bus.data, before);
          // O pedido de permissão que este cliente viu abrir (ADR 0028): o agent está parado esperando o usuário.
          if (before && before.waiting !== "permission" && bus.data.waiting === "permission") notifyApproval(bus.data);
          // Uma pergunta que o agent acabou de registrar, sem parar o trabalho.
          if (before && !isIdle(bus.data.status) && !bus.data.parent_id) {
            const known = new Set(openQuestions(before).map((q) => q.number));
            const fresh = openQuestions(bus.data).find((q) => !known.has(q.number));
            if (fresh) notifyApproval(bus.data, fresh.text);
          }
        }
        else if (bus.kind === "task_event") {
          appendEvent(qc, partials, bus.data, recover);
          // A mensagem que entra no meio do turno não muda a tarefa, e a comunicação a mostra.
          if (bus.data.type === "user_message") void qc.invalidateQueries({ queryKey: [COMMS_KEY], predicate: (q) => String(q.queryKey[2]).startsWith("task:") });
        }
        else if (bus.kind === "task_partial") partials.push(bus.data);
        else if (bus.kind === "task_deleted") {
          removeTask(qc, bus.data);
          void qc.invalidateQueries({ queryKey: APPROVALS_KEY });
        }
        // Os avisos aparecem na comunicação das tarefas.
        else if (bus.kind === "task_note") void qc.invalidateQueries({ queryKey: [COMMS_KEY], predicate: (q) => String(q.queryKey[2]).startsWith("task:") });
        else if (bus.kind === "task_watches") void qc.invalidateQueries({ queryKey: keys.watches(bus.data.task_id) });
        else if (bus.kind === "task_commands") void refreshTaskCommands(qc, bus.data.task_id);
        else if (bus.kind === "assistant_actions") void refreshRequests(qc, bus.data.task_id, told);
        else if (bus.kind === "projects_changed") {
          void invalidateProjects(qc);
          void qc.invalidateQueries({ queryKey: ["run-choice"] });
        }
        else if (bus.kind === "presets_changed") {
          void qc.invalidateQueries({ queryKey: keys.presets });
          void qc.invalidateQueries({ queryKey: ["run-choice"] });
        }
        // Criado pela CLI, por um agent ou em outra janela: sem isto, o diálogo e o `@` da conversa não o achariam.
        else if (bus.kind === "bots_changed") {
          void qc.invalidateQueries({ queryKey: keys.bots });
          void qc.invalidateQueries({ queryKey: keys.links });
        }
        else if (bus.kind === "run_defaults_changed") {
          void qc.invalidateQueries({ queryKey: ["run-defaults"] });
          void qc.invalidateQueries({ queryKey: ["run-choice"] });
        }
        else if (bus.kind === "preferences_changed") void qc.invalidateQueries({ queryKey: ["agent-preferences"] });
        else if (bus.kind === "limits_updated") {
          qc.setQueryData<AgentLimits[]>(keys.limits, (list) =>
            list ? upsertLimits(list, bus.data) : list);
        }
        else if (bus.kind === "subtask_limits_changed" || bus.kind === "panels_changed") void qc.invalidateQueries({ queryKey: ["system"], exact: true });
        else if (bus.kind === "sessions_changed") invalidateSessions(qc, bus.data);
        else if (bus.kind === "services_changed") {
          void qc.invalidateQueries({ queryKey: SERVICES_KEY });
          void qc.invalidateQueries({ queryKey: SERVICE_PREFS_KEY });
        }
        else if (bus.kind === "service_suggestions_changed") void invalidateServiceSuggestions(qc, bus.data.project_id);
        else if (bus.kind === "plugins_changed") {
          void qc.invalidateQueries({ queryKey: PLUGINS_KEY, exact: true });
          void qc.invalidateQueries({ queryKey: PLUGIN_USAGE_KEY });
          void qc.invalidateQueries({ queryKey: keys.problems });
          invalidateProviders(qc);
        }
        else if (bus.kind === "packages_changed") {
          void qc.invalidateQueries({ queryKey: PACKAGES_KEY });
          void qc.invalidateQueries({ queryKey: STORE_KEY });
        }
        else if (bus.kind === "workflows_changed") void qc.invalidateQueries({ queryKey: WORKFLOWS_KEY });
        else if (bus.kind === "workflow_run_changed") {
          void qc.invalidateQueries({ queryKey: workflowKeys.allRuns });
          void qc.invalidateQueries({ queryKey: workflowKeys.run(bus.data.run) });
          if (bus.data.notice) notifyWorkflow(bus.data.run, bus.data.notice);
        }
        else if (bus.kind === "job_changed") upsertJob(qc, bus.data);
        else if (bus.kind === "work_watch_changed") {
          applyWorkWatch(qc, bus.data.changes);
          notifyWorkItemChanges(bus.data.changes, (change) => changeText(change, i18next.t));
        }
        else if (bus.kind === "resync" && bus.data) resync(qc, bus.data.seqs, recover);
        // Até onde o log foi gravado antes de o daemon passar a enviar os eventos deste cliente.
        else if (bus.kind === "watching") {
          for (const [id, seq] of Object.entries(bus.data.seqs)) recover(id, seq);
        }
        else invalidateBusQueries(qc);
      };
      ws.onmessage = receive;
      ws.onclose = (event?: CloseEvent) => {
        if (disposed) return;
        // As tentativas que falham também caem aqui: só a conexão que existia diz como o daemon saiu.
        if (open) daemonProcess.lost(event?.code === GOING_AWAY);
        open = false;
        const opening = Date.now() < openingUntil;
        if (!opening) setConnection("offline");
        retry = setTimeout(connect, opening ? OPENING_RETRY_MS : Math.min(1000 * 2 ** attempt++, 10_000));
      };
      // Já aberta pelo `public/boot.js`, antes do primeiro pedido: nada mudou sem passar por ela, e não há o que reler.
      if (early && ws.readyState === 1) {
        opened();
        early.messages.forEach(receive);
      }
    };
    if (tauri()) {
      // O app abre o daemon junto com a janela. Até ele atender, ou o app desistir, não há com quem falar, e o Chromium faz esperar cada vez
      // mais uma conexão que já foi recusada.
      void qc.ensureQueryData(embeddedQuery).catch(() => undefined).then(() => {
        if (disposed) return;
        openingUntil = Date.now() + OPENED_GRACE_MS;
        connect();
      });
    } else connect();
    const stopListening = daemonProcess.onOpened(() => {
      if (retry === undefined) return;
      clearTimeout(retry);
      attempt = 0;
      connect();
    });
    return () => {
      disposed = true;
      stopListening();
      partials.cancel();
      unwatch();
      presence.stop();
      clearTimeout(retry);
      ws?.close();
    };
  }, [qc]);

  return connection;
}
