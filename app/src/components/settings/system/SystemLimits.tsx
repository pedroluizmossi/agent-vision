import { useId, useState } from "react";
import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { RefreshCwIcon, RotateCcwIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Input } from "@ui-sdk/react/input";
import { AGENT_LABEL, api, type AgentKind, type SubtaskLimit, type SubtaskLimits, type SystemInfo } from "@/api";
import { AgentFace } from "@/components/TaskFace";
import { SystemRow, SystemRows } from "@/components/settings/system/SystemRow";
import { useSaveSubtaskLimits } from "@/lib/daemon";
import { count, shortId } from "@/lib/format";
import { cacheFor, duration, every } from "@/lib/system-diagnostics";
import { SYSTEM_FIELDS, fieldLabel, systemField } from "@/lib/system-fields";

/** Orquestração e fila: MCP, níveis e tetos das subtarefas e a fila por projeto. */
export function OrchestrationRows({ info }: { info: SystemInfo }) {
  const { t } = useTranslation();
  const limits = info.limits;
  const editable = info.subtask_limits;
  // Um daemon antigo não manda `subtask_limits`: a linha só mostra o valor.
  const subtaskRow = (id: string, field: keyof SubtaskLimits) => editable?.[field]
    ? <SubtaskLimitRow id={id} field={field} limit={editable[field]} />
    : limits[field] != null && <SystemRow id={id}>{count(limits[field])}</SystemRow>;
  return (
    <SystemRows>
      <SystemRow id="mcp" mono copy={info.mcp_url}>{info.mcp_url ?? t("settings.system.mcpOff")}</SystemRow>
      {subtaskRow("maxDepth", "max_depth")}
      {subtaskRow("maxActive", "max_active")}
      {limits.work_retries != null && (
        <>
          <SystemRow id="workRetries">{count(limits.work_retries)}</SystemRow>
          <SystemRow id="workCorrections">{count(limits.work_corrections ?? 0)}</SystemRow>
          <SystemRow id="workTimeout">{limits.work_timeout_secs ? duration(limits.work_timeout_secs) : t("settings.system.noLimit")}</SystemRow>
          <SystemRow id="workFallback" mono={limits.work_fallback_preset != null}>{limits.work_fallback_preset ?? t("settings.system.mcpOff")}</SystemRow>
        </>
      )}
      {subtaskRow("maxTreeTasks", "max_tree_tasks")}
      {limits.tree_tasks_window_hours != null && (
        <SystemRow id="treeTasksWindow">
          {limits.tree_tasks_window_hours > 0
            ? t("settings.system.treeTasksWindowValue", { count: limits.tree_tasks_window_hours })
            : t("settings.system.treeTasksWindowAll")}
        </SystemRow>
      )}
      {subtaskRow("maxWatches", "max_watches")}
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

/** Um limite de orquestração: salva no Enter ou ao sair do campo, e o daemon aplica na hora. Travado se a variável o define. */
function SubtaskLimitRow({ id, field, limit }: { id: string; field: keyof SubtaskLimits; limit: SubtaskLimit }) {
  const { t } = useTranslation();
  const save = useSaveSubtaskLimits();
  const [draft, setDraft] = useState<string | null>(null);
  const hint = useId();
  const row = systemField(id);
  const label = row ? fieldLabel(row, t) : id;
  const change = (value: number | null) => save.mutate({ [field]: value }, { onSettled: () => setDraft(null) });
  const commit = () => {
    if (draft === null || save.isPending) return;
    const typed = Number(draft);
    const next = draft.trim() && Number.isFinite(typed) ? Math.max(limit.min, Math.min(limit.max, Math.round(typed))) : limit.value;
    if (next === limit.value) return setDraft(null);
    setDraft(String(next));
    change(next);
  };
  return (
    <SystemRow id={id} origin={limit.locked ? "env" : limit.saved != null ? "app" : "default"}
      action={!limit.locked && limit.saved != null && (
        <Button type="button" aria-label={t("settings.reset", { label })} title={t("settings.reset", { label })}
          disabled={save.isPending} onClick={() => change(null)}
          className="text-muted-fg h-auto self-center border-transparent bg-transparent p-1 shadow-none">
          <RotateCcwIcon aria-hidden className="size-3.5" />
        </Button>
      )}
      detail={(
        <>
          <span id={hint}>
            {limit.locked
              ? t("settings.system.limitLocked", { name: limit.env_var })
              : t(`settings.system.${id}Hint`, { min: limit.min, max: limit.max, default: limit.default })}
            {limit.locked && limit.saved != null && ` ${t("settings.system.limitKept", { value: limit.saved })}`}
          </span>
          {save.isError && (
            <span role="alert" className="text-failed block">{t("settings.system.limitError", { error: save.error.message })}</span>
          )}
        </>
      )}>
      <Input type="number" inputMode="numeric" step={1} min={limit.min} max={limit.max} className="w-24 tabular-nums"
        aria-label={label} aria-describedby={hint} disabled={limit.locked}
        value={draft ?? String(limit.value)}
        onChange={(e) => {
          if (save.isError) save.reset();
          setDraft(e.currentTarget.value);
        }}
        onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }}
        onBlur={commit} />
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
      {!liveOff && <LiveSessionsControl />}
      {/* Com a sessão viva desligada, os prazos dela não valem: não aparecem. */}
      {!liveOff && limits.live_idle_secs != null && <SystemRow id="liveIdle">{duration(limits.live_idle_secs)}</SystemRow>}
      {!liveOff && limits.live_background_secs != null && <SystemRow id="liveBackground">{duration(limits.live_background_secs)}</SystemRow>}
      {limits.permission_timeout_secs != null && <SystemRow id="permissionTimeout">{duration(limits.permission_timeout_secs)}</SystemRow>}
      {info.agent_plan != null && (
        <SystemRow id="agentPlan">
          {t(info.agent_plan ? "settings.system.agentPlanOn" : "settings.system.agentPlanOff")}
        </SystemRow>
      )}
      {info.conversation_links != null && (
        <SystemRow id="conversationLinks">
          {t(info.conversation_links ? "settings.system.conversationLinksOn" : "settings.system.conversationLinksOff")}
        </SystemRow>
      )}
      {info.agent_questions != null && (
        <SystemRow id="agentQuestions">
          {t(info.agent_questions ? "settings.system.agentQuestionsOn" : "settings.system.agentQuestionsOff")}
        </SystemRow>
      )}
      {info.panel_fixes != null && (
        <SystemRow id="panelFixes">
          {info.panel_fixes > 0 ? t("settings.system.panelFixesValue", { count: info.panel_fixes }) : t("settings.system.panelFixesOff")}
        </SystemRow>
      )}
      {info.tool_output_chars != null && (
        <SystemRow id="toolOutput">{t("settings.system.toolOutputValue", { count: info.tool_output_chars })}</SystemRow>
      )}
      {info.session_scan_secs != null && <SystemRow id="sessionScan">{every(t, info.session_scan_secs)}</SystemRow>}
      {info.session_watch_secs != null && <SystemRow id="sessionWatch">{every(t, info.session_watch_secs)}</SystemRow>}
      {info.limits_dir && <SystemRow id="limitsDir" mono copy={info.limits_dir}>{info.limits_dir}</SystemRow>}
    </SystemRows>
  );
}

