import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { COLUMNS, groupByLabel, type BoardFilter, type Column } from "@/lib/board";
import { BOARD_PAGE } from "@/lib/daemon";
import { ExecutionsList } from "./ExecutionsList";
import { Lane } from "./Lane";
import { useColumnQueries, type ListView } from "./list-view";
import { defineControl } from "@/lib/control-actions";

const moreAction = defineControl("labelLanes.more", "contextMenu.actions");


/**
 * Faixas por etiqueta. O daemon não filtra "sem etiqueta", então a lista carrega os estados
 * uma vez e reparte o que veio (`groupByLabel`); carregar mais vale para todas as faixas.
 */
export function LabelLanes({
  filter,
  showProject,
  lane,
  view,
}: {
  filter: BoardFilter;
  showProject: boolean;
  lane: (id: string) => { open: boolean; onOpenChange: (open: boolean) => void };
  view: ListView;
}) {
  const { t } = useTranslation();
  const { queries, byId } = useColumnQueries(filter, BOARD_PAGE);
  const lanes = useMemo(
    () => groupByLabel(Object.fromEntries(COLUMNS.map((c) => [c, queries[c].data ?? []])) as Record<Column, Task[]>),
    // As consultas mudam de identidade a cada render; o que importa são os dados.
    COLUMNS.map((column) => queries[column].data),
  );
  const pending = COLUMNS.filter((c) => queries[c].hasNextPage);
  const fetching = COLUMNS.some((c) => queries[c].isFetchingNextPage);

  return (
    <div className="flex flex-col gap-3">
      {COLUMNS.every((c) => queries[c].isSuccess) && lanes.length === 0 && (
        <p className="text-muted-fg text-sm">{t("board.noTasks")}</p>
      )}
      {lanes.map(({ label, lists }) => {
        const id = label === null ? "nolabel" : `label:${label}`;
        const name = label ?? t("board.noLabel");
        const totals = Object.fromEntries(COLUMNS.map((c) => [c, lists[c].length]));
        return (
          <Lane key={id} name={name} totals={totals} {...lane(id)}>
            <ExecutionsList label={name} lists={lists} byId={byId} showProject={showProject} view={view} />
          </Lane>
        );
      })}
      {pending.length > 0 && (
        <Button
          {...moreAction.button(() => pending.forEach((c) => void queries[c].fetchNextPage()), { disabled: fetching })}
          className="self-center text-xs"
        >
          {t(fetching ? "board.loadingMore" : "board.loadMoreAll")}
        </Button>
      )}
    </div>
  );
}
