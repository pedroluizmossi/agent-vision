import { COLUMNS, type BoardFilter } from "@/lib/board";
import { useBoardCounts } from "@/lib/daemon";
import { Lane } from "./Lane";
import type { ListView } from "./list-view";
import { StateGroups } from "./StateGroups";

/** Menos linhas por estado quando a lista mostra um projeto por faixa. */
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
  view: ListView;
}) {
  const counts = useBoardCounts(filter).data;
  // Projeto sem nada no recorte atual só ocupa espaço.
  if (counts && COLUMNS.every((c) => !counts[c])) return null;
  return (
    <Lane name={name} totals={counts} open={open} onOpenChange={onOpenChange}>
      <StateGroups filter={filter} pageSize={LANE_PAGE} label={name} showProject={false} view={view} />
    </Lane>
  );
}
