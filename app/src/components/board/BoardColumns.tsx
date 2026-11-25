import type { BoardFilter } from "@/lib/board";
import { useBoardCounts } from "@/lib/daemon";
import { ColumnsGrid } from "./ColumnsGrid";
import { useColumnQueries, type ColumnsView } from "./board-view";

export function BoardColumns({
  filter,
  pageSize,
  ...rest
}: ColumnsView & {
  filter: BoardFilter;
  pageSize: number;
  showProject: boolean;
  lane?: boolean;
  className?: string;
}) {
  const counts = useBoardCounts(filter).data;
  const { queries, lists, byId } = useColumnQueries(filter, pageSize);
  return <ColumnsGrid lists={lists} byId={byId} counts={counts} queries={queries} {...rest} />;
}
