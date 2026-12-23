import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { WorkflowIcon } from "lucide-react";
import type { Task } from "@/api";
import { WORKFLOW_NAME_META, WORKFLOW_RUN_META } from "@/lib/workflows";
import { validateRootSearch } from "@/router-search";

/** O selo no cabeçalho da tarefa que é passo de um workflow, com o caminho de volta para a execução. */
export function WorkflowOriginBadge({ task }: { task: Pick<Task, "meta"> }) {
  const { t } = useTranslation();
  const run = task.meta?.[WORKFLOW_RUN_META];
  if (!run) return null;
  const name = task.meta?.[WORKFLOW_NAME_META] ?? run.slice(0, 8);
  return (
    <Link to="/workflows" search={(s) => ({ ...validateRootSearch(s), tab: "runs", run })} title={t("workflows.stepOf", { name })}
      className="border-line text-muted-fg hover:text-fg hover:border-input rounded-pill inline-flex max-w-72 min-w-0 items-center gap-1.5 border px-2 py-0.5 text-xs no-underline">
      <WorkflowIcon aria-hidden className="size-3.5 shrink-0" />
      <span className="sr-only">{t("workflows.stepOf", { name })}</span>
      <span aria-hidden className="truncate">{name}</span>
    </Link>
  );
}