/** O que o ambiente define para um agent só, na página dele em Agents. */
export function AgentRows({ agent, info }: { agent: AgentKind; info: SystemInfo }) {
  const { t } = useTranslation();
  if (!SYSTEM_FIELDS.some((field) => field.agent === agent && field.group === "sessions")) return null;
  return (
    <SystemRows flush>
      {agent === "claude_code" && info.claude_plan_tools != null && (
        <SystemRow id="claudePlanTools">
          {t(info.claude_plan_tools ? "settings.system.claudePlanToolsOn" : "settings.system.claudePlanToolsOff")}
        </SystemRow>
      )}
      {agent === "claude_code" && info.claude_thinking_summary != null && (
        <SystemRow id="claudeThinking">
          {t(info.claude_thinking_summary ? "settings.system.claudeThinkingOn" : "settings.system.claudeThinkingOff")}
        </SystemRow>
      )}
      {agent === "codex" && info.codex_reasoning_summary != null && (
        <SystemRow id="codexReasoning">
          {t(info.codex_reasoning_summary ? "settings.system.codexReasoningOn" : "settings.system.codexReasoningOff")}
        </SystemRow>
      )}
      {agent === "claude_code" && info.claude_homes && info.claude_homes.length > 0 && (
        <SystemRow id="claudeHomes" mono copy={info.claude_homes.join("\n")}>
          <span className="flex flex-col">{info.claude_homes.map((home) => <span key={home}>{home}</span>)}</span>
        </SystemRow>
      )}
    </SystemRows>
  );
}

