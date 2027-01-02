// Do aviso para a tela dele. O clique chega de fora do React (o toast mora fora do roteador, e a notificação do sistema vem do
// navegador ou do shell), então o shell do app registra quem navega.
import { useEffect, useRef } from "react";
import { useNavigate } from "@tanstack/react-router";
import type { NoticeTarget } from "@/lib/notice";
import { openExternal } from "@/lib/links";
import { forgetReading } from "@/lib/scroll-memory";
import { onSystemNoticeClick } from "@/lib/system-notice";
import { toolWindows } from "@/lib/tool-windows";
import { selectWorkItem } from "@/lib/work-items";
import { validateRootSearch } from "@/router-search";

type Place = { task: string; question?: number | null };

const PLACE_EVENT = "av-notice-place";
let opener: ((target: NoticeTarget) => void) | null = null;
let place: Place | null = null;

export function openNotice(target: NoticeTarget) {
  opener?.(target);
}

/** Montado uma vez no shell: atende o clique no aviso do app e no do sistema. */
export function useNoticeOpener() {
  const navigate = useNavigate();
  useEffect(() => {
    const showWindow = (id: string) => toolWindows.show(id, { focus: true });
    // Uma janela de ferramenta em tela cheia esconderia a tela que o aviso abre.
    const uncover = () => {
      const { maximized } = toolWindows.get();
      if (maximized) toolWindows.setMaximized(maximized, false);
    };
    const open = (target: NoticeTarget) => {
      switch (target.kind) {
        case "conversation":
          uncover();
          // O aviso é do fim da conversa: ela não volta ao ponto em que a leitura parou.
          forgetReading(target.id);
          place = { task: target.id, question: target.question };
          void navigate({ to: target.route, params: { taskId: target.id }, search: (s) => validateRootSearch(s) });
          window.dispatchEvent(new Event(PLACE_EVENT));
          return;
        case "run":
          uncover();
          return void navigate({ to: "/workflows", search: (s) => ({ ...validateRootSearch(s), tab: "runs", run: target.id }) });
        case "remote":
          uncover();
          forgetReading(target.id);
          place = { task: target.id };
          void navigate({ to: "/machines/$machineId/tasks/$remoteId", params: { machineId: target.machine, remoteId: target.id }, search: (s) => validateRootSearch(s) });
          window.dispatchEvent(new Event(PLACE_EVENT));
          return;
        case "activity":
          return showWindow("activity");
        case "work-item": {
          const { provider, id, url, projects } = target.change;
          if (!projects[0]) return void openExternal(url).catch(() => {});
          selectWorkItem({ projectId: projects[0], provider, id });
          return showWindow("workItems");
        }
        case "work-items":
          return showWindow("workItems");
        case "tasks":
          uncover();
          return void navigate({ to: "/tasks", search: (s) => validateRootSearch(s) });
        case "home":
          uncover();
          return void navigate({ to: "/", search: (s) => validateRootSearch(s) });
      }
    };
    opener = open;
    const stop = onSystemNoticeClick(open);
    return () => {
      if (opener === open) opener = null;
      stop();
    };
  }, [navigate]);
}

/** A conversa `taskId` foi aberta por um aviso: `arrive` leva ao fim dela, ou à pergunta. Vale também com ela já na tela. */
export function useNoticePlace(taskId: string, arrive: (question: number | null | undefined) => void) {
  const latest = useRef(arrive);
  latest.current = arrive;
  useEffect(() => {
    const take = () => {
      if (place?.task !== taskId) return;
      const { question } = place;
      place = null;
      latest.current(question);
    };
    take();
    window.addEventListener(PLACE_EVENT, take);
    return () => window.removeEventListener(PLACE_EVENT, take);
  }, [taskId]);
}
