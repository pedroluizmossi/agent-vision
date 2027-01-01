import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { COLUMNS, type Column } from "@/lib/board";
import type { ColumnQuery } from "./list-view";

/** O que as consultas dos estados ainda não trouxeram: sem isto, uma falha pareceria um quadro vazio. */
export function ColumnsState({ queries }: { queries: Record<Column, ColumnQuery> }) {
  const { t } = useTranslation();
  const failed = COLUMNS.filter((column) => queries[column].isError);
  if (failed.length > 0) {
    return (
      <p role="alert" className="text-failed flex flex-wrap items-center gap-2 py-2 text-sm">
        {t("board.loadError")}
        <Button onClick={() => failed.forEach((column) => void queries[column].refetch())} className="h-auto px-2 py-1 text-xs">
          {t("board.loadRetry")}
        </Button>
      </p>
    );
  }
  return COLUMNS.some((column) => queries[column].isPending)
    ? <p role="status" className="text-muted-fg py-2 text-sm">{t("board.loading")}</p>
    : null;
}
