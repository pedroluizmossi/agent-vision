// Quando avisar e por onde. Cada pergunta avisa uma vez: quem decide é a transição da tarefa (`taskNotices`), e não o estado dela, que chega de
// novo a cada atualização. O conteúdo sai de `lib/notice.ts`.
import i18next from "i18next";
import type { QueryClient } from "@tanstack/react-query";
import { toast } from "@ui-sdk/react/toast";
import { isSettled, type AssistantAction, type Job, type PendingApproval, type Task, type WorkflowNotice, type WorkflowRunItem, type WorkItemChange } from "@/api";
import { openQuestions, questionsForUser, type UserQuestion } from "@/lib/asked-question";
import { APPROVALS_KEY } from "@/lib/assistant";
import { costText, taskCost, taskParts } from "@/lib/cost";
import { keys } from "@/lib/daemon/cache";
import { cachedTask, taskActivityQuery } from "@/lib/daemon/tasks";
import { workflowKeys } from "@/lib/daemon/workflows";
import { dndUntil } from "@/lib/dnd";
import { money } from "@/lib/format";
import {
  askedNow, conversationTarget, endingText, isNotice, noticeSnippet, projectName, questionAside, speaker, type Notice,
} from "@/lib/notice";
import { QUESTION_TOOL, questionsOf } from "@/lib/questions";
import { isConversationShown } from "@/lib/shown-conversation";
import { claimNotice, closeSystemNotice, showSystemNotice, systemNotices } from "@/lib/system-notice";
import { eventsToMessages, openPermission } from "@/lib/transcript";
import { loadUserSettings, type UserSettings } from "@/lib/user-settings";
import { itemNumber } from "@/lib/work-item-sources";
import { noticeText } from "@/lib/workflow-text";
import { OPEN_RUNS, runStatus, WORKFLOW_RUN_META } from "@/lib/workflows";

/** Fim de tarefa que pode gerar aviso. `review`: concluída com a worktree aberta, à espera de merge. */
export type NotifyEvent = "completed" | "failed" | "cancelled" | "review";

/** Como avisar: notificação do sistema, toast no app e/ou bipe. */
export type Delivery = { event: NotifyEvent | "cost" | "approval"; system: boolean; toast: boolean; sound: boolean };

/** Onde o usuário está: janela em foco e se a tela aberta é a da própria tarefa. */
export type ViewState = { focused: boolean; viewing: boolean };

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

/** Decide se e como avisar do fim de uma tarefa. Pura: não lê o DOM nem as configurações salvas. */
export function planNotification(
  task: Pick<Task, "status" | "parent_id">,
  settings: UserSettings,
  view: ViewState,
): Delivery | null {
  if (!settings.notifications) return null;
  const event = taskEvent(task);
  if (!event || !settings[EVENT_SETTING[event]]) return null;
  if (task.parent_id != null && !settings.notifySubtasks) return null;
  // Quem já está olhando a tarefa vê o fim acontecer.
  if (view.focused && view.viewing) return null;
  const channel = settings.notifyChannel;
  const system = channel === "system" || (channel === "both" && !view.focused);
  const inApp = channel === "app" || (channel === "both" && view.focused);
  return { event, system, toast: inApp, sound: settings.notifySound };
}

/** Aviso de exemplo do botão "Testar notificação": ignora filtros e foco, só segue o canal e o som. */
export function planTestNotification(settings: UserSettings): Delivery {
  return {
    event: "completed",
    system: settings.notifyChannel !== "app",
    toast: settings.notifyChannel !== "system",
    sound: settings.notifySound,
  };
}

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

/** Bipe curto e baixo gerado na hora, sem arquivo de áudio. Sem Web Audio (jsdom), não faz nada. */
export function beep() {
  const Context = window.AudioContext
    ?? (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!Context) return;
  try {
    const ctx = new Context();
    const oscillator = ctx.createOscillator();
    const gain = ctx.createGain();
    const end = ctx.currentTime + 0.18;
    oscillator.type = "sine";
    oscillator.frequency.value = 880;
    gain.gain.setValueAtTime(0.06, ctx.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.0001, end);
    oscillator.connect(gain).connect(ctx.destination);
    oscillator.onended = () => void ctx.close().catch(() => {});
    oscillator.start();
    oscillator.stop(end);
  } catch {
    // Sem saída de áudio ou bloqueado pelo navegador: o aviso visual basta.
  }
}

/** Quanto fica na tela o aviso que só informa. O que espera uma resposta fica até ela vir. */
const NOTICE_MS = 5_000;
/** Quantos fins cabem na tela ao mesmo tempo; os seguintes se juntam num aviso só. */
const MAX_ENDINGS = 2;
const MORE_ID = "notice:more";

