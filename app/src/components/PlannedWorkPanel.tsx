// Bloco da visão geral: itens planejados que esperam alguém (revisão do usuário ou decisão pedida
// pelo agent). Cada linha abre o item na visão Trabalho do projeto.
import { useTranslation } from "react-i18next";
import { useProjects } from "@/lib/daemon";
import { count } from "@/lib/format";
import { cx } from "@/lib/cx";
import { needsAttention, useWorkIndex } from "@/lib/planned-work";
import { WORK_KIND_ICON, WORK_STATUS_TEXT, WorkLink } from "./WorkTrail";

const ROWS = 6;

export function PlannedWorkPanel() {
  const { t } = useTranslation();
  const index = useWorkIndex(true);
  const projects = useProjects().data ?? [];
  // Revisão antes da espera: é o que só o usuário destrava.
  const list = needsAttention(index.items).sort((a, b) => Number(b.status === "in_review") - Number(a.status === "in_review"));
  const title = t("home.plannedWork");
  return (
    <section aria-label={title} className="min-w-0">
      <h2 className="flex items-baseline gap-2 text-sm font-semibold">
        {title}
        {list.length > 0 && <span className="text-muted-fg font-normal tabular-nums">{count(list.length)}</span>}
      </h2>
      <p className="text-muted-fg mt-0.5 text-xs">{t("home.plannedWorkHint")}</p>
      {list.length === 0 ? (
        <p className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">{t("home.plannedWorkEmpty")}</p>
      ) : (
        <ul className="mt-2 flex flex-col gap-1.5">
          {list.slice(0, ROWS).map((item) => {
            const Icon = WORK_KIND_ICON[item.kind];
            const project = projects.find((p) => p.id === item.project_id);
            return (
              <li key={item.id}>
                <WorkLink item={item} view="work" className="border-line hover:bg-muted flex min-w-0 flex-col gap-0.5 rounded-lg border px-3 py-2 text-sm no-underline">
                  <span className="flex min-w-0 items-center gap-2">
                    <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
                    <span className="sr-only">{t(`plannedWork.kind.${item.kind}`)}: </span>
                    <span className="min-w-0 flex-1 truncate font-medium">{item.title}</span>
                    <span className={cx("shrink-0 text-xs font-medium", WORK_STATUS_TEXT[item.status])}>
                      {t(`plannedWork.status.${item.status}`)}
                    </span>
                  </span>
                  {(project || item.note) && (
                    <span className="text-muted-fg truncate ps-5.5 text-xs">
                      {[project?.name, item.status === "waiting" ? item.note : null].filter(Boolean).join(" · ")}
                    </span>
                  )}
                </WorkLink>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
