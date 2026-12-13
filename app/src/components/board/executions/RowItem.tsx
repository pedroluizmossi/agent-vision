import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import type { PlannedWorkItem, PlannedWorkLink, Task } from "@/api";
import { itemNumber } from "@/lib/work-item-sources";
import { WorkItemLink } from "@/components/WorkItems";
import { WORK_KIND_ICON } from "@/components/WorkTrail";
import { defineControl } from "@/lib/control-actions";

const openItemAction = defineControl("rowItem.openItem", "executions.openItem");


/** O item planejado da execução; sem item, "avulsa" e o work item de onde ela saiu, se houver. */
export function RowItem({
  task,
  item,
  feature,
  link,
  onItem,
}: {
  task: Task;
  item: PlannedWorkItem | undefined;
  /** A feature (ou o épico) acima do item. */
  feature: string | undefined;
  link: PlannedWorkLink | undefined;
  onItem: (id: string) => void;
}) {
  const { t } = useTranslation();
  if (!item) {
    return (
      <span className="text-muted-fg flex min-w-0 flex-col text-xs">
        <span>{t("executions.loose")}</span>
        {task.source && <WorkItemLink source={task.source} />}
      </span>
    );
  }
  const Icon = WORK_KIND_ICON[item.kind];
  const number = link && itemNumber(link.provider, link.item);
  const kind = t(`plannedWork.kind.${item.kind}`);
  return (
    <Button
      aria-label={t("executions.openItem", { title: [number, item.title].filter(Boolean).join(" ") })}
      title={`${kind}: ${item.title}`}
      {...openItemAction.button(() => onItem(item.id))}
      className="h-auto min-h-0 w-full min-w-0 flex-col items-start gap-0 border-transparent bg-transparent p-0 text-xs font-normal shadow-none hover:underline"
    >
      <span className="flex max-w-full min-w-0 items-center gap-1">
        <Icon aria-hidden className="text-muted-fg size-3 shrink-0" />
        {number && <span className="shrink-0 font-medium tabular-nums">{number}</span>}
        <span className="truncate">{item.title}</span>
      </span>
      {feature && <span className="text-muted-fg max-w-full truncate">{feature}</span>}
    </Button>
  );
}
