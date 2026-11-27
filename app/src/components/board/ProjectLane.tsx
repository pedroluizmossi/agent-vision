import { COLUMNS, type BoardFilter } from "@/lib/board";
import { useBoardCounts } from "@/lib/daemon";
import { BoardColumns } from "./BoardColumns";
import { LaneShell } from "./LaneShell";
import { columnTotal, type ColumnsView } from "./board-view";

/** Menos cartões por coluna quando o quadro mostra um projeto por faixa. */
const LANE_PAGE = 10;

/** Um projeto no modo agrupado por projeto, com as próprias consultas. */
export function ProjectLane({
  name,
  filter,
  open,
  onOpenChange,
  view,
}: {
  name: string;
  filter: BoardFilter;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  view: ColumnsView;
}) {
  const counts = useBoardCounts(filter).data;
  const totals = counts && Object.fromEntries(COLUMNS.map((c) => [c, columnTotal(counts, c) ?? 0]));
  const total = totals ? COLUMNS.reduce((sum, c) => sum + (totals[c] ?? 0), 0) : undefined;
  // Projeto sem nada no recorte atual só ocupa espaço.
  if (total === 0) return null;
  return (
    <LaneShell name={name} totals={totals} open={open} onOpenChange={onOpenChange}>
      <BoardColumns filter={filter} pageSize={LANE_PAGE} {...view} showProject={false} lane className="p-2" />
    </LaneShell>
  );
}
