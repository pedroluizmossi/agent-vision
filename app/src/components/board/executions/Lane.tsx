import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronRightIcon } from "lucide-react";
import { COLUMNS, type Column } from "@/lib/board";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { StatusDot } from "@/components/StatusBadge";

/** Uma faixa recolhível: resumo por estado no cabeçalho e o conteúdo só quando aberta. */
export function Lane({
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
  children: ReactNode;
}) {
  const { t } = useTranslation();
  return (
    <Collapsible open={open} onOpenChange={onOpenChange} className="border-line rounded-lg border">
      <CollapsibleTrigger className="h-auto w-full justify-start gap-2 border-0 bg-transparent px-3 py-2 text-start">
        <ChevronRightIcon aria-hidden className={cx("size-4 shrink-0", open && "rotate-90")} />
        <span className="min-w-0 truncate font-semibold">{name}</span>
        <span className="text-muted-fg ms-auto flex flex-wrap items-center gap-3 text-xs font-normal tabular-nums">
          {COLUMNS.map((column) => {
            const n = totals?.[column] ?? 0;
            return (
              n > 0 && (
                <span key={column} className="inline-flex items-center gap-1">
                  <StatusDot status={column} />
                  <span className="sr-only">{t(`task.status.${column}`)}:</span>
                  {count(n)}
                </span>
              )
            );
          })}
        </span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <div className="border-line border-t">{children}</div>
      </CollapsiblePanel>
    </Collapsible>
  );
}
