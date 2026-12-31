import { memo } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { PlannedWorkItem, Project } from "@/api";
import { WORK_KIND_ICON } from "@/components/WorkTrail";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import type { WorkIndex } from "@/lib/planned-work";
import { useProviders } from "@/lib/providers";
import { itemNumber, sourceBrand } from "@/lib/work-item-sources";
import { BoardCard } from "../board-parts";
import { WorkActions, WorkMenu } from "../plan/WorkActions";
import { Execution } from "./Execution";
import { featureOf, pendingDependencies } from "./model";

export const CARD = cx(
  "av-enter border-line bg-bg relative flex shrink-0 cursor-grab touch-none flex-col gap-1.5 rounded-lg border px-2.5 py-2 select-none",
  "hover:border-input data-dragging:border-dashed data-dragging:opacity-40",
);

/** O número do item externo, com link para a página dele. */
export function ExternalNumber({ provider, id, url, label }: { provider: string; id: string; url: string; label?: string }) {
  const { t } = useTranslation();
  useProviders();
  const number = label ?? itemNumber(provider, id);
  if (!url) return <span className="relative tabular-nums">{number}</span>;
  return (
    <a
      href={url}
      draggable={false}
      data-brand={sourceBrand(provider)}
      title={t("workItems.open", { title: number })}
      onClick={(e) => {
        e.preventDefault();
        openExternal(url).catch((error: Error) => toast.error(t("workItems.openError"), { description: error.message }));
      }}
      className="text-brand relative z-1 truncate font-medium tabular-nums no-underline hover:underline"
    >
      {number}
    </a>
  );
}

/** Em `memo`: digitar na Entrada e arrastar um cartão refazem o quadro, mas não os cartões que não mudaram. */
export const WorkCard = memo(function WorkCard({ item, index, project, current, onItem }: {
  item: PlannedWorkItem;
  index: WorkIndex;
  /** Presente quando o quadro mostra mais de um projeto. */
  project?: Project;
  /** Aberto no painel de detalhe. */
  current: boolean;
  onItem: (id: string | null) => void;
}) {
  const { t } = useTranslation();
  const Icon = WORK_KIND_ICON[item.kind];
  const link = index.links.get(item.id);
  const feature = item.kind === "task" ? featureOf(index, item) : undefined;
  const place = [feature?.title, project?.name].filter(Boolean).join(" · ");
  const pending = item.status === "accepted" ? [] : pendingDependencies(index, item);
  const attempts = (index.executionsOf.get(item.id) ?? []).filter((id) => id !== item.execution_id).length;
  const attention = item.status === "waiting" || item.status === "in_review";
  return (
    <WorkMenu item={item} index={index}>
      <BoardCard
        value={item.id}
        data-flip-id={item.id}
        data-work-card={item.id}
        data-current={current ? "" : undefined}
        className={cx(CARD, "data-current:border-primary")}
      >
        <p className="text-muted-fg flex min-w-0 items-center gap-2 text-xs">
          <span className="flex shrink-0 items-center gap-1">
            <Icon aria-hidden className="size-3.5" />
            {t(`plannedWork.kind.${item.kind}`)}
          </span>
          {link && <ExternalNumber provider={link.provider} id={link.item} url={link.url} />}
          {attention && <span className="ms-auto shrink-0">{t(`plannedWork.status.${item.status}`)}</span>}
        </p>
        <a
          href="#"
          draggable={false}
          data-work-item={item.id}
          onClick={(e) => {
            e.preventDefault();
            onItem(item.id);
          }}
          aria-current={current || undefined}
          title={item.title}
          className="line-clamp-2 text-sm leading-snug font-medium no-underline after:absolute after:inset-0"
        >
          {item.title}
        </a>
        {place && <p className="text-muted-fg truncate text-xs" title={place}>{place}</p>}
        {pending.length > 0 && (
          <p className="text-muted-fg line-clamp-2 text-xs">{t("boardWork.dependsOn", { titles: pending.join(", ") })}</p>
        )}
        {attention && item.note && (
          <p className={cx("line-clamp-3 border-s-2 ps-2 text-xs", item.status === "waiting" ? "border-waiting" : "border-primary")}>{item.note}</p>
        )}
        {item.execution_id && <Execution id={item.execution_id} />}
        {attempts > 0 && <p className="text-muted-fg text-xs">{t("boardWork.attempts", { count: attempts })}</p>}
        <div className="relative z-1 cursor-default self-start empty:hidden">
          <WorkActions item={item} index={index} />
        </div>
      </BoardCard>
    </WorkMenu>
  );
});
