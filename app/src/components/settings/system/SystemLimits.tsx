import { useTranslation } from "react-i18next";
import type { SystemInfo } from "@/api";
import { SystemRow, SystemRows } from "@/components/settings/system/SystemRow";
import { count } from "@/lib/format";
import { cacheFor, duration, every } from "@/lib/system-diagnostics";

/** Orquestração e fila: MCP, níveis e tetos das subtarefas e a fila por projeto. */
export function OrchestrationRows({ info }: { info: SystemInfo }) {
  const { t } = useTranslation();
  const limits = info.limits;
  return (
    <SystemRows>
      <SystemRow id="mcp" mono copy={info.mcp_url}>{info.mcp_url ?? t("settings.system.mcpOff")}</SystemRow>
      <SystemRow id="maxDepth">{count(limits.max_depth)}</SystemRow>
      <SystemRow id="maxActive">{count(limits.max_active)}</SystemRow>
      {limits.work_retries != null && (
        <>
          <SystemRow id="workRetries">{count(limits.work_retries)}</SystemRow>
          <SystemRow id="workCorrections">{count(limits.work_corrections ?? 0)}</SystemRow>
          <SystemRow id="workTimeout">{limits.work_timeout_secs ? duration(limits.work_timeout_secs) : t("settings.system.noLimit")}</SystemRow>
          <SystemRow id="workFallback" mono={limits.work_fallback_preset != null}>{limits.work_fallback_preset ?? t("settings.system.mcpOff")}</SystemRow>
        </>
      )}
      <SystemRow id="maxTreeTasks">{count(limits.max_tree_tasks)}</SystemRow>
      {limits.tree_tasks_window_hours != null && (
        <SystemRow id="treeTasksWindow">
          {limits.tree_tasks_window_hours > 0
            ? t("settings.system.treeTasksWindowValue", { count: limits.tree_tasks_window_hours })
            : t("settings.system.treeTasksWindowAll")}
        </SystemRow>
      )}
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
