import { useTranslation } from "react-i18next";
import { count } from "@/lib/format";

export function FileLineCounts({ added, removed, partial }: { added: number | null; removed: number | null; partial?: boolean }) {
  const { t } = useTranslation();
  if (added == null || removed == null) {
    return <span className="text-muted-fg shrink-0" title={t("transcript.linesUnavailable")}>—</span>;
  }
  return (
    <span className="shrink-0 whitespace-nowrap font-mono tabular-nums" title={partial ? t("transcript.linesPartial") : undefined}>
      {partial && <span className="text-muted-fg">{t("transcript.linesPartialLabel")} </span>}
      <span className="text-completed">+{count(added)}</span>{" "}
      <span className="text-failed">−{count(removed)}</span>
    </span>
  );
}
