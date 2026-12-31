import { speak } from "@/lib/voice/speech";
import i18next from "i18next";
import { costText, taskCost, taskParts } from "@/lib/cost";
import { questionText } from "@/lib/asked-question";
import { dndUntil } from "@/lib/dnd";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, type Job, type Task, type WorkflowNotice, type WorkItemChange } from "@/api";
import { money } from "@/lib/format";
import { isConversationShown } from "@/lib/shown-conversation";
import { loadUserSettings, type UserSettings } from "@/lib/user-settings";
import { itemNumber } from "@/lib/work-item-sources";
import { noticeText } from "@/lib/workflow-text";
import { WORKFLOW_RUN_META } from "@/lib/workflows";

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

async function systemNotification(title: string, body: string) {
  if (!("Notification" in window)) return;
  if (Notification.permission === "default") await Notification.requestPermission();
  if (Notification.permission === "granted") new Notification(title, { body });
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

function deliver(delivery: Delivery, title: string, body: string) {
  if (delivery.system) void systemNotification(title, body).catch(() => {});
  if (delivery.toast) {
    const show = delivery.event === "failed" ? toast.error
      : delivery.event === "cancelled" || delivery.event === "cost" || delivery.event === "approval" ? toast.info
      : toast.success;
    show(title, { description: body });
  }
  const read = loadUserSettings().voiceNotify && !document.querySelector("[data-voice-active]") && speak(title, i18next.language);
  if (!read && delivery.sound) beep();
}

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

/** Como o aviso chama a tarefa: o nome que o usuário deu, a função ou a primeira linha do pedido. */
const noticeName = (task: Task) => (task.title?.trim() || task.role || task.prompt.split("\n", 1)[0]!).slice(0, 120);

/**
 * Avisa que uma tarefa passou do custo configurado, pelo mesmo canal dos outros avisos. `before` é a
 * tarefa antes da atualização; o custo comparado é o custo mostrado (ver `lib/cost.ts`).
 */
export function notifyCostAlert(task: Task, before: Pick<Task, "cost_usd" | "api_equivalent_usd">) {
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
  const title = i18next.t("notify.cost", { agent: AGENT_LABEL[task.agent], cost: costText(taskParts(task), mode) ?? money(after ?? 0) });
  deliver(delivery, title, noticeName(task));
}

/** Avisa que a tarefa terminou, conforme as escolhas de Configurações → Notificações. */
export function notifyTaskFinished(task: Task) {
  // Terminou o turno perguntando ao usuário: o aviso é o da pergunta, com o texto dela.
  const asked = questionText(task);
  if (asked) return notifyApproval(task, asked);
  // O fim de um passo não é notícia: quem avisa é a execução do workflow, uma vez só (`notifyWorkflow`).
  if (task.meta?.[WORKFLOW_RUN_META]) return;
  if (dndUntil()) return;
  const delivery = planNotification(task, loadUserSettings(), {
    focused: document.hasFocus(),
    viewing: isConversationShown(task.id),
  });
  if (!delivery) return;
  const title = i18next.t(TITLE_KEY[delivery.event as NotifyEvent], { agent: AGENT_LABEL[task.agent] });
  const what = noticeName(task);
  const body = task.status === "failed" && task.failure ? `${i18next.t(`failure.${task.failure}.title`)} ${what}` : what;
  deliver(delivery, title, body);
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

/** Avisa que o agent espera a resposta do usuário, conforme Configurações → Notificações. */
export function notifyApproval(task: Task, question?: string) {
  if (dndUntil()) return;
  const delivery = planApprovalNotification(loadUserSettings(), {
    focused: document.hasFocus(),
    viewing: isConversationShown(task.id),
  });
  if (!delivery) return;
  const body = question?.slice(0, 200) || noticeName(task);
  // Quem espera é o bot que a pessoa cadastrou, e não a CLI dele.
  deliver(delivery, i18next.t("notify.approval", { agent: task.meta?.["bot.name"] || AGENT_LABEL[task.agent] }), body);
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
  if (delivery) deliver(delivery, i18next.t(`notify.workflow.${notice.status}`, { name: notice.workflow }), noticeText(i18next.t, notice));
}

/** Dispara um aviso de exemplo com as escolhas do rascunho, ainda não salvas. */
export function notifyTest(settings: UserSettings) {
  deliver(planTestNotification(settings), i18next.t("notify.test.title"), i18next.t("notify.test.body"));
}

/** Resumo do dia no horário escolhido, pelo canal de sempre. Respeita o "não perturbe". */
export function notifySummary(title: string, body: string) {
  if (dndUntil()) return;
  const settings = loadUserSettings();
  const channel = settings.notifyChannel;
  const focused = document.hasFocus();
  deliver({
    event: "cost",
    system: channel === "system" || (channel === "both" && !focused),
    toast: channel === "app" || (channel === "both" && focused),
    sound: settings.notifySound,
  }, title, body);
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
  if (!delivery) return;
  const title = i18next.t(job.status === "done" ? "notify.jobDone" : "notify.jobFailed", { job: label });
  const body = [job.subject, job.status === "failed" ? job.error : detail].filter(Boolean).join(" · ");
  deliver(delivery, title, body);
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
    deliver(delivery, i18next.t("notify.workItems", { count: items }), body);
    return;
  }
  for (const change of changes) {
    deliver(delivery, `${itemNumber(change.provider, change.id)} ${change.title}`.slice(0, 120), describe(change));
  }
}
