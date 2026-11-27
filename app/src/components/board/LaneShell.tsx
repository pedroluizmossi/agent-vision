import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { COLUMNS, type Column } from "@/lib/board";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { COLUMN_BG, useColumnLabel } from "./board-view";

/** Uma faixa recolhível: resumo por coluna no cabeçalho e o conteúdo só quando aberta. */
export function LaneShell({
  name,
  totals,
  open,
  onOpenChange,
  children,
}: {
  name: string;
  totals: Partial<Record<Column, number>> | undefined;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  children: React.ReactNode;
}) {
  const label = useColumnLabel();
  return (
    <Collapsible open={open} onOpenChange={onOpenChange} className="border-line rounded-xl border">
      <CollapsibleTrigger className="h-auto w-full justify-start gap-2 border-0 bg-transparent px-3 py-2 text-start">
        {open ? <ChevronDownIcon aria-hidden className="size-4" /> : <ChevronRightIcon aria-hidden className="size-4" />}
        <span className="min-w-0 truncate font-semibold">{name}</span>
        <span className="text-muted-fg ms-auto flex flex-wrap items-center gap-3 text-xs font-normal tabular-nums">
          {COLUMNS.map((column) => {
            const n = totals?.[column] ?? 0;
            return (
              n > 0 && (
                <span key={column} className="inline-flex items-center gap-1">
                  <span aria-hidden className={cx("size-2 rounded-pill", COLUMN_BG[column])} />
                  <span className="sr-only">{label(column)}:</span>
                  {count(n)}
                </span>
              )
            );
          })}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel className="border-line border-t">{open && children}</CollapsiblePanel>
    </Collapsible>
  );
}
