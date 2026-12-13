import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Checkbox, CheckboxIndicator } from "@ui-sdk/react/checkbox";
import { Field, FieldLabel } from "@ui-sdk/react/field";
import type { PlannedWorkItem } from "@/api";
import {
  AlertDialog, AlertDialogBackdrop, AlertDialogClose, AlertDialogContent, AlertDialogDescription, AlertDialogTitle, AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { defineControl } from "@/lib/control-actions";

const markDoneConfirmAction = defineControl("markDone.markDoneConfirm", "plannedWork.markDoneConfirm");


export function canMarkDone(item: PlannedWorkItem, children: number) {
  return !item.execution_id && (item.status === "open" || item.status === "in_progress") &&
    (item.kind === "task" || children === 0);
}

export function MarkDone({ item, disabled, onConfirm, dismiss }: { dismiss?: () => void; item: PlannedWorkItem; disabled: boolean; onConfirm: (integrated: boolean) => void }) {
  const { t } = useTranslation();
  const [integrated, setIntegrated] = useState(false);
  const description = t("plannedWork.markDoneDescription");
  return (
    <AlertDialog open={dismiss ? true : undefined} onOpenChange={(next) => { setIntegrated(false); if (!next) dismiss?.(); }}>
      {!dismiss && <AlertDialogTrigger data-variant="ghost" disabled={disabled}>{t("plannedWork.markDone")}</AlertDialogTrigger>}
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <AlertDialogTitle>{t("plannedWork.markDoneQuestion", { title: item.title })}</AlertDialogTitle>
        <AlertDialogDescription>{description}</AlertDialogDescription>
        {item.integration_required && (
          <Field className="flex-row items-center gap-2">
            <Checkbox checked={integrated} onCheckedChange={(value) => setIntegrated(value === true)}><CheckboxIndicator /></Checkbox>
            <FieldLabel>{t("plannedWork.confirmIntegration")}</FieldLabel>
          </Field>
        )}
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose data-variant="solid" value="confirm" {...markDoneConfirmAction.button(() => onConfirm(integrated), { disabled: item.integration_required && !integrated, confirm: description })}>
            {t("plannedWork.markDoneConfirm")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
