import { useState } from "react";
import { useTranslation } from "react-i18next";
import {
  AlertDialog,
  AlertDialogBackdrop,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@ui-sdk/react/alert-dialog";
import { toast } from "@ui-sdk/react/toast";
import { OctagonXIcon } from "lucide-react";
import { api } from "@/api";
import { useDialogAction } from "@/lib/actions";
import { defineControl } from "@/lib/control-actions";

const confirmAction = defineControl("stopAllButton.confirm", "stopAll.confirm");


/** Para todas as tarefas ativas (de um projeto ou de todos), depois de confirmar. */
export function StopAllButton({ project, active, dismiss }: { dismiss?: () => void; project?: { id: string; name: string }; active: number }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(!!dismiss);
  // Na paleta, "Parar todas as tarefas" abre a confirmação global.
  useDialogAction(project ? null : "tasks.stopAll", () => setOpen(true));
  const stop = async () => {
    try {
      const { cancelled } = await api.cancelAll(project?.id);
      toast.success(t("stopAll.done", { count: cancelled }));
    } catch (e) {
      toast.error(t("stopAll.error"), { description: e instanceof Error ? e.message : undefined });
    }
  };
  return (
    <AlertDialog open={open} onOpenChange={(next) => { setOpen(next); if (!next) dismiss?.(); }}>
      {project && !dismiss && (
        <AlertDialogTrigger disabled={active === 0} className="text-failed">
          <OctagonXIcon aria-hidden /> {t("stopAll.button")}
        </AlertDialogTrigger>
      )}
      <AlertDialogBackdrop />
      <AlertDialogContent className="modal-confirm">
        <div className="space-y-1">
          <AlertDialogTitle className="text-lg font-semibold">
            {project ? t("stopAll.titleProject", { name: project.name }) : t("stopAll.title")}
          </AlertDialogTitle>
          <AlertDialogDescription className="text-muted-fg text-sm">{t("stopAll.description", { count: active })}</AlertDialogDescription>
        </div>
        <div className="flex justify-end gap-2">
          <AlertDialogClose>{t("projects.cancel")}</AlertDialogClose>
          <AlertDialogClose value="confirm" className="text-failed" {...confirmAction.button(() => void stop())}>
            {t("stopAll.confirm")}
          </AlertDialogClose>
        </div>
      </AlertDialogContent>
    </AlertDialog>
  );
}
