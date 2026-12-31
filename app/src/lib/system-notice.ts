// A notificação do sistema: a do navegador, ou a do shell desktop pelo `tauri-plugin-notification`. No desktop o `Notification` da página
// é só um atalho do plugin, sem clique: por isso o app fala com ele direto. O plugin conta o clique (`tap`) no Linux, no Windows (só com
// o aviso à vista, não na central) e no macOS; tirar um aviso da tela, só no Linux.
import type { Notice, NoticeTarget } from "@/lib/notice";
import { tauri } from "@/lib/tauri";

/** Os que o sistema ainda pode estar mostrando, para sair quando a pergunta é respondida em outro lugar. */
const shown = new Map<string, { notice: Notice; close: () => unknown }>();
const MAX_SHOWN = 50;

let clicked: ((target: NoticeTarget) => void) | null = null;

export const systemNotices = (): Notice[] => [...shown.values()].map(({ notice }) => notice);

export async function closeSystemNotice(id: string) {
  const old = shown.get(id);
  shown.delete(id);
  await old?.close();
}

/** O plugin pede um número de 32 bits, e o mesmo aviso precisa ter sempre o mesmo. */
function numberOf(id: string): number {
  let hash = 0;
  for (let i = 0; i < id.length; i++) hash = (Math.imul(hash, 31) + id.charCodeAt(i)) | 0;
  return hash;
}

/** No Linux, o corpo aceita marcação (`<b>`, `<a>`, `<img>`), e o plugin o manda como veio: o texto do agent viraria link ou sumiria. */
const escapeMarkup = (text: string) => text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

export async function showSystemNotice(notice: Notice) {
  if (!("Notification" in window)) return;
  if (Notification.permission === "default") await Notification.requestPermission();
  if (Notification.permission !== "granted") return;
  const title = [notice.title, notice.aside].filter(Boolean).join(" · ");
  const body = [notice.text, notice.note].filter(Boolean).join("\n");
  // O aviso da mesma conversa troca o anterior.
  await closeSystemNotice(notice.id);
  const desktop = tauri();
  let close: () => unknown;
  if (desktop) {
    const id = numberOf(notice.id);
    // Só o servidor que interpreta marcação precisa do escape: nos outros, e no Windows, apareceria `&lt;`.
    const markup = await desktop.core.invoke<boolean>("notice_markup").catch(() => false);
    await desktop.core.invoke("plugin:notification|notify", { options: { id, title, body: markup ? escapeMarkup(body) : body, extra: notice.open ? { target: notice.open } : {} } });
    close = () => desktop.core.invoke("close_notice", { id }).catch(() => {});
  } else {
    // Com a mesma `tag`, duas janelas do app no navegador mostram um aviso só.
    const shownNow = new Notification(title, { body, tag: notice.id });
    shownNow.onclick = () => {
      window.focus();
      shownNow.close();
      shown.delete(notice.id);
      if (notice.open) clicked?.(notice.open);
    };
    close = () => shownNow.close();
  }
  if (shown.size >= MAX_SHOWN) shown.delete(shown.keys().next().value!);
  shown.set(notice.id, { notice, close });
}

type Performed = { actionId?: string; notification?: { extra?: { target?: NoticeTarget } } };

/** O clique na notificação do sistema traz a janela para a frente, mesmo minimizada ou na bandeja, e abre a tela do aviso. */
export function onSystemNoticeClick(open: (target: NoticeTarget) => void): () => void {
  clicked = open;
  const desktop = tauri();
  let stopped = false;
  let unregister: (() => void) | undefined;
  // O plugin só conta o clique das notificações mostradas depois deste registro.
  void desktop?.core.addPluginListener?.<Performed>("notification", "actionPerformed", ({ actionId, notification }) => {
    if (actionId !== "tap") return;
    void desktop.core.invoke("show_window").catch(() => {});
    if (notification?.extra?.target) open(notification.extra.target);
  }).then((listener) => {
    unregister = () => void listener.unregister().catch(() => {});
    if (stopped) unregister();
  }, () => {});
  return () => {
    stopped = true;
    if (clicked === open) clicked = null;
    unregister?.();
  };
}

const CLAIM_MS = 5_000;
/** A folga da janela sem foco: a que está em foco, se houver, fica com o aviso. */
const YIELD_MS = 150;

/**
 * Cada janela do app no navegador ouve o daemon, e o mesmo acontecimento viraria um aviso em cada uma. A primeira que o reserva é a
 * que avisa. No desktop só há uma janela.
 */
export function claimNotice(event: string, focused: boolean): Promise<boolean> {
  const locks = tauri() ? undefined : navigator.locks;
  if (!locks) return Promise.resolve(true);
  return new Promise((resolve) => {
    const claim = () => void locks.request(`av-notice:${event}`, { ifAvailable: true }, async (lock) => {
      resolve(!!lock);
      if (lock) await new Promise((done) => setTimeout(done, CLAIM_MS));
    }).catch(() => resolve(true));
    if (focused) claim();
    else setTimeout(claim, YIELD_MS);
  });
}
