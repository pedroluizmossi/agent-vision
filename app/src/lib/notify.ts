import i18next from "i18next";
import { toast } from "@ui-sdk/react/toast";
import { AGENT_LABEL, type Task } from "@/api";
import { loadUserSettings } from "@/lib/user-settings";

// No desktop, o plugin de notificação do Tauri substitui `window.Notification`.
async function systemNotification(title: string, body: string) {
  if (!("Notification" in window)) return;
  if (Notification.permission === "default") await Notification.requestPermission();
  if (Notification.permission === "granted") new Notification(title, { body });
}

/** Avisa que a tarefa terminou: notificação do sistema com a janela fora de foco, toast se o usuário está em outra tela. */
export function notifyTaskFinished(task: Task) {
  if (task.status !== "completed" && task.status !== "failed") return;
  if (!loadUserSettings().notifications) return;
  const title = i18next.t(task.status === "completed" ? "notify.completed" : "notify.failed", {
    agent: AGENT_LABEL[task.agent],
  });
  const body = task.role || task.prompt.split("\n", 1)[0].slice(0, 120);
  if (!document.hasFocus()) {
    void systemNotification(title, body).catch(() => {});
  } else if (!location.hash.includes(task.id)) {
    if (task.status === "completed") toast.success(title, { description: body });
    else toast.error(title, { description: body });
  }
}
