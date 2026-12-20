import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { XIcon } from "lucide-react";
import type { PlannedWorkItem, Project } from "@/api";
import { cx } from "@/lib/cx";
import { WORK_KIND_ICON, WORK_STATUS_TEXT, WorkLink } from "./WorkTrail";

export function PlannedWorkRow({
  item,
  projects,
  onDismiss,
}: {
  item: PlannedWorkItem;
  projects: Project[];
  onDismiss?: () => void;
}) {
  const { t } = useTranslation();
  const Icon = WORK_KIND_ICON[item.kind];
  const project = projects.find((p) => p.id === item.project_id);
  return (
    <li
      data-flip-id={`work-${item.id}`}
      className="border-line hover:bg-muted relative flex items-center gap-2 rounded-lg border px-3 py-2 text-sm transition-colors"
    >
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex min-w-0 items-center gap-2">
          <Icon aria-hidden className="text-muted-fg size-3.5 shrink-0" />
          <span className="sr-only">{t(`plannedWork.kind.${item.kind}`)}: </span>
          <WorkLink
            item={item}
            view="work"
            className="min-w-0 flex-1 truncate font-medium no-underline after:absolute after:inset-0"
          >
            {item.title}
          </WorkLink>
          <span className={cx("shrink-0 text-xs font-medium", WORK_STATUS_TEXT[item.status])}>
            {t(`plannedWork.status.${item.status}`)}
          </span>
        </span>
        {(project || item.note) && (
          <span className="text-muted-fg truncate ps-5.5 text-xs">
            {[project?.name, item.status === "waiting" ? item.note : null].filter(Boolean).join(" · ")}
          </span>
        )}
      </div>
      {onDismiss && (
        <Button
          type="button"
          onClick={onDismiss}
          aria-label={t("home.dismissItem", { title: item.title })}
          title={t("home.dismiss")}
          className="text-muted-fg hover:text-fg relative z-1 shrink-0 border-transparent bg-transparent px-1.5 shadow-none"
        >
          <XIcon aria-hidden className="size-3.5" />
        </Button>
      )}
    </li>
  );
}
