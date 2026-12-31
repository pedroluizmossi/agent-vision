import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { GaugeIcon } from "lucide-react";
import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from "@ui-sdk/react/meter";
import { AGENT_LABEL, type AgentKind, type AgentLimits } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { useAgents, useLimits } from "@/lib/daemon";
import { dayMonth, relative, shortTime } from "@/lib/format";
import { accountLabel, limitAlert, limitView, type LimitView } from "@/lib/limits";
import { useUserSettings } from "@/lib/settings-context";
import { useNow } from "@/hooks/use-now";
import i18n from "@/lib/i18n";
import { BrandDot } from "./StatusBadge";

/** Janelas com nome traduzido. As `seven_day_*` são as semanais de um modelo só, com o nome que o Claude Code envia. */
const NAMED_WINDOWS = ["five_hour", "weekly", "seven_day_overage_included", "seven_day_opus", "seven_day_sonnet"] as const;
const isNamed = (window: string): window is (typeof NAMED_WINDOWS)[number] => (NAMED_WINDOWS as readonly string[]).includes(window);

/** Nome da janela ("5 h", "Semanal"); janelas com grupo ("Gemini Models · five_hour") traduzem o sufixo. */
function windowLabel(window: string, t: TFunction): string {
  if (isNamed(window)) return t(`limits.window.${window}`);
  const sep = " · ";
  const idx = window.lastIndexOf(sep);
  if (idx > 0) {
    const base = window.slice(idx + sep.length);
    if (isNamed(base)) {
      return `${window.slice(0, idx)}${sep}${t(`limits.window.${base}`)}`;
    }
  }
  return window;
}

/** Quando a janela renova: "hoje às 17:50" ou "em 1/12 às 05:00", sem segundos nem ano. */
function resetLabel(iso: string, now: number, t: TFunction): string {
  const sameDay = new Date(iso).toDateString() === new Date(now).toDateString();
  return sameDay ? t("limits.when.today", { time: shortTime(iso) }) : t("limits.when.other", { date: dayMonth(iso), time: shortTime(iso) });
}

const LEVEL_CLASS = { ok: "bg-brand", warning: "bg-queued", blocked: "bg-failed" } as const;

/** Na Início aparecem só as janelas em alerta. A tela Uso mostra o plano inteiro. */
export function UsageLimitsPanel({ alertsOnly = false }: { alertsOnly?: boolean }) {
  const { t } = useTranslation();
  const limits = useLimits();
  const now = useNow(60_000);
  const all = limits.data ?? [];
  const warn = Number(useUserSettings().limitWarnPercent);
  const list = alertsOnly
    ? all.map((entry) => ({
        ...entry,
        limits: entry.limits.filter((limit) => limitView(limit, warn, now).level !== "ok"),
      })).filter((entry) => entry.limits.length > 0)
    : all;
  // Apelidos das contas do Claude Code (Configurações → CLIs → Claude Code).
  const agents = useAgents().data;
  const labels = new Map((agents?.find((a) => a.kind === "claude_code")?.accounts ?? []).flatMap((a) => (a.label ? [[a.name, a.label] as const] : [])));
  if (alertsOnly && !list.length) return null;
  return (
    <section aria-label={t("limits.title")} className="min-w-0">
      <h2 className="text-sm font-semibold">{t("limits.title")}</h2>
      {limits.isLoadingError ? (
        <p role="alert" className="text-failed mt-2 text-sm">
          {t("limits.error")}
        </p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg border-line mt-2 rounded-lg border border-dashed px-3 py-4 text-sm">
          {limits.isPending ? t("limits.loading") : t("limits.empty")}
        </p>
      ) : (
        <ul className="mt-2 flex flex-col gap-1.5">
          {list.map((entry) => (
            <AgentLimitsRow key={`${entry.agent}:${entry.account ?? ""}`} entry={entry} account={accountLabel(all, entry, labels)} now={now} />
          ))}
        </ul>
      )}
    </section>
  );
}

function AgentLimitsRow({ entry, account, now }: { entry: AgentLimits; account: string | null; now: number }) {
  const { t } = useTranslation();
  const label = AGENT_LABEL[entry.agent];
  return (
    <li aria-label={account ? `${label} · ${account}` : label} className="border-line flex flex-col gap-2 rounded-lg border px-3 py-2 text-sm">
      <div className="flex min-w-0 items-center gap-2">
        <BrandDot brand={AGENT_BRAND[entry.agent]} />
        <span className="min-w-0 truncate font-medium">{label}</span>
        {account && <span className="text-muted-fg min-w-0 truncate text-xs">{account}</span>}
        {entry.plan && <span className="text-muted-fg shrink-0 text-xs">{t("limits.plan", { plan: entry.plan })}</span>}
        <span className="text-muted-fg ml-auto shrink-0 text-xs">
          {t("limits.updated", { when: relative(entry.updated_at, now) })}
        </span>
      </div>
      <PlanLimits entry={entry} />
    </li>
  );
}

