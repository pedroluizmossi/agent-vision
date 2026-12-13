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
import { api, type TaskFile } from "@/api";
import { hasProcess } from "@/lib/services";
import { CLOSE_REQUESTED, tauri, type CloseRequest } from "@/lib/tauri";
import { isDraftVolatile, useWorkspaceStore, type DraftRef, type WorkspaceStore } from "@/lib/task-workspace";
import { defineControl } from "@/lib/control-actions";

const closeAnywayAction = defineControl("closeGuard.closeAnyway", "closeGuard.closeAnyway");
const saveAndCloseAction = defineControl("closeGuard.saveAndClose", "closeGuard.saveAndClose");


interface Pending {
  running: number;
  services: number;
  drafts: DraftRef[];
}

const volatileDrafts = (store: WorkspaceStore) => store.drafts().filter((ref) => isDraftVolatile(store, ref));

function saveDraft({ key, path, draft }: DraftRef): Promise<TaskFile> {
  return key.startsWith("project:")
    ? api.saveProjectFile(key.slice("project:".length), path, draft)
    : api.saveTaskFile(key, path, draft);
}

async function activeTasks(): Promise<number> {
  try {
    const counts = await api.taskCounts();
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

/**
 * Antes de fechar o app: rascunhos que não couberam no armazenamento se perdem, e o daemon embutido
 * leva junto as tarefas e os serviços rodando. Só pergunta nesses casos; o resto do workspace volta na próxima abertura.
 */
export function CloseGuard() {
  const { t } = useTranslation();
  const store = useWorkspaceStore();
  const [pending, setPending] = useState<Pending | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const desktop = tauri();
    const events = desktop?.event;
    if (!desktop || !events) {
      const onBeforeUnload = (event: BeforeUnloadEvent) => {
        store.flush();
        if (volatileDrafts(store).length > 0) event.preventDefault();
      };
      window.addEventListener("beforeunload", onBeforeUnload);
      return () => window.removeEventListener("beforeunload", onBeforeUnload);
    }
    let stop: (() => void) | undefined;
    let disposed = false;
    void events.listen<CloseRequest>(CLOSE_REQUESTED, ({ payload }) => {
      void desktop.core.invoke("close_ack");
      store.flush();
      const drafts = volatileDrafts(store);
      void Promise.all(payload.embedded ? [activeTasks(), liveServices()] : [0, 0]).then(([running, services]) => {
        if (drafts.length === 0 && running === 0 && services === 0) void desktop.core.invoke("confirm_close");
        else setPending({ running, services, drafts });
      });
    }).then((unlisten) => {
      if (disposed) unlisten();
      else stop = unlisten;
    });
    return () => {
      disposed = true;
      stop?.();
    };
  }, [store]);

  const close = () => void tauri()?.core.invoke("confirm_close");
  const saveAndClose = async (drafts: DraftRef[]) => {
    setSaving(true);
    setError(null);
    const failed: string[] = [];
    for (const ref of drafts) {
      try {
        await saveDraft(ref);
        store.update(ref.key, { filesOpen: false, message: "", tab: "changed", files: [], active: null, drafts: {} }, (state) => {
          const rest = { ...state.drafts };
          delete rest[ref.path];
          return { ...state, drafts: rest };
        });
      } catch {
        failed.push(ref.path);
      }
    }
    setSaving(false);
    if (failed.length === 0) close();
    else setError(t("closeGuard.saveFailed", { files: failed.join(", ") }));
  };

  return (
    <AlertDialog open={pending !== null} onOpenChange={(open) => {
      if (!open) {
        setPending(null);
        setError(null);
      }
    }}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-sm">
        <AlertDialogTitle className="text-lg font-semibold">{t("closeGuard.title")}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg flex flex-col gap-2 text-sm">
          {!!pending?.running && <span>{t("closeGuard.running", { count: pending.running })}</span>}
          {!!pending?.services && <span>{t("closeGuard.services", { count: pending.services })}</span>}
          {!!pending?.drafts.length && <span>{t("closeGuard.drafts", { count: pending.drafts.length })}</span>}
        </AlertDialogDescription>
        {!!pending?.drafts.length && (
          <ul className="max-h-40 overflow-auto font-mono text-xs">
            {pending.drafts.map((ref) => <li key={`${ref.key}:${ref.path}`}>{ref.path}</li>)}
          </ul>
        )}
        {error && <p role="alert" className="text-failed text-sm">{error}</p>}
        <div className="flex flex-wrap justify-end gap-2">
          <AlertDialogClose>{t("closeGuard.cancel")}</AlertDialogClose>
          <Button className="text-failed" {...closeAnywayAction.button(close)}>{t("closeGuard.closeAnyway")}</Button>
          {!!pending?.drafts.length && (
            <Button
              className="bg-primary text-primary-fg border-primary"
              {...saveAndCloseAction.button(() => void saveAndClose(pending.drafts), { disabled: saving })}
            >
              {t("closeGuard.saveAndClose")}
            </Button>
          )}
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
