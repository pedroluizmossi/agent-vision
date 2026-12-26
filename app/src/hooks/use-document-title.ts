import { useEffect, useRef } from "react";
import { ongoingCount } from "@/api";
import { useTaskCounts } from "@/lib/daemon";
import type { UserSettings } from "@/lib/user-settings";

export const APP_TITLE = "agent-vision";

/** "(2 ▶ · 1 ✕) agent-vision" com tarefas em execução e falhas não vistas; sem nada, só o nome do app. */
export function documentTitle(running: number, unseenFailed: number, base = APP_TITLE): string {
  const parts = [running > 0 && `${running} ▶`, unseenFailed > 0 && `${unseenFailed} ✕`].filter(Boolean);
  return parts.length > 0 ? `(${parts.join(" · ")}) ${base}` : base;
}

/**
 * Falhas não vistas: as que o contador acusou desde a última vez que a janela esteve visível e em
 * foco. Ao abrir o app, as falhas que já existiam contam como vistas.
 */
export function unseenFailures(failed: number | undefined, seen: number | undefined): number {
  return failed === undefined || seen === undefined ? 0 : Math.max(0, failed - seen);
}

function looking() {
  return document.visibilityState === "visible" && document.hasFocus();
}

// O "visto" fica num ref, não em estado: o hook roda no shell, e re-renderizar o app inteiro a cada
// foco da janela só para o título não vale a pena.
export function useDocumentTitle(enabled = true, prefs?: Pick<UserSettings, "countSubtasks" | "countChats">) {
  const { data: counts } = useTaskCounts(prefs);
  const failed = counts?.failed;
  const running = ongoingCount(counts);
  const seen = useRef<number>(undefined);

  useEffect(() => {
    const update = () => {
      if (failed !== undefined && (seen.current === undefined || seen.current > failed || looking())) {
        seen.current = failed;
      }
      document.title = enabled ? documentTitle(running, unseenFailures(failed, seen.current)) : APP_TITLE;
    };
    update();
    window.addEventListener("focus", update);
    document.addEventListener("visibilitychange", update);
    return () => {
      window.removeEventListener("focus", update);
      document.removeEventListener("visibilitychange", update);
    };
  }, [enabled, failed, running]);
  useEffect(() => () => void (document.title = APP_TITLE), []);
}
