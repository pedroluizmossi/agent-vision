import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { BanIcon, CalendarClockIcon, CornerDownRightIcon, MessageSquareIcon } from "lucide-react";
import type { WorkItem } from "@/api";
import { cx } from "@/lib/cx";
import { age, count, dateTime, dueInstant, localDay } from "@/lib/format";
import { dueState, isBlockedTag } from "@/lib/work-item-list";
import type { SourceTasksSummary } from "@/lib/work-items";
import { RunLabel } from "./WorkItemRuns";

/** Há quanto tempo o item está no estado (ou, sem esse dado, mudou). */
export function WorkItemAge({ item, now }: { item: WorkItem; now: number }) {
  const { t } = useTranslation();
  const since = item.state_changed_at ?? item.updated_at;
  if (!since) return null;
  const title = [
    item.state_changed_at && t("workItems.inState", { date: dateTime(item.state_changed_at) }),
    item.updated_at && t("workItems.updated", { date: dateTime(item.updated_at) }),
  ].filter(Boolean).join("\n");
  return <time dateTime={since} title={title}>{age(since, now)}</time>;
}

/** As linhas embaixo do título, iguais na janela Work items e na Entrada: dados, execuções, pai, prazo e comentários. */
export function WorkItemMeta({ item, context, parent, place, showAssignees, blockedTags, now, summary, side, number = item.id }: {
  item: WorkItem;
  context: readonly string[];
  parent: string | null;
  place: string | null;
  showAssignees: boolean;
  blockedTags: readonly string[];
  now: number;
  summary: SourceTasksSummary | undefined;
  /** No fim da primeira linha, numa coluna estreita. */
  side?: ReactNode;
  number?: ReactNode;
}) {
  const { t } = useTranslation();
  const blocks = item.labels.filter((label) => isBlockedTag(label, blockedTags));
  const due = item.due_at ? dueState(item.due_at, now) : null;
  const meta = [
    ...(item.priority !== null ? [t("workItems.priorityShort", { priority: item.priority })] : []),
    ...(place ? [place] : []),
    ...context,
    ...(showAssignees ? item.assignees : []),
    ...item.labels.filter((label) => !blocks.includes(label)),
  ];
  return (
    <>
      <span className={cx("text-muted-fg flex min-w-0 items-center gap-x-2 text-xs", !side && "flex-wrap")}>
        <span className="min-w-0 truncate">
          <span aria-hidden={number === item.id || undefined} className="tabular-nums">{number}</span>
          {meta.length > 0 && ` · ${meta.join(" · ")}`}
        </span>
        {(item.blocked || blocks.length > 0) && (
          <span title={blocks.join(", ") || undefined} className="text-failed inline-flex shrink-0 items-center gap-1">
            <BanIcon aria-hidden className="size-3" />
            {!item.blocked && blocks.length === 1 ? blocks[0] : t("workItems.blocked")}
          </span>
        )}
        {side && <span className="ms-auto flex shrink-0 items-center gap-2 tabular-nums">{side}</span>}
      </span>
      {summary && (summary.status || summary.mentions.length > 0) && <RunLabel summary={summary} now={now} />}
      {(item.parent || due || !!item.comment_count) && (
        <span className="text-muted-fg flex min-w-0 items-center gap-x-2 text-xs">
          {item.parent && (
            <span title={item.parent.title} className="inline-flex min-w-0 items-center gap-1">
              <CornerDownRightIcon aria-hidden className="size-3 shrink-0" />
              <span className="sr-only">{t("workItems.parent")}: </span>
              <span className="truncate">{parent ?? item.parent.title}</span>
            </span>
          )}
          {due && (
            <span className={cx("inline-flex shrink-0 items-center gap-1 tabular-nums", due === "late" ? "text-failed" : due === "soon" && "text-cancelled")}>
              <CalendarClockIcon aria-hidden className="size-3" />
              {t(due === "late" ? "workItems.dueLate" : "workItems.due", { date: localDay(dueInstant(item.due_at!)) })}
            </span>
          )}
          {!!item.comment_count && (
            <span className="inline-flex shrink-0 items-center gap-1 tabular-nums" title={t("workItems.commentCount", { count: item.comment_count })}>
              <MessageSquareIcon aria-hidden className="size-3" />
              <span aria-hidden>{count(item.comment_count)}</span>
              <span className="sr-only">{t("workItems.commentCount", { count: item.comment_count })}</span>
            </span>
          )}
        </span>
      )}
    </>
  );
}
