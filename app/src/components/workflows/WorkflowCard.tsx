import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { CopyIcon, EllipsisIcon, PencilIcon, PlayIcon, Trash2Icon, WorkflowIcon } from "lucide-react";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle,
} from "@ui-sdk/react/alert-dialog";
import { Button } from "@ui-sdk/react/button";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@ui-sdk/react/menu";
import { toast } from "@ui-sdk/react/toast";
import type { WorkflowInfo, WorkflowRunItem } from "@/api";
import { WorkflowProblems, WorkflowRunStatusBadge } from "@/components/workflows/WorkflowStatus";
import { useNow } from "@/hooks/use-now";
import { useDeleteWorkflow } from "@/lib/daemon/workflows";
import { dateTime, relative } from "@/lib/format";
import { workflowTitle } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";

/** Um workflow da biblioteca: o que faz, com que acesso, o que o impede de rodar e a última execução. */
export function WorkflowCard({ workflow, last, onRun, onDuplicate, onOpenRun }: {
  workflow: WorkflowInfo;
  last?: WorkflowRunItem;
  onRun: () => void;
  onDuplicate: () => void;
  onOpenRun: (id: string) => void;
}) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const [deleting, setDeleting] = useState(false);
  const name = workflowTitle(workflow);
  const broken = workflow.errors.length > 0;
  return (
    <li aria-label={name} className="border-line flex flex-col gap-3 rounded-lg border p-4">
      <div className="flex min-w-0 flex-col gap-1">
        <h2 className="flex min-w-0 items-center gap-2 text-sm font-semibold">
          <WorkflowIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
          <span className="truncate" title={name}>{name}</span>
        </h2>
        <p className="text-muted-fg text-xs">
          {t("workflows.steps", { count: workflow.steps })} · {t(`workflows.permission.${workflow.permission}`)}
        </p>
        {workflow.description && <p className="text-muted-fg line-clamp-3 text-sm" title={workflow.description}>{workflow.description}</p>}
      </div>
      <WorkflowProblems problems={workflow.errors} limit={2} />
      {last && (
        <Button
          aria-label={t("workflows.openLast", { name })}
          title={dateTime(last.started_at)}
          onClick={() => onOpenRun(last.id)}
          className="text-muted-fg hover:text-fg h-auto w-fit justify-start gap-2 border-transparent bg-transparent p-0 text-xs font-normal shadow-none"
        >
          <WorkflowRunStatusBadge status={last.status} /> <span>{relative(last.started_at, now)}</span>
        </Button>
      )}
      <div className="mt-auto flex items-center gap-2">
        <Button aria-label={t("workflows.runLabel", { name })} disabled={broken} onClick={onRun}>
          <PlayIcon aria-hidden className="size-4" /> <span>{t("workflows.run")}</span>
        </Button>
        <Button aria-label={t("workflows.editLabel", { name })} className="no-underline"
          render={<Link to="/workflows/$name" params={{ name: workflow.name }} search={(s) => validateRootSearch(s)} />}>
          <PencilIcon aria-hidden className="size-4" /> <span>{t("workflows.edit")}</span>
        </Button>
        <Menu>
          <MenuTrigger aria-label={t("workflows.moreLabel", { name })} title={t("workflows.moreLabel", { name })} className="ms-auto">
            <EllipsisIcon aria-hidden className="size-4" />
          </MenuTrigger>
          <MenuContent className="min-w-44">
            <MenuItem onSelect={onDuplicate}><CopyIcon aria-hidden className="size-4" /> {t("workflows.duplicate")}</MenuItem>
            <MenuSeparator />
            <MenuItem className="text-failed" onSelect={() => setDeleting(true)}><Trash2Icon aria-hidden className="size-4" /> {t("workflows.delete")}</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {deleting && <DeleteDialog workflow={workflow} onClose={() => setDeleting(false)} />}
    </li>
  );
}

function DeleteDialog({ workflow, onClose }: { workflow: WorkflowInfo; onClose: () => void }) {
  const { t } = useTranslation();
  const remove = useDeleteWorkflow();
  const name = workflowTitle(workflow);
  const confirm = () => remove.mutate(workflow.name, {
    onSuccess: () => {
      toast.success(t("workflows.deleted", { name }));
      onClose();
    },
  });
  return (
    <AlertDialog open onOpenChange={(open) => !open && onClose()}>
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle className="text-lg font-semibold">{t("workflows.deleteTitle", { name })}</AlertDialogTitle>
        <AlertDialogDescription className="text-muted-fg text-sm">{t("workflows.deleteText")}</AlertDialogDescription>
        {remove.isError && <p role="alert" className="text-failed text-sm">{remove.error.message}</p>}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("workflows.cancel")}</AlertDialogClose>
          <Button className="text-failed" disabled={remove.isPending} data-agent-confirm={t("workflows.deleteTitle", { name })} onClick={confirm}>
            {t("workflows.deleteConfirm")}
          </Button>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
