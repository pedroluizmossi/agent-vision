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

/** Põe um chat do painel no quadro e nas listas (**Virar tarefa**). */
export function PromoteChatButton({ task, className }: { task: Task; className?: string }) {
  const { t } = useTranslation();
  const promote = usePromoteChat();
  return (
    <Button
      className={className}
      disabled={promote.isPending}
      title={t("panel.promoteHint")}
      onClick={() =>
        promote
          .mutateAsync(task.id)
          .then(() => toast.success(t("panel.promoted")))
          .catch((e: Error) => toast.error(t("panel.promoteError"), { description: e.message }))
      }
    >
      <SquareKanbanIcon aria-hidden className="size-3.5" /> {t("panel.promote")}
    </Button>
  );
}

/** Dá um nome à tarefa (ou ao chat); vazio volta à primeira linha do pedido. */
export function RenameTaskButton({ task, className }: { task: Task; className?: string }) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState("");
  const [error, setError] = useState<string | null>(null);
  const save = () =>
    annotate
      // Sem nome dado, deixar a primeira linha do pedido como estava não vira nome.
      .mutateAsync({ id: task.id, title: !task.title && title.trim() === taskName(task) ? "" : title.trim() })
      .then(() => setOpen(false))
      .catch((e: Error) => setError(e.message));
  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) {
          setTitle(task.title ?? taskName(task));
          setError(null);
        }
      }}
    >
      <PopoverTrigger
        render={<Button />}
        aria-label={t("task.rename")}
        title={t("task.rename")}
        className={cx("text-muted-fg h-auto border-transparent bg-transparent p-1 shadow-none", className)}
      >
        <PencilIcon aria-hidden className="size-3.5" />
      </PopoverTrigger>
      <PopoverContent className="w-80">
        <form
          className="flex flex-col gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <PopoverTitle className="text-sm font-medium">{t("task.rename")}</PopoverTitle>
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
      </PopoverContent>
    </Popover>
  );
}
