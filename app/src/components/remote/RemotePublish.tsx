import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckIcon, GitPullRequestIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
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
  const [rebuild, setRebuild] = useState(false);
  const machine = remote.machine_name;
  const pull = remote.task?.pull;
  const blocked = remoteBlock(remote, "publish") ?? (isSettled(remote.task!.status) ? null : "remote.publish.running");
  const label = t(pull ? "remote.publish.update" : "remote.publish.open");
  const publish = () => void act.mutateAsync({ type: "publish", rebuild, ...(title.trim() && { title: title.trim() }), ...(body.trim() && { body: body.trim() }) }).then(() => {
    setOpen(false);
    toast.success(t("remote.publish.done"));
  }, () => {});
  return (
    <Dialog open={open} onOpenChange={(next) => { setOpen(next); act.reset(); }}>
      <DialogTrigger disabled={!!blocked} title={blocked ? t(blocked, { machine }) : undefined}><GitPullRequestIcon aria-hidden /> {label}</DialogTrigger>
      <DialogBackdrop />
      <DialogContent className="modal-sm">
        <form className="flex flex-col gap-4" onSubmit={(e) => { e.preventDefault(); publish(); }}>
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
          {(pull || (act.error instanceof ApiError && act.error.code === "publish_warn")) && (
            <label className="flex items-start gap-2 text-sm">
              <Checkbox checked={rebuild} onCheckedChange={(on) => setRebuild(on === true)}><CheckboxIndicator><CheckIcon aria-hidden /></CheckboxIndicator></Checkbox>
              <span>{t("remote.publish.rebuild")}</span>
            </label>
          )}
          {act.isError && <p role="alert" className="text-failed text-sm">{act.error.message}</p>}
          {blocked && <p role="status" className="text-cancelled text-sm">{t(blocked, { machine })}</p>}
          <div className="flex justify-end gap-2">
            <DialogClose>{t("projects.cancel")}</DialogClose>
            <Button type="submit" data-variant="solid" disabled={act.isPending || !!blocked} data-agent-confirm={t("remote.publish.description", { machine })}>{label}</Button>
          </div>
        </form>
        <DialogClose aria-label={t("review.close")} className="absolute end-3 top-3"><XIcon aria-hidden /></DialogClose>
      </DialogContent>
    </Dialog>
  );
}
