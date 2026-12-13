import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Toolbar, ToolbarButton, ToolbarSeparator } from "@ui-sdk/react/toolbar";
import { GitMergeIcon, RotateCcwIcon, SquareIcon, Trash2Icon, XIcon } from "lucide-react";
import { BULK_ACTIONS, bulkTargets, type BulkAction } from "@/lib/bulk";
import { cx } from "@/lib/cx";
import { useBulkActions } from "@/lib/task-actions";
import { BulkMessage } from "./BulkMessage";
import type { Selection } from "./list-view";
import { defineControl } from "@/lib/control-actions";

const applyAction = defineControl("bulkBar.apply", "contextMenu.actions");
const clearAction = defineControl("bulkBar.clear", "board.bulk.clear");


const BULK_ICON: Record<BulkAction, typeof SquareIcon> = {
  cancel: SquareIcon,
  retry: RotateCcwIcon,
  merge: GitMergeIcon,
  delete: Trash2Icon,
};

const BULK_CONFIRM: Partial<Record<BulkAction, string>> = {
  cancel: "board.bulk.confirm.cancel",
  merge: "board.bulk.confirm.merge",
  delete: "board.bulk.confirm.delete",
};

export function BulkBar({ selection }: { selection: Selection }) {
  const { t } = useTranslation();
  const run = useBulkActions();
  const [busy, setBusy] = useState(false);
  const tasks = selection.tasks();

  const act = async (action: BulkAction) => {
    setBusy(true);
    try {
      const result = await run(action, tasks);
      // As que falharam continuam marcadas, para tentar de novo.
      selection.set(result.done.map((task) => task.id), false);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Toolbar
      aria-label={t("board.bulk.label")}
      className="border-line bg-bg flex shrink-0 flex-wrap items-center gap-2 border-t px-4 py-2 md:px-8"
    >
      <span role="status" className="me-auto text-sm font-medium tabular-nums">
        {t("board.bulk.selected", { count: selection.selected.size })}
      </span>
      {BULK_ACTIONS.map((action) => {
        const n = bulkTargets(action, tasks).length;
        const Icon = BULK_ICON[action];
        const confirm = BULK_CONFIRM[action];
        return (
          <ToolbarButton
            key={action}
            {...applyAction.button(() => void act(action), { disabled: busy || n === 0, confirm: confirm && t(confirm) })}
            className={cx((action === "cancel" || action === "delete") && "text-failed")}
          >
            <Icon aria-hidden className="size-3.5" />
            {t(`board.bulk.${action}`, { n })}
          </ToolbarButton>
        );
      })}
      <BulkMessage tasks={tasks} disabled={busy} onDone={(ids) => selection.set(ids, false)} />
      <ToolbarSeparator />
      <ToolbarButton {...clearAction.button(() => selection.set([...selection.selected], false))}>
        <XIcon aria-hidden className="size-3.5" />
        {t("board.bulk.clear")}
      </ToolbarButton>
    </Toolbar>
  );
}
