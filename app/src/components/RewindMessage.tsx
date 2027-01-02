import { createContext, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQuery } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { CheckIcon, HistoryIcon, Undo2Icon } from "lucide-react";
import { AGENT_LABEL, api, isIdle, type AgentKind, type Task } from "@/api";
import type { RewoundMessage } from "@/bindings/core";
import { useAgentFeature } from "@/lib/daemon";
import { returnToDraft, type WorkspaceUpdate } from "@/lib/task-workspace";

type Scope = { id: string; agent: AgentKind; restore: (message: RewoundMessage) => void };
const Rewind = createContext<Scope | null>(null);

/**
 * Quem pode voltar a uma mensagem (ADR 0059): a tarefa parada, na CLI que oferece isso. Vai por contexto, e só para o botão:
 * as mensagens não mudam de props quando a tarefa começa ou para, e o `memo` delas vale.
 */
export function RewindScope({ task, update, children }: { task?: Task; update: WorkspaceUpdate; children: ReactNode }) {
  const has = useAgentFeature();
  const latest = useRef(update);
  latest.current = update;
  const { id, agent } = task ?? {};
  const able = !!task && isIdle(task.status) && !!task.session_id && !task.queue?.length && has(task.agent, "rewind_conversation");
  const value = useMemo<Scope | null>(() => able && id && agent ? {
    id, agent,
    // O que já estava escrito no campo fica, depois da mensagem que voltou.
    restore: (message) => latest.current((state) => returnToDraft(state, message, "before")),
  } : null, [able, id, agent]);
  return <Rewind.Provider value={value}>{children}</Rewind.Provider>;
}

export function RewindButton({ seq }: { seq: number }) {
  const { t } = useTranslation();
  const scope = useContext(Rewind);
  const [open, setOpen] = useState(false);
  if (!scope) return null;
  return (
    <>
      <Button aria-label={t("rewind.button")} title={t("rewind.button")} onClick={() => setOpen(true)}
        className="text-muted-fg hover:text-fg size-6 border-transparent bg-transparent p-0 opacity-0 shadow-none group-focus-within:opacity-100 group-hover:opacity-100 pointer-coarse:opacity-100">
        <Undo2Icon aria-hidden className="size-3.5" />
      </Button>
      {open && <RewindDialog scope={scope} seq={seq} close={() => setOpen(false)} />}
    </>
  );
}

function RewindDialog({ scope, seq, close }: { scope: Scope; seq: number; close: () => void }) {
  const { t } = useTranslation();
  const agent = AGENT_LABEL[scope.agent];
  // Desmarcado: apagar edições é sempre uma escolha.
  const [files, setFiles] = useState(false);
  const preview = useQuery({ queryKey: ["rewind", scope.id, seq], queryFn: () => api.rewindPreview(scope.id, seq), retry: false, gcTime: 0, staleTime: 0 });
  const rewind = useMutation({
    mutationFn: () => api.rewindTask(scope.id, seq, files),
    onSuccess: (message) => { scope.restore(message); close(); },
  });
  const changed = preview.data?.files;
  return (
    <Dialog open onOpenChange={(next) => { if (!next && !rewind.isPending) close(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-md flex flex-col gap-3">
        <DialogTitle>{t("rewind.title")}</DialogTitle>
        <DialogDescription>{t("rewind.body", { agent })}</DialogDescription>
        {preview.isPending && <p role="status" className="av-shimmer text-muted-fg text-sm">{t("rewind.loading")}</p>}
        {preview.isError && <p role="alert" className="text-failed text-sm">{t("rewind.error")}: {preview.error.message}</p>}
        {preview.data && !changed && (
          <p className="text-muted-fg text-sm">
            {preview.data.files_error ? t("rewind.filesError", { reason: preview.data.files_error }) : t("rewind.filesStay", { agent })}
          </p>
        )}
        {changed?.length === 0 && <p className="text-muted-fg text-sm">{t("rewind.noFiles")}</p>}
        {changed && changed.length > 0 && (
          <div className="flex flex-col gap-1.5">
            <label className="flex items-center gap-2 text-sm">
              <Checkbox checked={files} onCheckedChange={(next) => setFiles(next === true)}>
                <CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator>
              </Checkbox>
              {t("rewind.files", { count: changed.length })}
            </label>
            <ul className="text-muted-fg max-h-32 overflow-auto ps-6 text-xs">
              {changed.map((path) => <li key={path}><code className="wrap-anywhere">{path}</code></li>)}
            </ul>
            <p className="text-muted-fg ps-6 text-xs">{t("rewind.filesHint")}</p>
          </div>
        )}
        {rewind.isError && <p role="alert" className="text-failed text-sm">{t("rewind.error")}: {rewind.error.message}</p>}
        <div className="flex justify-end gap-2">
          <DialogClose disabled={rewind.isPending}>{t("task.cancel")}</DialogClose>
          <Button onClick={() => rewind.mutate()} disabled={!preview.data || rewind.isPending}>{t("rewind.confirm")}</Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

/** O ponto para onde a conversa voltou. */
export function RewoundRow({ files }: { files: number }) {
  const { t } = useTranslation();
  return (
    <p className="text-muted-fg mt-4 flex items-center gap-2 text-xs">
      <HistoryIcon aria-hidden className="size-3.5 shrink-0" />
      {files ? t("rewind.doneFiles", { count: files }) : t("rewind.done")}
    </p>
  );
}
