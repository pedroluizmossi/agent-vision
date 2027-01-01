import { useState } from "react";
import { useTranslation } from "react-i18next";
import { GitPullRequestIcon, XIcon } from "lucide-react";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Dialog, DialogBackdrop, DialogClose, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@ui-sdk/react/dialog";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Textarea } from "@ui-sdk/react/textarea";
import { toast } from "@ui-sdk/react/toast";
import { ApiError, isSettled, type RemoteTask } from "@/api";
import { useRemoteAction } from "@/lib/daemon";
import { remoteBlock } from "@/lib/remote-tasks";

/** Abrir ou atualizar o pull request da tarefa, com o login do provedor que está na máquina. Nada sai sem o botão do diálogo. */
export function RemotePublish({ remote }: { remote: RemoteTask }) {
  const { t } = useTranslation();
  const act = useRemoteAction(remote.id);
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  /** O que a máquina avisou: publicar tiraria do PR commits de fora. Só se repete com a confirmação. */
  const [warning, setWarning] = useState<string | null>(null);
  const machine = remote.machine_name;
  const pull = remote.task?.pull;
  const blocked = remoteBlock(remote, "publish") ?? (isSettled(remote.task!.status) ? null : "remote.publish.running");
  const label = t(pull ? "remote.publish.update" : "remote.publish.open");
  const publish = (rebuild: boolean) => void act.mutateAsync({ type: "publish", rebuild, ...(title.trim() && { title: title.trim() }), ...(body.trim() && { body: body.trim() }) }).then(() => {
    setOpen(false);
    toast.success(t("remote.publish.done"));
  }, (e: Error) => {
    if (rebuild || !(e instanceof ApiError) || e.code !== "publish_warn") return;
    act.reset();
    setWarning(e.message);
  });
  return (
    <Dialog open={open} onOpenChange={(next) => { setOpen(next); act.reset(); }}>
      <DialogTrigger disabled={!!blocked} title={blocked ? t(blocked, { machine }) : undefined}><GitPullRequestIcon aria-hidden /> {label}</DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); publish(false); }}>
          <div className="flex flex-col gap-1 pe-8">
            <DialogTitle className="text-lg font-semibold">{label}</DialogTitle>
            <DialogDescription className="text-muted-fg text-sm">{t("remote.publish.description", { machine })}</DialogDescription>
          </div>
          <Field>
            <FieldLabel>{t("remote.publish.title")}</FieldLabel>
            <Input value={title} onChange={(e) => setTitle(e.currentTarget.value)} />
          </Field>
          <Field>
            <FieldLabel>{t("remote.publish.body")}</FieldLabel>
            <Textarea rows={5} value={body} onValueChange={setBody} />
            <FieldDescription>{t("remote.publish.blank")}</FieldDescription>
          </Field>
          {act.isError && <p role="alert" className="text-failed text-sm">{act.error.message}</p>}
          {blocked && <p role="status" className="text-cancelled text-sm">{t(blocked, { machine })}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" data-variant="solid" disabled={act.isPending || !!blocked} data-agent-confirm={t("remote.publish.description", { machine })}>{label}</Button>
          </div>
        </form>
        <AlertDialog open={warning !== null} onOpenChange={(next, details) => {
          if (next) return;
          setWarning(null);
          if (details.returnValue === "confirm") publish(true);
        }}>
          <AlertDialogBackdrop />
          <AlertDialogContent className="modal-confirm">
            <AlertDialogTitle className="text-lg font-semibold">{t("pull.rebuildTitle")}</AlertDialogTitle>
            <AlertDialogDescription className="text-muted-fg text-sm">{warning}</AlertDialogDescription>
            <div className="flex justify-end gap-2">
              <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
              <AlertDialogClose value="confirm" data-agent-confirm={t("pull.rebuild")} className="text-failed">{t("pull.rebuild")}</AlertDialogClose>
            </div>
          </AlertDialogContent>
        </AlertDialog>
        <DialogClose aria-label={t("review.close")} className="absolute end-3 top-3"><XIcon aria-hidden /></DialogClose>
      </DialogContent>
    </Dialog>
  );
}
