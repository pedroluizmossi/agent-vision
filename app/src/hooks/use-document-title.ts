import { useEffect, useRef } from "react";
import { ongoingCount } from "@/api";
import { useAssistantMark } from "@/lib/assistant-news";
import { useTaskCounts } from "@/lib/daemon";
import type { UserSettings } from "@/lib/user-settings";
import { looking } from "./use-looking";

export const APP_TITLE = "agent-vision";

/** "(2 ▶ · 1 ✕ · ✦) agent-vision" com tarefas em execução, falhas não vistas e algo novo do Assistente; sem nada, só o nome do app. */
export function documentTitle(running: number, unseenFailed: number, assistantNews = false, base = APP_TITLE): string {
  const parts = [running > 0 && `${running} ▶`, unseenFailed > 0 && `${unseenFailed} ✕`, assistantNews && "✦"].filter(Boolean);
  return parts.length > 0 ? `(${parts.join(" · ")}) ${base}` : base;
}

/**
 * Falhas não vistas: as que o contador acusou desde a última vez que a janela esteve visível e em
 * foco. Ao abrir o app, as falhas que já existiam contam como vistas.
 */
export function unseenFailures(failed: number | undefined, seen: number | undefined): number {
  return failed === undefined || seen === undefined ? 0 : Math.max(0, failed - seen);
}

/** O título da janela. É um componente, e não um hook do shell: cada mensagem do Assistente redesenharia o app inteiro. */
export function DocumentTitle({ settings }: { settings: Pick<UserSettings, "titleCounts" | "helpBot" | "countSubtasks" | "countChats"> }) {
  const enabled = settings.titleCounts;
  const { data: counts } = useTaskCounts(settings);
  const news = useAssistantMark(enabled && settings.helpBot) !== null;
  const failed = counts?.failed;
  const running = ongoingCount(counts);
  const seen = useRef<number>(undefined);

  useEffect(() => {
    const update = () => {
      if (failed !== undefined && (seen.current === undefined || seen.current > failed || looking())) {
        seen.current = failed;
      }
      document.title = enabled ? documentTitle(running, unseenFailures(failed, seen.current), news) : APP_TITLE;
    };
    update();
    window.addEventListener("focus", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, [enabled, failed, running, news]);
  useEffect(() => () => void (document.title = APP_TITLE), []);
  return null;
}
