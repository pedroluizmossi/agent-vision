import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { api } from "@/api";
import { hasProcess } from "@/lib/services";
import { CLOSE_REQUESTED, tauri, type CloseRequest } from "@/lib/tauri";
import { useUserSettings } from "@/lib/settings-context";
import { hideToTray } from "@/lib/tray";
import { useWorkspaceStore } from "@/lib/task-workspace";

interface Pending {
  running: number;
  services: number;
}


/** Fechar para tudo: contam também os chats, inclusive os da Ajuda e do planejamento. */
async function activeTasks(): Promise<number> {
  try {
    const counts = await api.taskCounts({ chat: "all" });
    return counts.queued + counts.running;
  } catch {
    return 0;
  }
}

/** Serviços com processo; o app para todos ao fechar, junto com o daemon embutido. */
async function liveServices(): Promise<number> {
  try {
    return (await api.services()).filter((s) => hasProcess(s.status)).length;
  } catch {
    return 0;
  }
}

export function CloseGuard() {
  const { t } = useTranslation();
  const store = useWorkspaceStore();
  const [pending, setPending] = useState<Pending | null>(null);
  const { closeToTray } = useUserSettings();

  useEffect(() => {
    const desktop = tauri();
    const events = desktop?.event;
    if (!desktop || !events) return;
    let stop: (() => void) | undefined;
    let disposed = false;
    void events.listen<CloseRequest>(CLOSE_REQUESTED, ({ payload }) => {
      void desktop.core.invoke("close_ack");
      store.flush();
      void (async () => {
        if (closeToTray && !payload.quit && await hideToTray()) return;
        const [running, services] = await Promise.all(payload.embedded ? [activeTasks(), liveServices()] : [0, 0]);
        if (running === 0 && services === 0) {
          void desktop.core.invoke("confirm_close");
          return;
        }
        // O "Sair" da bandeja vem com a janela escondida, e a pergunta aparece nela.
        if (payload.quit) void desktop.core.invoke("show_window");
        setPending({ running, services });
      })();
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stop = unlisten;
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [store, closeToTray]);

  const close = () => void tauri()?.core.invoke("confirm_close");

  return (
    <AlertDialog open={pending !== null} onOpenChange={(open) => {
      if (!open) {
        setPending(null);
      }
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-sm">
        <AlertDialogTitle className="text-lg font-semibold">{t("closeGuard.title")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg flex flex-col gap-2 text-sm">
          {!!pending?.running && <span>{t("closeGuard.running", { count: pending.running })}</span>}
          {!!pending?.services && <span>{t("closeGuard.services", { count: pending.services })}</span>}
        </AlertDialogDescription>
        <div className="flex flex-wrap justify-end gap-2">
          <AlertDialogClose>{t("closeGuard.cancel")}</AlertDialogClose>
          <Button className="text-failed" onClick={close}>{t("closeGuard.closeAnyway")}</Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
