import { useTranslation } from "react-i18next";
import type { DaemonHealth, SystemInfo } from "@/api";
import { SystemRow, SystemRows } from "@/components/settings/system/SystemRow";
import { cost, count, money, percent } from "@/lib/format";
import { cacheFor, duration, every, spending } from "@/lib/system-diagnostics";

/** Orquestração, fila e custos: MCP, níveis e tetos das subtarefas, fila por projeto e o gasto das 24 h. */
export function OrchestrationRows({ info, health }: { info: SystemInfo; health?: DaemonHealth }) {
  const { t } = useTranslation();
  const limits = info.limits;
  return (
    <SystemRows>
      <SystemRow id="mcp" mono copy={info.mcp_url}>{info.mcp_url ?? t("settings.system.mcpOff")}</SystemRow>
      <SystemRow id="maxDepth">{count(limits.max_depth)}</SystemRow>
      <SystemRow id="maxActive">{count(limits.max_active)}</SystemRow>
      <SystemRow id="maxTreeTasks">{count(limits.max_tree_tasks)}</SystemRow>
      <SystemRow id="maxCost">{limits.max_cost != null ? cost(limits.max_cost) : t("settings.system.noLimit")}</SystemRow>
      <DailySpend info={info} health={health} />
      <SystemRow id="maxRunning">{limits.max_running != null ? count(limits.max_running) : t("settings.system.noLimit")}</SystemRow>
      <SystemRow id="retryDelay">
        {limits.retry_delay_secs != null ? t("settings.system.retryDelayValue", { span: duration(limits.retry_delay_secs) }) : "—"}
      </SystemRow>
      <SystemRow id="autoPrune">
        {limits.prune_days ? t("settings.system.autoPruneDays", { count: limits.prune_days }) : t("settings.system.off")}
      </SystemRow>
      {limits.resume_interrupted != null && (
        <SystemRow id="resumeInterrupted">{t(limits.resume_interrupted ? "settings.system.yes" : "settings.system.no")}</SystemRow>
      )}
      {limits.bot_runs_per_hour != null && (
        <SystemRow id="botRunsPerHour">
          {limits.bot_runs_per_hour > 0 ? t("settings.system.botRunsPerHourValue", { count: limits.bot_runs_per_hour }) : t("settings.system.noLimit")}
        </SystemRow>
      )}
      {limits.assistant_actions_per_hour != null && (
        <SystemRow id="assistantActionsPerHour">
          {limits.assistant_actions_per_hour > 0
            ? t("settings.system.assistantActionsPerHourValue", { count: limits.assistant_actions_per_hour })
            : t("settings.system.noLimit")}
        </SystemRow>
      )}
    </SystemRows>
  );
}

/** Teto de gasto diário: gasto zero, gasto que não deu para ler e sem teto são casos diferentes. */
function DailySpend({ info, health }: { info: SystemInfo; health?: DaemonHealth }) {
  const { t } = useTranslation();
  const spent = spending(health, info);
  if (spent.kind === "unknown") return <SystemRow id="maxDailyCost">—</SystemRow>;
  if (spent.kind === "unavailable") {
    return (
      <SystemRow id="maxDailyCost" tone="failed" detail={spent.reason && t("settings.system.reasonDetail", { detail: spent.reason })}>
        {t("settings.system.spentUnavailable")}
      </SystemRow>
    );
  }
  if (spent.kind === "uncapped") {
    return <SystemRow id="maxDailyCost">{t("settings.system.spentUncapped", { spent: money(spent.spent) })}</SystemRow>;
  }
  const over = spent.percent >= 100;
  const near = spent.percent >= 80;
  return (
    <SystemRow id="maxDailyCost" tone={over ? "failed" : undefined}
      detail={(
        <span className="flex flex-col gap-1">
          <span>{t("settings.system.spentRemaining", { remaining: money(spent.remaining), percent: percent(spent.percent) })}</span>
          <span aria-hidden className="bg-muted block h-1 w-full max-w-64 overflow-hidden rounded-pill">
            <span className={`block h-full rounded-pill ${over || near ? "bg-failed" : "bg-primary"}`} style={{ width: `${Math.min(100, spent.percent)}%` }} />
          </span>
        </span>
      )}>
      {t("settings.system.dailySpent", { spent: money(spent.spent), max: money(spent.max) })}
    </SystemRow>
  );
}

/** Sessões, permissões e o que a tarefa guarda: sessão viva do Claude Code, prazos e as sessões locais. */
export function SessionRows({ info }: { info: SystemInfo }) {
  const { t } = useTranslation();
  const limits = info.limits;
  const liveOff = limits.live_sessions === 0;
  return (
    <SystemRows>
      {limits.live_sessions != null && (
        <SystemRow id="liveSessions" tone={liveOff ? "muted" : undefined}>
          {liveOff ? t("settings.system.liveSessionsOff") : t("settings.system.liveSessionsValue", { count: limits.live_sessions })}
        </SystemRow>
      )}
      {/* Com a sessão viva desligada, os prazos dela não valem: não aparecem. */}
      {!liveOff && limits.live_idle_secs != null && <SystemRow id="liveIdle">{duration(limits.live_idle_secs)}</SystemRow>}
      {!liveOff && limits.live_background_secs != null && <SystemRow id="liveBackground">{duration(limits.live_background_secs)}</SystemRow>}
      {limits.permission_timeout_secs != null && <SystemRow id="permissionTimeout">{duration(limits.permission_timeout_secs)}</SystemRow>}
      {info.claude_plan_tools != null && (
        <SystemRow id="claudePlanTools">
          {t(info.claude_plan_tools ? "settings.system.claudePlanToolsOn" : "settings.system.claudePlanToolsOff")}
        </SystemRow>
      )}
      {info.tool_output_chars != null && (
        <SystemRow id="toolOutput">{t("settings.system.toolOutputValue", { count: info.tool_output_chars })}</SystemRow>
      )}
      {info.session_scan_secs != null && <SystemRow id="sessionScan">{every(t, info.session_scan_secs)}</SystemRow>}
      {info.session_watch_secs != null && <SystemRow id="sessionWatch">{every(t, info.session_watch_secs)}</SystemRow>}
      {info.claude_homes && info.claude_homes.length > 0 && (
        <SystemRow id="claudeHomes" mono copy={info.claude_homes.join("\n")}>
          <span className="flex flex-col">{info.claude_homes.map((home) => <span key={home}>{home}</span>)}</span>
        </SystemRow>
      )}
      {info.limits_dir && <SystemRow id="limitsDir" mono copy={info.limits_dir}>{info.limits_dir}</SystemRow>}
    </SystemRows>
  );
}

/** Conexões e MCP: validade da credencial vinda de comando e o processo das conexões stdio. */
export function ConnectionRows({ info }: { info: SystemInfo }) {
  const { t } = useTranslation();
  return (
    <SystemRows>
      {info.credential_ttl_secs != null && <SystemRow id="credentialTtl">{cacheFor(t, info.credential_ttl_secs)}</SystemRow>}
      {info.stdio_idle_secs != null && <SystemRow id="stdioIdle">{duration(info.stdio_idle_secs)}</SystemRow>}
    </SystemRows>
  );
}
