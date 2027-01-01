// O comando em segundo plano por dentro (ADR 0063): o texto completo e o fim da saída, relido enquanto ele roda.
import { useEffect, useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { api, type BackgroundCommand } from "@/api";
import { CopyButton } from "./CopyButton";

/** De quanto em quanto tempo a saída é relida com o diálogo aberto. */
const POLL_MS = 1500;
/** Distância do fim, em pixels, em que a leitura ainda acompanha as linhas novas. */
const FOLLOW_PX = 24;

export function BackgroundCommandDialog({ taskId, item, running, detail, onClose }: {
  taskId: string;
  item: { task_id: string; description?: string };
  /** Ele segue na lista. Depois do fim, fica na tela o que já tinha chegado. */
  running: boolean;
  /** O tipo e há quanto tempo ele roda. */
  detail: string;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const queryKey = ["background-command", taskId, item.task_id];
  const { data, error } = useQuery({
    queryKey,
    queryFn: async () => {
      const next = await api.backgroundCommand(taskId, item.task_id);
      // O comando acabou entre uma leitura e outra: o daemon não o tem mais.
      return next.command == null && next.output == null ? (qc.getQueryData<BackgroundCommand>(queryKey) ?? next) : next;
    },
    enabled: running,
    refetchInterval: POLL_MS,
    retry: false,
  });

  const box = useRef<HTMLPreElement>(null);
  const follow = useRef(true);
  useEffect(() => {
    if (box.current && follow.current) box.current.scrollTop = box.current.scrollHeight;
  }, [data?.output]);

  const command = data?.command ?? item.description;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogBackdrop />
      <DialogContent className="modal-lg flex max-h-[85dvh] flex-col gap-4">
        <DialogTitle className="text-lg font-semibold wrap-anywhere">{item.description ?? t("chat.backgroundCommand")}</DialogTitle>
        <DialogDescription className="text-muted-fg text-sm tabular-nums">{running ? detail : t("chat.backgroundEnded")}</DialogDescription>
        {command && (
          <section className="flex min-w-0 flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <h3 className="text-sm font-medium">{t("chat.backgroundCommand")}</h3>
              <CopyButton text={command} label={t("chat.backgroundCopy")} />
            </div>
            <pre className="border-line bg-muted max-h-40 overflow-auto rounded-md border p-2 font-mono text-xs whitespace-pre-wrap wrap-anywhere">{command}</pre>
          </section>
        )}
        <section className="flex min-h-0 min-w-0 flex-col gap-1">
          <div className="flex items-center justify-between gap-2">
            <h3 className="text-sm font-medium">{t("chat.backgroundOutput")}</h3>
            {data?.output && <CopyButton text={data.output} label={t("chat.backgroundCopyOutput")} />}
          </div>
          {data?.cut && <p className="text-muted-fg text-xs">{t("chat.backgroundCut")}</p>}
          {data?.output ? (
            <pre
              ref={box}
              tabIndex={0}
              aria-label={t("chat.backgroundOutput")}
              onScroll={(e) => {
                const el = e.currentTarget;
                follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < FOLLOW_PX;
              }}
              className="border-line bg-muted min-h-24 overflow-auto rounded-md border p-2 font-mono text-xs whitespace-pre-wrap wrap-anywhere"
            >
              {data.output}
            </pre>
          ) : (
            data && <p className="text-muted-fg text-sm">{t(data.output == null ? "chat.backgroundNoOutput" : "chat.backgroundQuiet")}</p>
          )}
          {running && error && <p role="alert" className="text-failed text-sm">{error.message}</p>}
        </section>
        <div className="flex justify-end">
          <DialogClose>{t("chat.backgroundClose")}</DialogClose>
        </div>
      </DialogContent>
    </Dialog>
  );
}