/** As janelas do plano de uma conta, com o uso e a renovação de cada uma. */
export function PlanLimits({ entry }: { entry: AgentLimits }) {
  const { t } = useTranslation();
  const now = useNow(60_000);
  const warn = Number(useUserSettings().limitWarnPercent);
  const views = entry.limits.map((limit) => limitView(limit, warn, now));
  // Todas as janelas renovadas desde a última leitura: uma linha só, sem barras zeradas repetidas.
  if (views.length > 0 && views.every((view) => view.renewed)) {
    const list = new Intl.ListFormat(i18n.resolvedLanguage, { type: "conjunction" });
    return (
      <p className="text-muted-fg text-xs">
        {t("limits.allRenewed", { windows: list.format(views.map((view) => windowLabel(view.window, t))) })}
      </p>
    );
  }
  return views.map((view) => <LimitMeter key={view.window} view={view} agent={entry.agent} now={now} />);
}

function LimitMeter({ view, agent, now }: { view: LimitView; agent: AgentKind; now: number }) {
  const { t } = useTranslation();
  const name = windowLabel(view.window, t);
  const detail = view.renewed
    ? t("limits.renewed")
    : view.level === "blocked" && view.resetsAt
      ? t("limits.blockedUntil", { time: resetLabel(view.resetsAt, now, t) })
      : view.resetsAt
        ? t("limits.resets", { time: resetLabel(view.resetsAt, now, t) })
        : null;
  return (
    <div className="flex flex-col gap-1">
      {view.percent == null ? (
        <p className="flex items-center justify-between gap-2 text-xs">
          <span>{name}</span>
          <span className={view.level === "blocked" ? "text-failed" : "text-muted-fg"}>
            {t(`limits.level.${view.level}`)}
          </span>
        </p>
      ) : (
        <Meter value={view.percent} className="flex flex-col gap-1 text-xs">
          <div className="flex items-center justify-between gap-2">
            <MeterLabel>{name}</MeterLabel>
            <MeterValue className={view.level === "blocked" ? "text-failed tabular-nums" : "text-muted-fg tabular-nums"} />
          </div>
          <MeterTrack className="bg-muted h-1.5 overflow-hidden rounded-pill">
            <MeterIndicator data-brand={AGENT_BRAND[agent]} className={`${LEVEL_CLASS[view.level]} h-full rounded-pill`} />
          </MeterTrack>
        </Meter>
      )}
      {detail && <p className={view.level === "blocked" ? "text-failed text-xs" : "text-muted-fg text-xs"}>{detail}</p>}
    </div>
  );
}

/** Aviso do Delegar quando o agent escolhido está perto do limite do plano ou bloqueado. */
export function LimitWarning({ agent, account = null }: { agent: AgentKind; account?: string | null }) {
  const { t } = useTranslation();
  const limits = useLimits();
  const warn = Number(useUserSettings().limitWarnPercent);
  const now = useNow(60_000);
  const alert = limitAlert(limits.data, agent, warn, now, account);
  if (!alert) return null;
  const limitName = (window: string) => {
    if (isNamed(window)) return t(`limits.name.${window}`);
    const sep = " · ";
    const idx = window.lastIndexOf(sep);
    if (idx > 0) {
      const base = window.slice(idx + sep.length);
      if (isNamed(base)) {
        return `${t(`limits.name.${base}`)} (${window.slice(0, idx)})`;
      }
    }
    return t("limits.name.other", { window });
  };
  const values = {
    agent: AGENT_LABEL[agent],
    limit: limitName(alert.window),
    percent: alert.percent ?? 0,
    time: alert.resetsAt ? resetLabel(alert.resetsAt, now, t) : "",
  };
  const key =
    alert.level === "blocked"
      ? alert.resetsAt ? "limits.alert.blockedUntil" : "limits.alert.blocked"
      : alert.percent != null ? "limits.alert.warning" : "limits.alert.warningNoPercent";
  return (
    <p role="status" className={`flex items-center justify-end gap-1.5 text-xs ${alert.level === "blocked" ? "text-failed" : "text-muted-fg"}`}>
      <GaugeIcon aria-hidden className="size-3.5 shrink-0" />
      <span>{t(key, values)}{alert.level === "warning" && alert.resetsAt ? ` ${t("limits.resets", { time: values.time })}` : ""}</span>
    </p>
  );
}
