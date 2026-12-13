// O diálogo de "Pedir ajustes" e "Responder". Fica na casca do quadro, e não no cartão: depois de
// devolver o item ele muda de coluna, e o diálogo (com o texto digitado) precisa sobreviver a isso.
import { createContext, useContext, useRef, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@ui-sdk/react/dialog";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { api, type PlannedWorkItem } from "@/api";
import { keys, useSendMessage } from "@/lib/daemon";
import { invalidatePlannedWork, saveWork } from "@/lib/planned-work";
import { defineControl } from "@/lib/control-actions";

const onlyReturnAction = defineControl("workReply.onlyReturn", "plannedWork.reply.onlyReturn");


const ReplyContext = createContext<((item: PlannedWorkItem) => void) | null>(null);

/** Abre o diálogo; `null` fora do quadro. */
export const useWorkReply = () => useContext(ReplyContext);

export function WorkReplyProvider({ children }: { children: ReactNode }) {
  const [item, setItem] = useState<PlannedWorkItem | null>(null);
  return (
    <ReplyContext value={setItem}>
      {children}
      {item && <ReplyDialog key={item.id} item={item} onClose={() => setItem(null)} />}
    </ReplyContext>
  );
}

function ReplyDialog({ item, onClose }: { item: PlannedWorkItem; onClose: () => void }) {
  const { t } = useTranslation();
  const client = useQueryClient();
  const send = useSendMessage();
  const [text, setText] = useState("");
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const review = item.status === "in_review";
  // Devolvido nesta abertura: tentar a mensagem de novo não repete a transição.
  const [returned, setReturned] = useState(false);
  const busy = useRef(false);
  const submit = async (message: string) => {
    if (busy.current) return;
    busy.current = true;
    setPending(true);
    setError(null);
    let sentBack = returned;
    try {
      if (review && !sentBack) {
        void saveWork(client, await api.transitionPlannedWork(item.project_id, item.id, { action: "request_changes" }));
        sentBack = true;
        setReturned(true);
      }
      if (message && item.execution_id) {
        await send.mutateAsync({ id: item.execution_id, text: message });
        // Um turno muito curto pode terminar, pelo WebSocket, antes desta resposta: relê para não voltar o estado.
        void client.invalidateQueries({ queryKey: keys.task(item.execution_id), exact: true });
        void invalidatePlannedWork(client);
      }
      toast.success(t(message ? "plannedWork.reply.sent" : "plannedWork.transitionDone.in_progress"));
      onClose();
    } catch (cause) {
      const reason = cause instanceof Error ? cause.message : String(cause);
      setError(sentBack ? t("plannedWork.reply.returnedNotSent", { error: reason }) : reason);
    } finally {
      busy.current = false;
      setPending(false);
    }
  };
  const body = text.trim();
  return (
    <Dialog open onOpenChange={(open) => { if (!open && !pending) onClose(); }}>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <DialogTitle>{t(review ? "plannedWork.requestChanges" : "plannedWork.reply")}</DialogTitle>
        <DialogDescription>{item.title}</DialogDescription>
        {!review && item.note && <p className="border-waiting border-s-2 ps-2 text-sm whitespace-pre-wrap wrap-anywhere">{item.note}</p>}
        <form className="flex flex-col gap-3" onSubmit={(event) => {
          event.preventDefault();
          if (item.execution_id ? body : review) void submit(item.execution_id ? body : "");
        }}>
          {item.execution_id ? (
            <Field>
              <FieldLabel>{t(review ? "plannedWork.reply.changes" : "plannedWork.reply.text")}</FieldLabel>
              <Textarea autoFocus rows={4} value={text} onValueChange={setText} submitShortcut="mod+enter" />
            </Field>
          ) : <p className="text-muted-fg text-sm">{t("plannedWork.reply.noExecution")}</p>}
          {error && <p role="alert" className="text-failed text-sm wrap-anywhere">{error}</p>}
          <div className="flex flex-wrap justify-end gap-2">
            <DialogClose disabled={pending}>{t(returned ? "plannedWork.reply.close" : "projects.cancel")}</DialogClose>
            {review && item.execution_id && !returned && (
              <Button {...onlyReturnAction.button(() => void submit(""), { disabled: pending })}>{t("plannedWork.reply.onlyReturn")}</Button>
            )}
            <Button type="submit" data-variant="solid" disabled={pending || (!!item.execution_id && !body)}>
              {t(item.execution_id ? "plannedWork.reply.send" : "plannedWork.reply.onlyReturn")}
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}
