import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import type { Task } from "@/api";
import { COLUMNS, groupByLabel, type BoardFilter, type Column } from "@/lib/board";
import { BOARD_PAGE } from "@/lib/daemon";
import { ColumnsGrid } from "./ColumnsGrid";
import { LaneShell } from "./LaneShell";
import { useColumnQueries, type ColumnsView } from "./board-view";

/**
 * Faixas por etiqueta. O daemon não filtra "sem etiqueta", então o quadro carrega as colunas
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
  view: ColumnsView;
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
  const loading = COLUMNS.some((c) => queries[c].isPending);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4 md:px-8">
      {!loading && lanes.length === 0 && <p className="text-muted-fg text-sm">{t("board.noTasks")}</p>}
      {lanes.map(({ label, lists }) => {
        const id = label === null ? "nolabel" : `label:${label}`;
        const totals = Object.fromEntries(COLUMNS.map((c) => [c, lists[c].length]));
        return (
          <LaneShell key={id} name={label ?? t("board.noLabel")} totals={totals} {...lane(id)}>
            <ColumnsGrid lists={lists} byId={byId} {...view} showProject={showProject} lane className="p-2" />
          </LaneShell>
        );
      })}
      {pending.length > 0 && (
        <Button
          onClick={() => pending.forEach((c) => void queries[c].fetchNextPage())}
          disabled={fetching}
          className="self-center text-xs"
        >
          {t(fetching ? "board.loadingMore" : "board.loadMoreAll")}
        </Button>
      )}
    </div>
  );
}
