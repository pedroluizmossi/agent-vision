import { MenuItem } from "@ui-sdk/react/menu";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PencilIcon, SquareKanbanIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldError, FieldLabel } from "@ui-sdk/react/field";
import { Input } from "@ui-sdk/react/input";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import { toast } from "@ui-sdk/react/toast";
import type { Task } from "@/api";
import { cx } from "@/lib/cx";
import { useAnnotateTask, usePromoteChat } from "@/lib/daemon";
import { taskName } from "@/lib/task-name";
import { defineControl } from "@/lib/control-actions";

const promoteAction = defineControl("conversationActions.promote", "panel.promote");


/** Põe um chat do painel no quadro e nas listas (**Virar tarefa**). */
export function PromoteChatButton({ menu, task, className }: { menu?: boolean; task: Task; className?: string }) {
  const { t } = useTranslation();
  const promote = usePromoteChat();
  const run = () =>
    promote
      .mutateAsync(task.id)
      .then(() => toast.success(t("panel.promoted")))
      .catch((e: Error) => toast.error(t("panel.promoteError"), { description: e.message }));
  const promoteActionProps = promoteAction.bind(() => void run(), { disabled: promote.isPending });
  if (menu) return <MenuItem {...promoteActionProps.item}>{t("panel.promote")}</MenuItem>;
  return (
    <Button
      className={className}
      title={t("panel.promoteHint")}
      {...promoteActionProps.button}
    >
      <SquareKanbanIcon aria-hidden className="size-3.5" /> {t("panel.promote")}
    </Button>
  );
}

/** Dá um nome à tarefa (ou ao chat); vazio volta à primeira linha do pedido. */
export function RenameTaskButton({ task, className }: { task: Task; className?: string }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={<Button />}
        aria-label={t("task.rename")}
        title={t("task.rename")}
        className={cx("text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none", className)}
      >
        <PencilIcon aria-hidden className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent className="w-80">
        {open && <RenameForm task={task} close={() => setOpen(false)} heading={<PopoverTitle>{t("task.rename")}</PopoverTitle>} />}
      </PopoverContent>
    </Popover>
  );
}

export function RenameForm({ task, close, heading }: { task: Task; close: () => void; heading: React.ReactNode }) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const [title, setTitle] = useState(task.title ?? taskName(task));
  const [error, setError] = useState<string | null>(null);
  const save = () =>
    annotate
      // Sem nome dado, deixar a primeira linha do pedido como estava não vira nome.
      .mutateAsync({ id: task.id, title: !task.title && title.trim() === taskName(task) ? "" : title.trim() })
      .then(close)
      .catch((e: Error) => setError(e.message));
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      {heading}
      <Field invalid={error != null}>
        <FieldLabel>{t("task.renameLabel")}</FieldLabel>
        <Input autoFocus value={title} maxLength={120} onValueChange={setTitle} />
        <FieldDescription>{t("task.renameHint")}</FieldDescription>
        {error && <FieldError match>{error}</FieldError>}
      </Field>
      <Button type="submit" disabled={annotate.isPending} className="bg-primary text-primary-fg border-primary">
        {t("task.renameSave")}
      </Button>
    </form>
  );
}