/** Lista e controle dos processos vivos abertos agora no daemon (todos os agents). */
function LiveSessionsControl() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const query = useQuery({
    queryKey: ["system", "live-sessions"],
    queryFn: () => api.liveSessions(),
    refetchInterval: 5_000,
    retry: false,
  });
  const refresh = () => void qc.invalidateQueries({ queryKey: ["system", "live-sessions"] });
  const closeOne = useMutation({
    mutationFn: (id: string) => api.closeLiveSession(id),
    onSuccess: refresh,
  });
  const closeIdle = useMutation({
    mutationFn: () => api.closeIdleLiveSessions(),
    onSuccess: refresh,
  });
  const sessions = query.data?.sessions ?? [];
  const limit = query.data?.limit ?? 0;
  const idleCount = sessions.filter((s) => !s.busy).length;

  return (
    <div className="border-line/70 flex flex-col gap-2 py-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
        <span className="text-muted-fg font-medium">
          {t("settings.system.liveSessionsOpen", { open: sessions.length, limit })}
        </span>
        <div className="flex items-center gap-1.5">
          {idleCount > 0 && (
            <Button
              type="button"
              disabled={closeIdle.isPending}
              onClick={() => closeIdle.mutate()}
              className="h-6 px-2 text-xs"
            >
              {t("settings.system.liveSessionsCloseIdle", { count: idleCount })}
            </Button>
          )}
          <Button
            type="button"
            aria-label={t("settings.system.refresh")}
            title={t("settings.system.refresh")}
            disabled={query.isFetching}
            onClick={() => void query.refetch()}
            className="text-muted-fg h-6 border-transparent bg-transparent px-1.5 shadow-none"
          >
            <RefreshCwIcon aria-hidden className={query.isFetching ? "size-3 animate-spin" : "size-3"} />
          </Button>
        </div>
      </div>
      {sessions.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("settings.system.liveSessionsEmpty")}</p>
      ) : (
        <ul className="divide-line/60 border-line/60 divide-y rounded-md border">
          {sessions.map((s) => (
            <li key={`${s.task_id}:${s.serial}`} className="flex items-center gap-2 px-2.5 py-1.5 text-xs">
              <AgentFace agent={s.agent} size="xs" />
              <span className="text-muted-fg shrink-0 font-medium">{AGENT_LABEL[s.agent]}</span>
              <span className="min-w-0 flex-1 truncate" title={s.title || s.task_id}>
                {s.title || shortId(s.task_id)}
              </span>
              <span className={s.busy ? "text-running shrink-0" : "text-muted-fg shrink-0 tabular-nums"}>
                {s.busy
                  ? t("settings.system.liveSessionBusy")
                  : t("settings.system.liveSessionIdle", { span: duration(s.idle_secs) })}
              </span>
              <Button
                type="button"
                aria-label={t("settings.system.liveSessionClose")}
                title={t("settings.system.liveSessionClose")}
                disabled={s.busy || closeOne.isPending}
                onClick={() => closeOne.mutate(s.task_id)}
                className="text-muted-fg hover:text-fg h-6 border-transparent bg-transparent px-1 shadow-none"
              >
                <XIcon aria-hidden className="size-3.5" />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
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
