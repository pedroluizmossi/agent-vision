// O caminho de todo aviso, e as regras comuns: notificações ligadas, Não perturbe, canal, foco, conversa à vista e som. Cada tipo de aviso
// (`lib/notify.ts`) só diz o que é dele (`NoticeRule`) e o conteúdo. Nada mais neste módulo mostra um aviso: sem passar por `sendNotice`,
// só sai o de teste.
import i18next from "i18next";
import { toast } from "@ui-sdk/react/toast";
import { dndUntil } from "@/lib/dnd";
import { isNotice, type Notice } from "@/lib/notice";
import { claimNotice, showSystemNotice, systemNotices } from "@/lib/system-notice";
import { loadUserSettings, type UserSettings } from "@/lib/user-settings";

/** Fim de tarefa que pode gerar aviso. `review`: concluída com a worktree aberta, à espera de merge. */
export type NotifyEvent = "completed" | "failed" | "cancelled" | "review";

/** Como avisar: notificação do sistema, toast no app e/ou bipe. */
export type Delivery = { event: NotifyEvent | "cost" | "approval"; system: boolean; toast: boolean; sound: boolean };

/** O que é próprio de um tipo de aviso. */
export interface NoticeRule {
  event: Delivery["event"];
  /** As opções deste tipo o deixam sair. */
  on: boolean;
  /** O que ele conta já está na tela. Com a janela em foco, quem olha não precisa dele. */
  inView?: boolean;
}

/** Decide se e como avisar. Pura: não lê o DOM, o Não perturbe nem as configurações salvas. */
export function planDelivery({ event, on, inView }: NoticeRule, settings: UserSettings, focused: boolean): Delivery | null {
  if (!settings.notifications || !on || (focused && inView)) return null;
  const channel = settings.notifyChannel;
  return {
    event,
    system: channel === "system" || (channel === "both" && !focused),
    toast: channel === "app" || (channel === "both" && focused),
    sound: settings.notifySound,
  };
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

export const toastNotices = (): Notice[] => toast.toasts().flatMap(({ data }) => (isNotice(data) ? [data] : []));

/** O pedido de aprovação continua esperando, e cada conversa tem um aviso só: o que não é outro pedido entra embaixo dele. */
function underRequest(before: Notice | undefined, notice: Notice): Notice | null {
  return before?.ask?.kind === "request" && notice.ask?.kind !== "request" ? { ...before, note: `${notice.title}. ${notice.text}` } : null;
}

/** O que mostrar no lugar do aviso novo, pelo que já está na tela. */
function merged(notice: Notice): Notice {
  const shown = toastNotices();
  const before = shown.find((other) => other.id === notice.id);
  const kept = underRequest(before, notice);
  if (kept) return kept;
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
  // O Início não lista as tarefas das outras máquinas.
  const elsewhere = notice.open?.kind === "remote" || more?.open?.kind === "tasks";
  return {
    id: MORE_ID, title: i18next.t("notify.more", { count: titles.length }), text: titles.join(" · "), bundled,
    open: { kind: elsewhere ? "tasks" : "home" }, at: notice.at,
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
 * Entrega o aviso. `key` diz qual acontecimento é, igual em todas as janelas do app: a que está em foco fica com ele, mesmo quando
 * decide não avisar (`delivery` nulo) porque o usuário já está olhando.
 */
function deliver(key: string, delivery: Delivery | null, notice: Notice) {
  const focused = document.hasFocus();
  const mine = delivery?.system || focused ? claimNotice(key, focused) : null;
  if (!delivery) return;
  if (delivery.toast) showToast(delivery.event, notice);
  if (delivery.sound && delivery.toast) beep();
  if (delivery.system) {
    void mine?.then((ok) => {
      if (!ok) return;
      if (delivery.sound && !delivery.toast) beep();
      return showSystemNotice(underRequest(systemNotices().find((other) => other.id === notice.id), notice) ?? notice);
    }).catch(() => {});
  }
}

/** Manda um aviso. `false`: ele não saiu (Não perturbe, conversa à vista ou opção desligada), e o acontecimento segue sem ter sido contado. */
export function sendNotice(key: string, rule: (settings: UserSettings) => NoticeRule, notice: Notice): boolean {
  if (dndUntil()) return false;
  const settings = loadUserSettings();
  const delivery = planDelivery(rule(settings), settings, document.hasFocus());
  deliver(key, delivery, notice);
  return delivery != null;
}

/** O aviso de exemplo, com as escolhas ainda não salvas. É o único que o Não perturbe não cala: quem clicou quer vê-lo. */
export function sendTestNotice(settings: UserSettings, notice: Notice) {
  deliver(`test:${Date.now()}`, planTestNotification(settings), notice);
}