const toastNotices = (): Notice[] => toast.toasts().flatMap(({ data }) => (isNotice(data) ? [data] : []));

/** O que mostrar no lugar do aviso novo, pelo que já está na tela. */
function merged(notice: Notice): Notice {
  const shown = toastNotices();
  const before = shown.find((other) => other.id === notice.id);
  // A pergunta continua esperando: o que aconteceu depois entra embaixo dela.
  if (before?.ask && !notice.ask) return { ...before, note: `${notice.title}. ${notice.text}` };
  if (before?.ask?.kind === "questions" && notice.ask?.kind === "questions") {
    return { ...notice, ask: { kind: "questions", numbers: [...new Set([...before.ask.numbers, ...notice.ask.numbers])] } };
  }
  if (!notice.ending || before) return notice;
  const more = shown.find((other) => other.id === MORE_ID);
  if (!more && shown.filter((other) => other.ending).length < MAX_ENDINGS) return notice;
  const bundled = { ...more?.bundled, [notice.id]: notice.title };
  const titles = Object.values(bundled);
  return {
    id: MORE_ID, title: i18next.t("notify.more", { count: titles.length }), text: titles.join(" · "), bundled,
    open: { kind: "home" }, at: notice.at,
  };
}

function showToast(event: Delivery["event"], notice: Notice) {
  const shown = merged(notice);
  const show = event === "failed" ? toast.error
    : event === "cancelled" || event === "cost" || event === "approval" ? toast.info
    : toast.success;
  // O leitor de tela ouve o que é novo; o cartão desenha o aviso inteiro (`data`).
  const said = shown.id === notice.id ? notice : shown;
  show([said.title, said.aside].filter(Boolean).join(" · "), {
    id: shown.id, description: said.text, duration: shown.ask ? Infinity : NOTICE_MS, data: shown,
  });
}

/**
 * Entrega o aviso. `event` diz qual acontecimento é, igual em todas as janelas do app: a que está em foco fica com ele, mesmo quando
 * decide não avisar (`delivery` nulo) porque o usuário já está olhando.
 */
function deliver(event: string, delivery: Delivery | null, notice: Notice) {
  const focused = document.hasFocus();
  const mine = delivery?.system || focused ? claimNotice(event, focused) : null;
  if (!delivery) return;
  if (delivery.toast) showToast(delivery.event, notice);
  if (delivery.sound && delivery.toast) beep();
  if (delivery.system) {
    void mine?.then((ok) => {
      if (!ok) return;
      if (delivery.sound && !delivery.toast) beep();
      return showSystemNotice(notice);
    }).catch(() => {});
  }
}

