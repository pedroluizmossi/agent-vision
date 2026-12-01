import { useTranslation } from "react-i18next";
import { isSettled, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { duration, relative } from "@/lib/format";

/** O tempo correndo ou há quanto acabou: separado da linha para o relógio não refazer o resto. */
export function RowTime({ task }: { task: Task }) {
  const { t } = useTranslation();
  const settled = isSettled(task.status);
  const now = useNow(settled ? 30_000 : 1000);
  const ran = duration(task, now);
  if (!settled) return <span>{ran}</span>;
  const label = task.started_at ? t("board.ranFor", { duration: ran }) : undefined;
  return (
    <span title={label}>
      {relative(task.finished_at ?? task.created_at, now)}
      {label && <span className="sr-only">{label}</span>}
    </span>
  );
}
