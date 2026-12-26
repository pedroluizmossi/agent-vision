import { useEffect, useRef } from "react";
import { taskCost, type CostDisplay } from "@/lib/cost";
import i18next from "i18next";
import { succeeded, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { money } from "@/lib/format";
import { notifySummary } from "@/lib/notify";
import { periodRange, summaryTasks, withChats } from "@/lib/daily-summary";
import type { UserSettings } from "@/lib/user-settings";

const SENT_KEY = "av.summarySent";

const localDay = (now: Date) => `${now.getFullYear()}-${now.getMonth() + 1}-${now.getDate()}`;

/** Já passou do horário `time` ("HH:MM") hoje e o resumo de hoje ainda não saiu. */
export function summaryDue(now: Date, time: string, lastSent: string | null): boolean {
  const [h, m] = time.split(":").map(Number);
  if (!Number.isFinite(h) || !Number.isFinite(m)) return false;
  const at = new Date(now.getFullYear(), now.getMonth(), now.getDate(), h, m);
  return now >= at && lastSent !== localDay(now);
}

/** Uma linha com o dia: tarefas, concluídas, falhas e custo. `null` sem tarefas hoje. */
export function summaryLine(tasks: Task[], now: Date, mode: CostDisplay = "equivalent"): string | null {
  const [from] = periodRange("today", now);
  const today = tasks.filter((task) => !task.parent_id && Date.parse(task.created_at) >= from.getTime());
  if (today.length === 0) return null;
  const done = today.filter((task) => succeeded(task.status)).length;
  const failed = today.filter((task) => task.status === "failed").length;
  const cost = today.reduce((sum, task) => sum + (taskCost(task, mode) ?? 0), 0);
  return withChats(i18next.t("summary.totals", { count: today.length, done, failed, cost: money(cost) }), today, i18next.t);
}

function readSent(): string | null {
  try {
    return localStorage.getItem(SENT_KEY);
  } catch {
    return null;
  }
}

/** No horário escolhido, avisa uma vez por dia com o resumo do dia (o app precisa estar aberto). */
export function useSummaryReminder(settings: UserSettings) {
  const sending = useRef(false);
  const now = useNow(60_000);
  const time = settings.summaryTime;
  useEffect(() => {
    if (time === "off" || !settings.notifications || sending.current) return;
    const date = new Date(now);
    if (!summaryDue(date, time, readSent())) return;
    sending.current = true;
    // Sem resposta do daemon, o dia segue sem aviso e a volta seguinte do relógio tenta de novo.
    void summaryTasks(settings.countChats, date).then((tasks) => {
      try {
        localStorage.setItem(SENT_KEY, localDay(date));
      } catch {
        // Sem armazenamento, o pior caso é avisar de novo depois de recarregar.
      }
      const line = summaryLine(tasks, date, settings.costDisplay);
      if (line) notifySummary(i18next.t("notify.summary"), line);
    }, () => {}).finally(() => { sending.current = false; });
  }, [now, time, settings.notifications, settings.costDisplay, settings.countChats]);
}