const viewOf = (id: string): ViewState => ({ focused: document.hasFocus(), viewing: isConversationShown(id) });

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
  if (dndUntil()) return;
  const settings = loadUserSettings();
  const mode = settings.costDisplay;
  const after = taskCost(task, mode);
  if (!settings.notifications || !crossedCost(taskCost(before, mode), after, settings.costAlertUsd)) return;
  const channel = settings.notifyChannel;
  const focused = document.hasFocus();
  const delivery: Delivery = {
    event: "cost",
    system: channel === "system" || (channel === "both" && !focused),
    toast: channel === "app" || (channel === "both" && focused),
    sound: settings.notifySound,
  };
  const cost = costText(taskParts(task), mode) ?? money(after ?? 0);
  deliver(`cost:${task.id}:${settings.costAlertUsd}`, delivery, {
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
  if (!event || dndUntil()) return;
  deliver(`end:${task.id}:${task.finished_at}`, planNotification(task, loadUserSettings(), viewOf(task.id)), {
    ...conversationNotice(qc, task),
    title: i18next.t(TITLE_KEY[event], { name: speaker(qc, task) }),
    text: endingText(task),
    status: task.status,
    ending: true,
  });
}

/**
 * Decide se e como avisar que uma tarefa parou num pedido de permissão (ADR 0028). Pura, como
 * `planNotification`; quem está olhando a tarefa já vê o cartão na conversa.
 */
export function planApprovalNotification(settings: UserSettings, view: ViewState): Delivery | null {
  if (!settings.notifications || !settings.notifyApproval) return null;
  if (view.focused && view.viewing) return null;
  const channel = settings.notifyChannel;
  return {
    event: "approval",
    system: channel === "system" || (channel === "both" && !view.focused),
    toast: channel === "app" || (channel === "both" && view.focused),
    sound: settings.notifySound,
  };
}

/** Diz se avisou: quem já olha a conversa não recebe o aviso. */
function notifyQuestion(qc: QueryClient, task: Task, fresh: readonly UserQuestion[], ended: boolean): boolean {
  const { number, asked } = fresh.at(-1)!;
  const base = conversationNotice(qc, task);
  const delivery = planApprovalNotification(loadUserSettings(), viewOf(task.id));
  // O fim do turno é outro acontecimento: a janela em foco já tinha ficado com o da pergunta, sem mostrar nada.
  deliver([`question:${task.id}`, number, ended && task.finished_at].filter(Boolean).join(":"), delivery, {
    ...base,
    title: i18next.t("notify.question", { name: speaker(qc, task) }),
    aside: questionAside(number) ?? base.aside,
    text: noticeSnippet(asked.question),
    status: "waiting",
    ask: { kind: "questions", numbers: fresh.map((q) => q.number) },
    open: conversationTarget(task, number),
  });
  return delivery != null;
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
  if (dndUntil()) return;
  const words = await permissionWords(qc, task);
  // Respondido enquanto o texto chegava.
  if (knownTask(qc, task.id)?.waiting !== "permission") return;
  deliver(`permission:${task.id}:${task.turns}:${words.text}`, planApprovalNotification(loadUserSettings(), viewOf(task.id)), {
    ...conversationNotice(qc, task), id: `permission:${task.id}`, ...words, status: "waiting", ask: { kind: "permission" },
  });
}

/** Avisa do que um bot pediu e espera o clique (ADR 0109). */
export function notifyRequest(qc: QueryClient, task: Task, action: AssistantAction) {
  if (dndUntil()) return;
  deliver(`request:${action.id}`, planApprovalNotification(loadUserSettings(), viewOf(task.id)), {
    ...conversationNotice(qc, task),
    title: i18next.t("notify.request", { name: speaker(qc, task) }),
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
  const stop = qc.getQueryCache().subscribe((event) => {
    if (event.type !== "updated" || event.action.type !== "success") return;
    for (const notice of toastNotices()) if (answered(qc, notice)) toast.dismiss(notice.id);
    for (const notice of systemNotices()) if (answered(qc, notice)) void closeSystemNotice(notice.id);
  });
  return {
    stop,
    /** Só avisa a transição que este cliente viu acontecer, não o que já estava parado. */
    changed(before: Task, task: Task) {
      const ended = !isSettled(before.status) && isSettled(task.status);
      const asked = questionsForUser(task);
      const known = new Set(openQuestions(before).map((q) => q.number));
      const key = (number: number) => `${task.id}#${number}`;
      // A registrada avisa ao aparecer; a do fim do turno, quando ele acaba.
      const fresh = asked.filter(({ number }) => (number == null ? ended : !told.has(key(number)) && (ended || !known.has(number))));
      if (ended && (task.status === "failed" || !asked.length)) notifyTaskFinished(qc, task);
      else if (fresh.length && !dndUntil()) {
        // Com a conversa à vista não houve aviso: se o turno acabar com ela ainda aberta e o usuário longe, ele sai.
        if (notifyQuestion(qc, task, fresh, ended)) for (const { number } of fresh) if (number != null) told.add(key(number));
      }
      notifyCostAlert(qc, task, before);
      if (before.waiting !== "permission" && task.waiting === "permission") void notifyPermission(qc, task);
    },
  };
}

const WORKFLOW_EVENT = { succeeded: "completed", failed: "failed", cancelled: "cancelled" } as const;

/** Decide se e como avisar que uma execução de workflow espera a pessoa ou acabou. Pura, como `planNotification`. */
export function planWorkflowNotification(status: WorkflowNotice["status"], settings: UserSettings, view: ViewState): Delivery | null {
  if (status === "waiting_human") return planApprovalNotification(settings, view);
  if (status === "running") return null;
  return planNotification({ status: WORKFLOW_EVENT[status], parent_id: null }, settings, view);
}

/** Avisa que uma execução espera a resposta da pessoa ou acabou, pelas mesmas escolhas dos avisos de tarefas. */
export function notifyWorkflow(run: string, notice: WorkflowNotice) {
  if (dndUntil()) return;
  const delivery = planWorkflowNotification(notice.status, loadUserSettings(), {
    focused: document.hasFocus(),
    viewing: location.hash.includes(run),
  });
  const waiting = notice.status === "waiting_human";
  deliver(`run:${run}:${notice.status}:${notice.about ?? ""}`, delivery, {
    id: `run:${run}`,
    title: i18next.t(`notify.workflow.${notice.status}`, { name: notice.workflow }),
    text: noticeSnippet(noticeText(i18next.t, notice)),
    status: waiting ? "waiting" : notice.status === "running" ? undefined : WORKFLOW_EVENT[notice.status as keyof typeof WORKFLOW_EVENT],
    ...(waiting ? { ask: { kind: "run" as const, id: run } } : { ending: true }),
    open: { kind: "run", id: run },
    at: Date.now(),
  });
}

/** Dispara um aviso de exemplo com as escolhas do rascunho, ainda não salvas. */
export function notifyTest(settings: UserSettings) {
  deliver(`test:${Date.now()}`, planTestNotification(settings), { id: "test", title: i18next.t("notify.test.title"), text: i18next.t("notify.test.body"), status: "completed", at: Date.now() });
}

/** Resumo do dia no horário escolhido, pelo canal de sempre. Respeita o "não perturbe". */
export function notifySummary(title: string, body: string) {
  if (dndUntil()) return;
  const settings = loadUserSettings();
  const channel = settings.notifyChannel;
  const focused = document.hasFocus();
  deliver("summary", {
    event: "cost",
    system: channel === "system" || (channel === "both" && !focused),
    toast: channel === "app" || (channel === "both" && focused),
    sound: settings.notifySound,
  }, { id: "summary", title, text: body, open: { kind: "home" }, at: Date.now() });
}

/**
 * Decide se e como avisar do fim de um job (decisão 0017). Só concluído ou com falha: quem cancelou
 * já sabe. Pura, como `planNotification`.
 */
export function planJobNotification(job: Pick<Job, "status">, settings: UserSettings, focused: boolean): Delivery | null {
  if (!settings.notifications || !settings.notifyJobs) return null;
  if (job.status !== "done" && job.status !== "failed") return null;
  const channel = settings.notifyChannel;
  return {
    event: job.status === "done" ? "completed" : "failed",
    system: channel === "system" || (channel === "both" && !focused),
    toast: channel === "app" || (channel === "both" && focused),
    sound: settings.notifySound,
  };
}

/** Avisa que um job terminou; `label` é o tipo dele já traduzido e `detail`, o que ele fez. */
export function notifyJobFinished(job: Job, label: string, detail?: string) {
  if (dndUntil()) return;
  const delivery = planJobNotification(job, loadUserSettings(), document.hasFocus());
  const title = i18next.t(job.status === "done" ? "notify.jobDone" : "notify.jobFailed", { job: label });
  const body = [job.subject, job.status === "failed" ? job.error : detail].filter(Boolean).join(" · ");
  deliver(`job:${job.id}`, delivery, {
    id: `job:${job.id}`, title, text: noticeSnippet(body), status: job.status === "failed" ? "failed" : "completed", ending: true,
    open: { kind: "activity" }, at: Date.now(),
  });
}

/** Quantas mudanças viram um aviso cada; acima disso, um aviso só com a contagem. */
const WORK_ITEM_NOTICES = 3;

/**
 * Decide como avisar das mudanças que a vigia viu nos work items. Pura, como `planNotification`; sem
 * mudança ou com o aviso desligado, nada.
 */
export function planWorkItemNotification(changes: readonly WorkItemChange[], settings: UserSettings, focused: boolean): Delivery | null {
  if (changes.length === 0 || !settings.notifications || !settings.notifyWorkItems) return null;
  const channel = settings.notifyChannel;
  return {
    event: "cost",
    system: channel === "system" || (channel === "both" && !focused),
    toast: channel === "app" || (channel === "both" && focused),
    sound: settings.notifySound,
  };
}

/** Avisa o que mudou nos work items; `describe` dá a linha de cada mudança (`lib/work-watch.ts`). */
export function notifyWorkItemChanges(changes: readonly WorkItemChange[], describe: (change: WorkItemChange) => string) {
  if (dndUntil()) return;
  const delivery = planWorkItemNotification(changes, loadUserSettings(), document.hasFocus());
  if (!delivery) return;
  if (changes.length > WORK_ITEM_NOTICES) {
    const items = new Set(changes.map((c) => `${c.provider}:${c.id}`)).size;
    const body = changes.slice(0, WORK_ITEM_NOTICES).map((c) => `${itemNumber(c.provider, c.id)} ${describe(c)}`).join("\n");
    deliver(`items:${changes[0]!.at}`, delivery, { id: "work-items", title: i18next.t("notify.workItems", { count: items }), text: body, open: { kind: "work-items" }, at: Date.now() });
    return;
  }
  for (const change of changes) {
    const { provider, id, url, projects, at, kind, title } = change;
    deliver(`item:${provider}:${id}:${kind}:${at}`, delivery, {
      id: `item:${provider}:${id}`, title: `${itemNumber(provider, id)} ${title}`.slice(0, 120), text: describe(change),
      open: { kind: "work-item", change: { provider, id, url, projects } }, at: Date.now(),
    });
  }
}
