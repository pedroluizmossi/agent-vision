import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ChevronsLeftRightIcon, ChevronsRightLeftIcon } from "lucide-react";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import type { INBOX, WorkColumn } from "./model";
import { defineControl } from "@/lib/control-actions";

const toggleAction = defineControl("columnTitle.toggle", "contextMenu.actions");


const DOT: Record<WorkColumn | typeof INBOX, string> = {
  inbox: "border border-muted-fg",
  open: "bg-queued",
  in_progress: "bg-running",
  attention: "bg-review",
  accepted: "bg-completed",
};

/** O cabeçalho de uma coluna: recolher, nome e contagem. */
export function ColumnTitle({ column, total, folded, onToggle, children }: {
  column: WorkColumn | typeof INBOX;
  total: number;
  folded: boolean;
  onToggle: () => void;
  children?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const name = t(`boardWork.column.${column}`);
  const toggle = t(folded ? "board.expand" : "board.collapse", { list: name });
  const Icon = folded ? ChevronsLeftRightIcon : ChevronsRightLeftIcon;
  return (
    <h2 className={cx("flex min-w-0 items-center gap-2 px-2 pt-2 pb-1 text-sm font-semibold", folded && "flex-col")}>
      <Button
        aria-expanded={!folded}
        aria-label={toggle}
        title={toggle}
        {...toggleAction.button(onToggle)}
        className="text-muted-fg size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
      >
        <Icon aria-hidden className="size-3.5" />
      </Button>
      <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", DOT[column])} />
      <span className={cx("truncate", folded && "[writing-mode:vertical-rl]")}>{name}</span>
      <span className={cx("text-muted-fg text-xs font-normal tabular-nums", !folded && "ms-auto")}>{count(total)}</span>
      {!folded && children}
    </h2>
  );
}
