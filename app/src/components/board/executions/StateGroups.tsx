import { useTranslation } from "react-i18next";
import { COLUMNS, type BoardFilter } from "@/lib/board";
import { useBoardCounts } from "@/lib/daemon";
import { ColumnsState } from "./ColumnsState";
import { ExecutionsList } from "./ExecutionsList";
import { useColumnQueries, type ListView } from "./list-view";

/** A lista por estado de um recorte, com as próprias consultas e os totais do daemon. */
export function StateGroups({
  filter,
  pageSize,
  label,
  showProject,
  view,
}: {
  filter: BoardFilter;
  pageSize: number;
  label?: string;
  showProject: boolean;
  view: ListView;
}) {
  const { t } = useTranslation();
  const counts = useBoardCounts(filter).data;
  const { queries, lists, byId } = useColumnQueries(filter, pageSize);
  if (COLUMNS.every((c) => queries[c].isSuccess && lists[c].length === 0 && !counts?.[c])) {
    return <p className="text-muted-fg py-2 text-sm">{t("board.noTasks")}</p>;
  }
  return (
    <>
      <ColumnsState queries={queries} />
      <ExecutionsList
        label={label ?? t("board.label")}
        lists={lists}
        byId={byId}
        counts={counts}
        queries={queries}
        showProject={showProject}
        view={view}
      />
    </>
  );
}
