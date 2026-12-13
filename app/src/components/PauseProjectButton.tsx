import { MenuItem } from "@ui-sdk/react/menu";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import { PauseIcon, PlayIcon } from "lucide-react";
import { api, type Project } from "@/api";
import { defineControl } from "@/lib/control-actions";

const toggleAction = defineControl("pauseProjectButton.toggle", "contextMenu.actions");


/** Pausa (tarefas novas esperam na fila) ou retoma o projeto. */
export function PauseProjectButton({ menu, project }: { menu?: boolean; project: Project }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const paused = !!project.paused;
  const toggle = () =>
    api.pauseProject(project.id, !paused).then(
      () => {
        void qc.invalidateQueries({ queryKey: ["projects"] });
        toast.success(t(paused ? "pause.resumed" : "pause.paused", { name: project.name }));
      },
      (e: Error) => toast.error(t("pause.error"), { description: e.message }),
    );
  const toggleActionProps = toggleAction.bind(() => void toggle());
  if (menu) return <MenuItem {...toggleActionProps.item}>{t(paused ? "pause.resume" : "pause.pause")}</MenuItem>;
  return (
    <Button aria-pressed={paused} {...toggleActionProps.button} title={t("pause.hint")}>
      {paused ? <PlayIcon aria-hidden /> : <PauseIcon aria-hidden />} {t(paused ? "pause.resume" : "pause.pause")}
    </Button>
  );
}
