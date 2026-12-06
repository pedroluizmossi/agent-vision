import type { ReactNode } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import type { AgentKind, SessionStats } from "@/api";
import { cost, count, elapsed } from "@/lib/format";
import { costText as shownCostText, sessionParts, useCostDisplay } from "@/lib/cost";
import { useSessionStat } from "@/lib/sessions";
import { cx } from "@/lib/cx";

/** Custo de uma sessão como texto: estimado pelos tokens leva `~` e o aviso. */
export function sessionCostText(stats: Pick<SessionStats, "cost_usd" | "cost_estimated">, t: TFunction) {
  if (stats.cost_usd == null) return null;
  const value = cost(stats.cost_usd)!;
  return stats.cost_estimated ? t("session.stats.costEstimated", { value }) : value;
}

/** Detalhes de uma sessão local indexada pelo daemon: modelos, custo, tokens, ferramentas e duração. */
export function SessionStatsPanel({ agent, sessionId }: { agent: AgentKind; sessionId: string }) {
  const { t } = useTranslation();
  const costMode = useCostDisplay();
  const query = useSessionStat(agent, sessionId);
  const stats = query.data;

  if (query.isPending) return <p role="status" className="av-shimmer text-muted-fg text-sm">{t("session.stats.loading")}</p>;
  if (query.isError) return <p role="alert" className="text-failed text-sm">{t("session.stats.error")}</p>;
  if (!stats) return <p role="status" className="text-muted-fg text-sm">{t("session.stats.notIndexed")}</p>;

  const spentText = sessionCostText(stats, t);
  const split = costMode === "equivalent" && stats.cost_usd != null && stats.api_equivalent_usd != null;
  const costText = costMode === "spent" ? spentText : shownCostText(sessionParts(stats), costMode);
  const { input, output, cached = 0, cache_write = 0 } = stats.tokens;
  const start = stats.first_at ? Date.parse(stats.first_at) : NaN;
  const end = stats.last_at ? Date.parse(stats.last_at) : NaN;
  const span = Number.isFinite(start) && Number.isFinite(end) ? elapsed(end - start) : null;

  return (
    <dl aria-label={t("session.stats")} className="grid grid-cols-2 gap-x-4 gap-y-3 text-sm">
      {stats.models.length > 0 && (
        <Item label={t("session.stats.models")} mono wide>{stats.models.join(", ")}</Item>
      )}
      {costText && <Item label={t("session.stats.cost")}>{costText}</Item>}
      {split && <Item label={t("session.stats.spent")}>{spentText}</Item>}
      {stats.api_equivalent_usd != null && (costMode === "spent" || split) && (
        <Item label={t("session.stats.apiEquivalent")} wide>
          {t("session.stats.apiEquivalentValue", { value: cost(stats.api_equivalent_usd) })}
        </Item>
      )}
      {input + output + cached + cache_write > 0 && (
        <Item label={t("session.stats.tokens")} wide>
          {`${count(input)} / ${count(cached + cache_write)} / ${count(output)}`}
        </Item>
      )}
      <Item label={t("session.stats.messages")}>{count(stats.messages)}</Item>
      <Item label={t("session.stats.toolCalls")}>
        {count(stats.tool_calls)}
        {stats.tool_errors > 0 && (
          <span className="text-failed"> · {t("session.stats.toolErrors", { count: stats.tool_errors })}</span>
        )}
      </Item>
      {span && <Item label={t("session.stats.duration")}>{span}</Item>}
      {stats.plan && <Item label={t("session.stats.plan")}>{stats.plan}</Item>}
    </dl>
  );
}

/** Custo curto de uma sessão nas listas; nada quando a sessão não tem custo. */
export function SessionCost({ stats, className }: { stats: SessionStats | undefined; className?: string }) {
  const { t } = useTranslation();
  const costMode = useCostDisplay();
  const value = stats ? shownCostText(sessionParts(stats), costMode) : null;
  if (!stats || value == null) return null;
  const label = `${t("sidebar.sessionCost")}: ${costMode === "spent" ? sessionCostText(stats, t) : value}`;
  return (
    <span title={label} aria-label={label} className={cx("text-muted-fg shrink-0 tabular-nums", className)}>
      {value}
    </span>
  );
}

function Item({ label, mono, wide, children }: { label: string; mono?: boolean; wide?: boolean; children: ReactNode }) {
  return (
    <div className={cx("min-w-0", wide && "col-span-2")}>
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("mt-0.5 tabular-nums wrap-break-word", mono && "font-mono text-xs leading-5")}>{children}</dd>
    </div>
  );
}
