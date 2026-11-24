import i18next from "i18next";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, type Task } from "@/api";
import { loadUserSettings, type UserSettings } from "@/lib/user-settings";

/** Fim de tarefa que pode gerar aviso. `review`: concluída com a worktree aberta, à espera de merge. */
export type NotifyEvent = "completed" | "failed" | "cancelled" | "review";

/** Como avisar: notificação do sistema, toast no app e/ou bipe. */
export type Delivery = { event: NotifyEvent; system: boolean; toast: boolean; sound: boolean };

/** Onde o usuário está: janela em foco e se a tela aberta é a da própria tarefa. */
export type ViewState = { focused: boolean; viewing: boolean };

export function taskEvent(task: Pick<Task, "status" | "worktree">): NotifyEvent | null {
  switch (task.status) {
    case "completed":
      return task.worktree?.state === "active" ? "review" : "completed";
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
  task: Pick<Task, "status" | "worktree" | "parent_id">,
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

// No desktop, o plugin de notificação do Tauri substitui `window.Notification`.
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
      : delivery.event === "cancelled" ? toast.info
      : toast.success;
    show(title, { description: body });
  }
  if (delivery.sound) beep();
}

const TITLE_KEY: Record<NotifyEvent, string> = {
  completed: "notify.completed",
  failed: "notify.failed",
  cancelled: "notify.cancelled",
  review: "notify.review",
};

/** Avisa que a tarefa terminou, conforme as escolhas de Configurações → Notificações. */
export function notifyTaskFinished(task: Task) {
  const delivery = planNotification(task, loadUserSettings(), {
    focused: document.hasFocus(),
    viewing: location.hash.includes(task.id),
  });
  if (!delivery) return;
  const title = i18next.t(TITLE_KEY[delivery.event], { agent: AGENT_LABEL[task.agent] });
  const body = task.role || task.prompt.split("\n", 1)[0].slice(0, 120);
  deliver(delivery, title, body);
}

/** Dispara um aviso de exemplo com as escolhas do rascunho, ainda não salvas. */
export function notifyTest(settings: UserSettings) {
  deliver(planTestNotification(settings), i18next.t("notify.test.title"), i18next.t("notify.test.body"));
}
