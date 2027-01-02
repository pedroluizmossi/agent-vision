// Quando avisar e por onde. Cada pergunta avisa uma vez: quem decide é a transição da tarefa (`taskNotices`), e não o estado dela, que chega de
// novo a cada atualização. Aqui fica o que é de cada tipo de aviso: a opção que o liga (as funções `*Rule`) e o conteúdo, montado com
// `lib/notice.ts`. O que vale para todos (Não perturbe, canal, foco, som) está em `lib/notice-delivery.ts`, que os entrega.
import i18next from "i18next";
import type { QueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { isSettled, succeeded, type AssistantAction, type Job, type PendingApproval, type RemoteTask, type Task, type WorkflowNotice, type WorkflowRunItem, type WorkItemChange } from "@/api";
import { openQuestions, questionsForUser, type UserQuestion } from "@/lib/asked-question";
import { APPROVALS_KEY, invalidateAssistantActions, userRequests } from "@/lib/assistant";
import { costText, taskCost, taskParts } from "@/lib/cost";
import { keys, remoteKeys } from "@/lib/daemon/cache";
import { cachedTask, taskActivityQuery } from "@/lib/daemon/tasks";
import { workflowKeys } from "@/lib/daemon/workflows";
import { money } from "@/lib/format";
import { remoteStep, taskOf } from "@/lib/remote-tasks";
import {
  askedNow, conversationName, conversationTarget, endingText, noticeSnippet, projectName, questionAside, speaker, type Notice,
} from "@/lib/notice";
import { sendNotice, sendTestNotice, toastNotices, type NoticeRule, type NotifyEvent } from "@/lib/notice-delivery";
import { QUESTION_TOOL, questionsOf } from "@/lib/questions";
import { isConversationShown } from "@/lib/shown-conversation";
import { closeSystemNotice, systemNotices } from "@/lib/system-notice";
import { eventsToMessages, openPermission } from "@/lib/transcript";
import { loadUserSettings, type UserSettings } from "@/lib/user-settings";
import { itemNumber } from "@/lib/work-item-sources";
import { noticeText } from "@/lib/workflow-text";
import { OPEN_RUNS, runStatus, WORKFLOW_RUN_META } from "@/lib/workflows";

export function taskEvent(task: Pick<Task, "status">): NotifyEvent | null {
  switch (task.status) {
    case "review":
    case "completed":
    case "failed":
    case "cancelled":
      return task.status;
    default:
      return null;
  }
}

const EVENT_SETTING = {
  completed: "notifyCompleted",
  failed: "notifyFailed",
  cancelled: "notifyCancelled",
  review: "notifyReview",
} as const satisfies Record<NotifyEvent, keyof UserSettings>;

/** O fim de uma tarefa: a opção do estado em que ela parou e, nas delegadas, a das subtarefas. */
export function endingRule(task: Pick<Task, "status" | "parent_id">, settings: UserSettings, inView = false): NoticeRule {
  const event = taskEvent(task);
  const on = !!event && settings[EVENT_SETTING[event]] && (task.parent_id == null || settings.notifySubtasks);
  return { event: event ?? "completed", on, inView };
}

/** O que espera o usuário: uma pergunta, uma permissão (ADR 0028), um pedido de aprovação ou um passo de workflow. */
export const waitingRule = (settings: UserSettings, inView = false): NoticeRule => ({ event: "approval", on: settings.notifyApproval, inView });

/** Permissão de notificação do sistema; `unsupported` quando o ambiente não tem notificação. */
export type SystemPermission = NotificationPermission | "unsupported";

// No desktop, o plugin de notificação do Tauri substitui `window.Notification`: as duas funções abaixo e o
// aviso de verdade passam pelo mesmo objeto, no navegador e no app.
export function systemPermission(): SystemPermission {
  return typeof window !== "undefined" && "Notification" in window ? Notification.permission : "unsupported";
}

/** Pede a permissão do sistema. Só por um clique do usuário: o navegador ignora o pedido fora de um gesto. */
export async function requestSystemPermission(): Promise<SystemPermission> {
  if (systemPermission() === "unsupported") return "unsupported";
  try {
    return await Notification.requestPermission();
  } catch {
    return systemPermission();
  }
}

/** Uma conversa tem um aviso por vez, menos o do custo e o da permissão: eles não tomam o lugar de outro que ainda vale. */
const conversationNotice = (qc: QueryClient, task: Task): Pick<Notice, "id" | "aside" | "task" | "open" | "at"> =>
  ({ id: `task:${task.id}`, aside: projectName(qc, task), task, open: conversationTarget(task), at: Date.now() });

const TITLE_KEY: Record<NotifyEvent, string> = {
  completed: "notify.completed",
  failed: "notify.failed",
  cancelled: "notify.cancelled",
  review: "notify.review",
};

/** O custo da tarefa passou do limite nesta atualização (não avisa de novo depois). */
export function crossedCost(before: number | null | undefined, after: number | null | undefined, limit: number | null): boolean {
  if (limit == null || after == null) return false;
  return (before ?? 0) < limit && after >= limit;
}

/**
 * Avisa que uma tarefa passou do custo configurado, pelo mesmo canal dos outros avisos. `before` é a
 * tarefa antes da atualização; o custo comparado é o custo mostrado (ver `lib/cost.ts`).
 */
export function notifyCostAlert(qc: QueryClient, task: Task, before: Pick<Task, "cost_usd" | "api_equivalent_usd">) {
  const settings = loadUserSettings();
  const mode = settings.costDisplay;
  const after = taskCost(task, mode);
  if (!crossedCost(taskCost(before, mode), after, settings.costAlertUsd)) return;
  const cost = costText(taskParts(task), mode) ?? money(after ?? 0);
  sendNotice(`cost:${task.id}:${settings.costAlertUsd}`, () => ({ event: "cost", on: true }), {
    ...conversationNotice(qc, task),
    id: `cost:${task.id}`,
    title: i18next.t("notify.cost", { name: speaker(qc, task), cost }),
    text: i18next.t("notify.costText", { limit: money(settings.costAlertUsd ?? 0) }),
  });
}

/** Avisa que a tarefa terminou, conforme as escolhas de Configurações → Notificações. */
export function notifyTaskFinished(qc: QueryClient, task: Task) {
  // O fim de um passo não é notícia: quem avisa é a execução do workflow, uma vez só (`notifyWorkflow`).
  if (task.meta?.[WORKFLOW_RUN_META]) return;
  const event = taskEvent(task);
  if (!event) return;
  sendNotice(`end:${task.id}:${task.finished_at}`, (settings) => endingRule(task, settings, isConversationShown(task.id)), {
    ...conversationNotice(qc, task),
    title: i18next.t(TITLE_KEY[event], { name: speaker(qc, task) }),
    text: endingText(task),
    status: task.status,
    ending: true,
  });
}

function notifyQuestion(qc: QueryClient, task: Task, fresh: readonly UserQuestion[], ended: boolean): boolean {
  const { number, asked } = fresh.at(-1)!;
  const base = conversationNotice(qc, task);
  // O fim do turno é outro acontecimento: a janela em foco já tinha ficado com o da pergunta, sem mostrar nada.
  const key = [`question:${task.id}`, number, ended && task.finished_at].filter(Boolean).join(":");
  return sendNotice(key, (settings) => waitingRule(settings, isConversationShown(task.id)), {
    ...base,
    title: i18next.t("notify.question", { name: speaker(qc, task) }),
    aside: questionAside(number) ?? base.aside,
    text: noticeSnippet(asked.question),
    status: "waiting",
    ask: { kind: "questions", numbers: fresh.map((q) => q.number) },
    open: conversationTarget(task, number),
  });
}

/** Quanto esperar pelo texto do pedido antes de avisar sem ele. */
const REQUEST_TEXT_MS = 2_000;

/** O que o agent parado no meio do turno quer. O comando em si fica na conversa: ele pode levar uma senha. */
async function permissionWords(qc: QueryClient, task: Task): Promise<Pick<Notice, "title" | "text">> {
  const name = speaker(qc, task);
  const events = await Promise.race([
    qc.fetchQuery(taskActivityQuery(task.id)).catch(() => null),
    new Promise<null>((resolve) => setTimeout(() => resolve(null), REQUEST_TEXT_MS)),
  ]);
  const entry = events && openPermission(eventsToMessages(task, events));
  const question = entry?.tool === QUESTION_TOOL && questionsOf(entry.input)?.[0]?.question;
  if (question) return { title: i18next.t("notify.question", { name }), text: noticeSnippet(question) };
  return { title: i18next.t("notify.permission", { name }), text: entry ? i18next.t("permission.title", { tool: entry.tool }) : i18next.t("notify.permissionText") };
}

/** Avisa que o agent parou no meio do turno, à espera de uma permissão ou de uma resposta (ADR 0028). */
async function notifyPermission(qc: QueryClient, task: Task) {
  const words = await permissionWords(qc, task);
  // Respondido enquanto o texto chegava.
  if (knownTask(qc, task.id)?.waiting !== "permission") return;
  sendNotice(`permission:${task.id}:${task.turns}:${words.text}`, (settings) => waitingRule(settings, isConversationShown(task.id)), {
    ...conversationNotice(qc, task), id: `permission:${task.id}`, ...words, status: "waiting", ask: { kind: "permission" },
  });
}

/**
 * Avisa do que um bot (ADR 0109) ou o Assistente pediu e espera o clique. `task` é a conversa que mostra o pedido: a do
 * `@assistente` aparece em quem o chamou, mas quem pede é ele. `ended`: o fim do turno, quando o aviso não saiu antes.
 */
export function notifyRequest(qc: QueryClient, task: Task, action: AssistantAction, ended?: string | null): boolean {
  const name = action.task_id === task.id ? speaker(qc, task) : i18next.t("help.title");
  return sendNotice([`request:${action.id}`, ended].filter(Boolean).join(":"), (settings) => waitingRule(settings, isConversationShown(task.id) || isConversationShown(action.task_id)), {
    ...conversationNotice(qc, task),
    title: i18next.t("notify.request", { name }),
    text: noticeSnippet(action.summary),
    status: "waiting",
    ask: { kind: "request", action },
  });
}

/** A tarefa como o cache a conhece; `null` quando foi apagada. */
export function knownTask(qc: QueryClient, id: string): Task | null | undefined {
  const own = qc.getQueryData<Task | null>(keys.task(id));
  return own !== undefined ? own : cachedTask(qc, id) ?? qc.getQueryData<Task[]>(keys.chats)?.find((task) => task.id === id);
}

/** O que o aviso esperava já aconteceu, aqui ou em outro lugar: ele sai sozinho. */
function answered(qc: QueryClient, { ask, task, at }: Notice): boolean {
  const now = task && knownTask(qc, task.id);
  if (now === null) return true;
  if (!ask) return false;
  switch (ask.kind) {
    case "questions":
      return !!now && (now.closed_at != null || !askedNow(now, ask.numbers));
    case "permission":
      return !!now && now.waiting !== "permission";
    case "request": {
      const list = qc.getQueryData<PendingApproval[]>(APPROVALS_KEY);
      return !!list && !list.some(({ actions }) => actions.some((action) => action.id === ask.action.id));
    }
    case "remote": {
      const list = qc.getQueryData<RemoteTask[]>(remoteKeys.tasks);
      const asking = list?.find((remote) => remote.id === ask.id)?.task;
      return !!list && !(asking && waitsUser(asking));
    }
    case "run": {
      const runs = qc.getQueryState<WorkflowRunItem[]>(workflowKeys.runs(OPEN_RUNS));
      // A lista de antes do aviso ainda não sabe que a execução parou.
      if (!runs?.data || runs.dataUpdatedAt <= at) return false;
      const run = runs.data.find((item) => item.id === ask.id);
      return !run || runStatus(run) !== "waiting_human";
    }
  }
}

/** Os avisos das tarefas nesta conexão com o daemon: o que mudou de uma atualização para a outra, e o que já foi respondido. */
export function taskNotices(qc: QueryClient) {
  // As perguntas registradas já avisadas. Depois de reconectar, o cache pode não ter a pergunta que o usuário já viu.
  const told = new Set<string>();
  // Os pedidos de aprovação que apareceram nesta conexão: em que turno, e se o aviso saiu: o Não perturbe pode tê-lo calado, ou a conversa estava à vista.
  const requests = new Map<string, { turn?: number; told: boolean }>();
  const readings = new Map<string, Promise<unknown>>();
  const open = (taskId: string) => userRequests(qc.getQueryData<PendingApproval[]>(APPROVALS_KEY), taskId);
  /** O fim do turno que deixou um pedido não avisa por cima dele: o que espera o usuário é o pedido. */
  const finished = (task: Task) => {
    const waiting = open(task.id).filter(({ action }) => requests.get(action.id)?.turn === task.turns);
    if (!succeeded(task.status) || !waiting.length || !loadUserSettings().notifyApproval) return notifyTaskFinished(qc, task);
    for (const { task: shown, action } of waiting) {
      const request = requests.get(action.id)!;
      request.told ||= notifyRequest(qc, shown, action, task.finished_at);
    }
  };
  const stop = qc.getQueryCache().subscribe((event) => {
    if (event.type !== "updated" || event.action.type !== "success") return;
    for (const notice of toastNotices()) if (answered(qc, notice)) toast.dismiss(notice.id);
    for (const notice of systemNotices()) if (answered(qc, notice)) void closeSystemNotice(notice.id);
  });
  return {
    stop,
    /** Os pedidos da conversa mudaram: relê a lista e avisa de cada um que apareceu, uma vez. */
    async requested(taskId: string) {
      const before = qc.getQueryData<PendingApproval[]>(APPROVALS_KEY);
      const reading = invalidateAssistantActions(qc, taskId);
      readings.set(taskId, reading);
      await reading;
      if (readings.get(taskId) === reading) readings.delete(taskId);
      // Sem a lista de antes, não dá para saber o que é novo.
      if (!before) return;
      const known = new Set(before.flatMap(({ actions }) => actions.map((action) => action.id)));
      for (const { task, action } of open(taskId)) {
        if (known.has(action.id) || requests.has(action.id)) continue;
        requests.set(action.id, { turn: knownTask(qc, taskId)?.turns, told: notifyRequest(qc, task, action) });
      }
    },
    /** Só avisa a transição que este cliente viu acontecer, não o que já estava parado. */
    changed(before: Task, task: Task) {
      const ended = !isSettled(before.status) && isSettled(task.status);
      const asked = questionsForUser(task);
      const known = new Set(openQuestions(before).map((q) => q.number));
      const key = (number: number) => `${task.id}#${number}`;
      // A registrada avisa ao aparecer; a do fim do turno, quando ele acaba.
      const fresh = asked.filter(({ number }) => (number == null ? ended : !told.has(key(number)) && (ended || !known.has(number))));
      if (ended && (task.status === "failed" || !asked.length)) {
        // A lista dos pedidos ainda está chegando: só depois dela se sabe se o turno deixou algum.
        const reading = readings.get(task.id);
        if (reading) void reading.then(() => finished(task));
        else finished(task);
      } else if (fresh.length && notifyQuestion(qc, task, fresh, ended)) {
        for (const { number } of fresh) if (number != null) told.add(key(number));
      }
      notifyCostAlert(qc, task, before);
      if (before.waiting !== "permission" && task.waiting === "permission") void notifyPermission(qc, task);
    },
  };
}

const waitsUser = (task: Task) => task.waiting === "permission" || questionsForUser(task).length > 0;

/**
 * O que mudou numa tarefa de outra máquina, com o nome dela e pelas mesmas opções das locais. Como nelas, só avisa a transição que este
 * cliente viu: o que já estava assim ao abrir ou reconectar não é notícia. `told`: os que já saíram, para um estado repetido pela
 * sincronização não avisar de novo.
 */
export function notifyRemote(before: RemoteTask, now: RemoteTask, told: Set<string>) {
  const old = before.task;
  const task = now.task;
  const name = conversationName(taskOf(now));
  const inView = isConversationShown(now.id);
  const tell = (key: string, rule: (settings: UserSettings) => NoticeRule, notice: Pick<Notice, "title" | "text" | "status" | "ask" | "ending">) => {
    if (told.has(key)) return;
    told.add(key);
    sendNotice(key, rule, {
      id: `remote:${now.id}`, aside: `${now.machine_name} · ${now.project_name}`, open: { kind: "remote", machine: now.machine_id, id: now.id }, at: Date.now(), ...notice,
    });
  };
  // Como nas daqui, o fim de um passo não é notícia: quem avisa é a execução do workflow.
  const isStep = !!remoteStep(now);
  if (!isStep && now.delivery === "rejected" && before.delivery !== "rejected") {
    tell(`remote-rejected:${now.id}`, (settings) => endingRule({ status: "failed", parent_id: null }, settings, inView), {
      title: i18next.t("notify.remoteRejected", { name }), text: noticeSnippet(now.error ?? ""), status: "failed", ending: true,
    });
  }
  if (!task) return;
  const ended = !(old && isSettled(old.status)) && isSettled(task.status);
  const known = new Set(old ? openQuestions(old).map((q) => q.number) : []);
  const fresh = questionsForUser(task).filter(({ number }) => (number == null ? ended : !known.has(number))).at(-1);
  const waiting = { status: "waiting" as const, ask: { kind: "remote" as const, id: now.id } };
  if (fresh && task.status !== "failed") {
    tell(`remote-question:${now.id}:${fresh.number ?? task.finished_at}`, (settings) => waitingRule(settings, inView), {
      ...waiting, title: i18next.t("notify.question", { name }), text: noticeSnippet(fresh.asked.question),
    });
  } else if (!isStep && ended && (task.status === "failed" || !waitsUser(task))) {
    tell(`remote-end:${now.id}:${task.finished_at}`, (settings) => endingRule(task, settings, inView), {
      title: i18next.t(TITLE_KEY[taskEvent(task)!], { name }), text: endingText(task), status: task.status, ending: true,
    });
  }
  if (task.waiting === "permission" && old?.waiting !== "permission") {
    tell(`remote-permission:${now.id}:${task.turns}:${now.last_seq}`, (settings) => waitingRule(settings, inView), {
      ...waiting, title: i18next.t("notify.permission", { name }), text: i18next.t("notify.permissionText"),
    });
  }
}

const WORKFLOW_EVENT = { succeeded: "completed", failed: "failed", cancelled: "cancelled" } as const;

/** Avisa que uma execução espera a resposta da pessoa ou acabou, pelas mesmas escolhas dos avisos de tarefas. */
export function notifyWorkflow(run: string, notice: WorkflowNotice) {
  if (notice.status === "running") return;
  const waiting = notice.status === "waiting_human";
  const status = notice.status === "waiting_human" ? "waiting" : WORKFLOW_EVENT[notice.status];
  const inView = location.hash.includes(run);
  sendNotice(`run:${run}:${notice.status}:${notice.about ?? ""}`, (settings) =>
    (status === "waiting" ? waitingRule(settings, inView) : endingRule({ status, parent_id: null }, settings, inView)), {
    id: `run:${run}`,
    title: i18next.t(`notify.workflow.${notice.status}`, { name: notice.workflow }),
    text: noticeSnippet(noticeText(i18next.t, notice)),
    status,
    ...(waiting ? { ask: { kind: "run" as const, id: run } } : { ending: true }),
    open: { kind: "run", id: run },
    at: Date.now(),
  });
}

/** Dispara um aviso de exemplo com as escolhas do rascunho, ainda não salvas. */
export function notifyTest(settings: UserSettings) {
  sendTestNotice(settings, { id: "test", title: i18next.t("notify.test.title"), text: i18next.t("notify.test.body"), status: "completed", at: Date.now() });
}

/** Resumo do dia no horário escolhido. Quem o liga é o horário (`lib/summary-reminder.ts`). */
export function notifySummary(title: string, body: string) {
  sendNotice("summary", () => ({ event: "cost", on: true }), { id: "summary", title, text: body, open: { kind: "home" }, at: Date.now() });
}

/** O fim de um job (decisão 0017). Só concluído ou com falha: quem cancelou já sabe. */
export const jobRule = (job: Pick<Job, "status">, settings: UserSettings): NoticeRule => ({
  event: job.status === "done" ? "completed" : "failed",
  on: settings.notifyJobs && (job.status === "done" || job.status === "failed"),
});

/** Avisa que um job terminou; `label` é o tipo dele já traduzido e `detail`, o que ele fez. */
export function notifyJobFinished(job: Job, label: string, detail?: string) {
  const title = i18next.t(job.status === "done" ? "notify.jobDone" : "notify.jobFailed", { job: label });
  const body = [job.subject, job.status === "failed" ? job.error : detail].filter(Boolean).join(" · ");
  sendNotice(`job:${job.id}`, (settings) => jobRule(job, settings), {
    id: `job:${job.id}`, title, text: noticeSnippet(body), status: job.status === "failed" ? "failed" : "completed", ending: true,
    open: { kind: "activity" }, at: Date.now(),
  });
}

/** Quantas mudanças viram um aviso cada; acima disso, um aviso só com a contagem. */
const WORK_ITEM_NOTICES = 3;

/** As mudanças que a vigia viu nos work items. */
export const workItemRule = (settings: UserSettings): NoticeRule => ({ event: "cost", on: settings.notifyWorkItems });

/** Avisa o que mudou nos work items; `describe` dá a linha de cada mudança (`lib/work-watch.ts`). */
export function notifyWorkItemChanges(changes: readonly WorkItemChange[], describe: (change: WorkItemChange) => string) {
  if (changes.length > WORK_ITEM_NOTICES) {
    const items = new Set(changes.map((c) => `${c.provider}:${c.id}`)).size;
    const body = changes.slice(0, WORK_ITEM_NOTICES).map((c) => `${itemNumber(c.provider, c.id)} ${describe(c)}`).join("\n");
    sendNotice(`items:${changes[0]!.at}`, workItemRule, { id: "work-items", title: i18next.t("notify.workItems", { count: items }), text: body, open: { kind: "work-items" }, at: Date.now() });
    return;
  }
  for (const change of changes) {
    const { provider, id, url, projects, at, kind, title } = change;
    sendNotice(`item:${provider}:${id}:${kind}:${at}`, workItemRule, {
      id: `item:${provider}:${id}`, title: `${itemNumber(provider, id)} ${title}`.slice(0, 120), text: describe(change),
      open: { kind: "work-item", change: { provider, id, url, projects } }, at: Date.now(),
    });
  }
}
