import { runAction } from "@/lib/actions";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ActivityIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { useTaskCounts } from "@/lib/daemon";
import { isRunning, useJobs } from "@/lib/jobs";
import { hasProcess, useServices } from "@/lib/services";
import { isVisible, useLayout } from "@/lib/tool-windows";

/**
 * Quantas coisas rodam agora (jobs, tarefas e serviços); abre a janela Atividade. Fica no topo, fora do
 * contexto das preferências: quem monta passa a de contar subtarefas.
 */
export function ActivityButton({ countSubtasks }: { countSubtasks: boolean }) {
  const { t } = useTranslation();
  const layout = useLayout();
  const jobs = useJobs().data?.filter(isRunning).length ?? 0;
  const tasks = useTaskCounts(countSubtasks).data?.running ?? 0;
  const services = useServices().data?.filter((service) => hasProcess(service.status)).length ?? 0;
  const total = jobs + tasks + services;
  const label = total > 0 ? t("activity.running", { count: total }) : t("activity.title");
  return (
    <Button
      aria-label={label}
      title={label}
      aria-pressed={isVisible(layout, "activity")}
      onClick={() => runAction("view.toggleActivity", undefined, "button")}
      className="text-muted-fg aria-pressed:bg-muted aria-pressed:text-fg gap-1 border-transparent bg-transparent px-1.5 shadow-none"
    >
      <ActivityIcon aria-hidden className={cx(jobs > 0 && "text-running motion-safe:animate-pulse")} />
      {total > 0 && <span aria-hidden className="text-xs tabular-nums">{total}</span>}
    </Button>
  );
}
