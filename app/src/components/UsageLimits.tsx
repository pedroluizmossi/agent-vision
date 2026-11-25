import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { GaugeIcon } from "lucide-react";
import { Meter, MeterIndicator, MeterLabel, MeterTrack, MeterValue } from "@ui-sdk/react/meter";
import { AGENT_LABEL, type AgentKind, type AgentLimits } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { useAgents, useLimits } from "@/lib/daemon";
import { dateTime, relative, timeOfDay } from "@/lib/format";
import { accountLabel, limitAlert, limitView, type LimitView } from "@/lib/limits";
import { useUserSettings } from "@/lib/settings-context";
import { useNow } from "@/hooks/use-now";
import { BrandDot } from "./StatusBadge";

/** Nome da janela ("5 h", "Semanal"); janelas desconhecidas aparecem com o nome da CLI. */
function windowLabel(window: string, t: TFunction): string {
  return window === "five_hour" || window === "weekly" ? t(`limits.window.${window}`) : window;
}

/** Quando a janela renova: só a hora se for hoje, data e hora se depois. */
function resetLabel(iso: string, now: number): string {
  const sameDay = new Date(iso).toDateString() === new Date(now).toDateString();
  return sameDay ? timeOfDay(iso) : dateTime(iso);
}

const LEVEL_CLASS = { ok: "bg-brand", warning: "bg-queued", blocked: "bg-failed" } as const;

/** Bloco da visão geral: as janelas de limite de cada agent com plano por assinatura. */
export function UsageLimitsPanel() {
  const { t } = useTranslation();
  const limits = useLimits();
  const now = useNow(60_000);
  const list = limits.data ?? [];
  // Apelidos das contas do Claude Code (Configurações → Contas).
  const agents = useAgents().data;
  const labels = new Map((agents?.find((a) => a.kind === "claude_code")?.accounts ?? []).flatMap((a) => (a.label ? [[a.name, a.label] as const] : [])));
  return (
    <section aria-label={t("limits.title")} className="min-w-0">
      <h2 className="text-sm font-semibold">{t("limits.title")}</h2>
      {limits.isError ? (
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
            <AgentLimitsRow key={`${entry.agent}:${entry.account ?? ""}`} entry={entry} account={accountLabel(list, entry, labels)} now={now} />
          ))}
        </ul>
      )}
    </section>
  );
}

function AgentLimitsRow({ entry, account, now }: { entry: AgentLimits; account: string | null; now: number }) {
  const { t } = useTranslation();
  const warn = Number(useUserSettings().limitWarnPercent);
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
      {entry.limits.map((limit) => (
        <LimitMeter key={limit.window} view={limitView(limit, warn, now)} agent={entry.agent} now={now} />
      ))}
    </li>
  );
}

function LimitMeter({ view, agent, now }: { view: LimitView; agent: AgentKind; now: number }) {
  const { t } = useTranslation();
  const name = windowLabel(view.window, t);
  const detail = view.renewed
    ? t("limits.renewed")
    : view.level === "blocked" && view.resetsAt
      ? t("limits.blockedUntil", { time: resetLabel(view.resetsAt, now) })
      : view.resetsAt
        ? t("limits.resets", { time: resetLabel(view.resetsAt, now) })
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
export function LimitWarning({ agent }: { agent: AgentKind }) {
  const { t } = useTranslation();
  const limits = useLimits();
  const warn = Number(useUserSettings().limitWarnPercent);
  const now = useNow(60_000);
  const alert = limitAlert(limits.data, agent, warn, now);
  if (!alert) return null;
  const values = {
    agent: AGENT_LABEL[agent],
    limit:
      alert.window === "five_hour" || alert.window === "weekly"
        ? t(`limits.name.${alert.window}`)
        : t("limits.name.other", { window: alert.window }),
    percent: alert.percent ?? 0,
    time: alert.resetsAt ? resetLabel(alert.resetsAt, now) : "",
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
