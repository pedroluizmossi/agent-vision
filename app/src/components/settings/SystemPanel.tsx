import { Accordion, AccordionItem, AccordionHeader, AccordionPanel, AccordionTrigger } from "@ui-sdk/react/accordion";
import { useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { ChevronDownIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { AGENT_LABEL, DAEMON_ADDR, api, type AgentKind, type FormatStats } from "@/api";
import { CliLinksBlock } from "@/components/settings/CliLinksBlock";
import { AgentChip } from "@/components/StatusBadge";
import { useAgentVersion, useAgents, useHealth, useSystem, useSystemTools } from "@/lib/daemon";
import { bytes, cost, count, dateTime, money } from "@/lib/format";
import { useResourceUsage, usageParts } from "@/lib/services";
import { cx } from "@/lib/cx";
import { tauri, useDaemonEmbedded } from "@/lib/tauri";

/** Como o daemon está rodando, quais CLIs ele encontra e o MCP e a skill do agent-vision em cada uma. */
export function SystemPanel({ active }: { active: boolean }) {
  const { t } = useTranslation();
  const system = useSystem(active);
  const health = useHealth(active).data;
  const usage = usageParts(t, useResourceUsage(active).data?.daemon);
  const agents = useAgents().data ?? [];
  const info = system.data;
  const offline = system.isError;
  const limits = info?.limits;
  // Só o app desktop sabe se subiu o daemon; no navegador a linha não aparece.
  const desktop = tauri() !== undefined;
  const embedded = useDaemonEmbedded();
  // Prazos em minutos quando são redondos (o padrão de todos); senão, em segundos.
  const span = (secs: number) =>
    secs > 0 && secs % 60 === 0 ? t("timeout.minutes", { count: secs / 60 }) : t("settings.system.secondsPlain", { count: secs });

  return (
    <>
      <p className="text-muted-fg text-sm">{t("settings.system.description")}</p>
      <section aria-labelledby="settings-system-daemon" className="flex flex-col gap-2">
        <h3 id="settings-system-daemon" className="text-sm font-medium">{t("settings.system.daemon")}</h3>
        <dl className="border-line grid grid-cols-[fit-content(14rem)_minmax(0,1fr)] gap-x-4 gap-y-2 rounded-lg border p-3 text-sm">
          <Row label={t("settings.system.status")}>
            <span className={cx("inline-flex items-center gap-1.5", offline ? "text-failed" : !info && "text-muted-fg")}>
              <span
                aria-hidden
                className={cx(
                  "size-2 rounded-pill",
                  offline ? "bg-failed" : info ? "bg-completed" : "bg-queued animate-pulse",
                )}
              />
              {t(offline ? "router.offline" : info ? "router.online" : "router.connecting")}
            </span>
          </Row>
          <Row label={t("settings.system.address")} mono>{info?.addr ?? DAEMON_ADDR}</Row>
          {info && (
            <>
              <Row label={t("settings.system.version")} mono>{info.version}</Row>
              <Row label={t("settings.system.process")} mono>
                {info.executable ?? "—"} · PID {info.pid}
              </Row>
              {desktop && (
                <Row label={t("settings.system.lifecycle")}>
                  {t(embedded ? "settings.system.lifecycleEmbedded" : "settings.system.lifecycleExternal")}
                </Row>
              )}
              <Row label={t("settings.system.startedAt")}>{dateTime(info.started_at)}</Row>
              {health?.tasks && (
                <Row label={t("settings.system.activeTasks")}>
                  {t("settings.system.activeTasksValue", { running: health.tasks.running, queued: health.tasks.queued })}
                </Row>
              )}
              {usage.length > 0 && <Row label={t("settings.system.usage")}>{usage.join(" · ")}</Row>}
              {health?.db_bytes != null && <Row label={t("settings.system.dbSize")}>{bytes(health.db_bytes)}</Row>}
              {health?.subscribers != null && <Row label={t("settings.system.subscribers")}>{count(health.subscribers)}</Row>}
              {health?.bus_lagged != null && (
                <Row label={t("settings.system.busLagged")}>
                  <span className={cx(health.bus_lagged > 0 && "text-failed")}>{count(health.bus_lagged)}</span>
                </Row>
              )}
              <Row label={t("settings.system.database")} mono>{info.db_path}</Row>
              <Row label={t("settings.system.worktrees")} mono>{info.worktrees}</Row>
              {info.plugins_dir && <Row label={t("settings.system.pluginsDir")} mono>{info.plugins_dir}</Row>}
              {info.native_integrations && info.ai_memory_bin && <Row label={t("settings.system.aiMemoryBin")} mono>{info.ai_memory_bin}</Row>}
              {info.skills_dir && <Row label={t("settings.system.skillsDir")} mono>{info.skills_dir}</Row>}
              {info.plugin_sandbox && <Row label={t("plugins.sandbox.label")} mono><span className={cx(!info.plugin_sandbox.available && "text-failed")}>{info.plugin_sandbox.available ? t("plugins.sandbox.value", { tool: info.plugin_sandbox.tool, version: info.plugin_sandbox.version }) : info.plugin_sandbox.reason}{info.bwrap_bin ? ` · ${info.bwrap_bin}` : ""}</span></Row>}
            </>
          )}
        </dl>
      </section>

      {info && <CliLinksBlock />}

      {info && limits && (
        <Accordion defaultValue={["limits"]}>
          <AccordionItem value="limits">
            <AccordionHeader>
              <AccordionTrigger className="flex w-full items-center justify-between text-sm font-medium">
                {t("settings.advanced")} · {t("settings.system.orchestration")}
                <ChevronDownIcon aria-hidden className="size-4" />
              </AccordionTrigger>
            </AccordionHeader>
            <AccordionPanel>
              <dl className="border-line grid grid-cols-[fit-content(14rem)_minmax(0,1fr)] gap-x-4 gap-y-2 rounded-lg border p-3 text-sm">
                <Row label={t("settings.system.mcp")} mono>{info.mcp_url ?? t("settings.system.mcpOff")}</Row>
                <Row label={t("settings.system.maxDepth")}>{count(limits.max_depth)}</Row>
                <Row label={t("settings.system.maxActive")}>{count(limits.max_active)}</Row>
                {limits.work_retries != null && (
                  <>
                    <Row label={t("settings.system.workRetries")}>{count(limits.work_retries)}</Row>
                    <Row label={t("settings.system.workCorrections")}>{count(limits.work_corrections ?? 0)}</Row>
                    <Row label={t("settings.system.workTimeout")}>{limits.work_timeout_secs ? span(limits.work_timeout_secs) : t("settings.system.noLimit")}</Row>
                    <Row label={t("settings.system.workFallback")} mono>{limits.work_fallback_preset ?? t("settings.system.mcpOff")}</Row>
                  </>
                )}
                <Row label={t("settings.system.maxTreeTasks")}>{count(limits.max_tree_tasks)}</Row>
                <Row label={t("settings.system.maxCost")}>
                  {limits.max_cost != null ? cost(limits.max_cost) : t("settings.system.noLimit")}
                </Row>
                <Row label={t("settings.system.maxDailyCost")}>
                  {limits.max_daily_cost != null
                    ? t("settings.system.dailySpent", { spent: money(info.spent_last_day ?? 0), max: money(limits.max_daily_cost) })
                    : t("settings.system.noLimit")}
                </Row>
                <Row label={t("settings.system.editor")} mono>{info.editor ?? "code"}</Row>
                <Row label={t("settings.system.autoPrune")}>
                  {limits.prune_days ? t("settings.system.autoPruneDays", { count: limits.prune_days }) : t("settings.system.off")}
                </Row>
                <Row label={t("settings.system.retryDelay")}>
                  {t("settings.system.seconds", { count: limits.retry_delay_secs ?? 10 })}
                </Row>
                <Row label={t("settings.system.maxRunning")}>
                  {limits.max_running != null ? count(limits.max_running) : t("settings.system.noLimit")}
                </Row>
                {limits.bot_runs_per_hour != null && (
                  <Row label={t("settings.system.botRunsPerHour")}>
                    {limits.bot_runs_per_hour > 0
                      ? t("settings.system.botRunsPerHourValue", { count: limits.bot_runs_per_hour })
                      : t("settings.system.noLimit")}
                  </Row>
                )}
                {limits.assistant_actions_per_hour != null && (
                  <Row label={t("settings.system.assistantActionsPerHour")}>
                    {limits.assistant_actions_per_hour > 0
                      ? t("settings.system.assistantActionsPerHourValue", { count: limits.assistant_actions_per_hour })
                      : t("settings.system.noLimit")}
                  </Row>
                )}
                <Row label={t("settings.system.resumeInterrupted")}>
                  {t(limits.resume_interrupted ? "settings.system.yes" : "settings.system.no")}
                </Row>
                {limits.live_sessions != null && (
                  <Row label={t("settings.system.liveSessions")}>
                    {limits.live_sessions > 0
                      ? t("settings.system.liveSessionsValue", { count: limits.live_sessions })
                      : t("settings.system.liveSessionsOff")}
                  </Row>
                )}
                {limits.live_sessions !== 0 && limits.live_idle_secs != null && (
                  <Row label={t("settings.system.liveIdle")}>{span(limits.live_idle_secs)}</Row>
                )}
                {limits.live_sessions !== 0 && limits.live_background_secs != null && (
                  <Row label={t("settings.system.liveBackground")}>{span(limits.live_background_secs)}</Row>
                )}
                {limits.permission_timeout_secs != null && (
                  <Row label={t("settings.system.permissionTimeout")}>{span(limits.permission_timeout_secs)}</Row>
                )}
                {info.session_scan_secs != null && (
                  <Row label={t("settings.system.sessionScan")}>
                    {info.session_scan_secs > 0
                      ? t("settings.system.sessionScanEvery", { count: info.session_scan_secs })
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.session_watch_secs != null && (
                  <Row label={t("settings.system.sessionWatch")}>
                    {info.session_watch_secs > 0
                      ? t("settings.system.sessionScanEvery", { count: info.session_watch_secs })
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.work_watch_secs != null && (
                  <Row label={t("settings.system.workWatch")}>
                    {info.work_watch_secs > 0
                      ? t("settings.system.sessionScanEvery", { count: info.work_watch_secs })
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.docbot_watch_secs != null && (
                  <Row label={t("settings.system.docbotWatch")}>
                    {info.docbot_watch_secs > 0
                      ? t("settings.system.sessionScanEvery", { count: info.docbot_watch_secs })
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.task_pr_watch_secs != null && (
                  <Row label={t("settings.system.taskPrWatch")}>
                    {info.task_pr_watch_secs > 0
                      ? t("settings.system.sessionScanEvery", { count: info.task_pr_watch_secs })
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.schedules_enabled != null && (
                  <Row label={t("settings.system.schedules")}>
                    {t(info.schedules_enabled ? "settings.system.schedulesOn" : "settings.system.schedulesOff")}
                  </Row>
                )}
                {info.shell && (
                  <Row label={t("settings.system.shell")} mono>{info.shell}</Row>
                )}
                {info.service_stop_secs != null && (
                  <Row label={t("settings.system.serviceStop")}>
                    {t("settings.system.serviceStopSeconds", { count: info.service_stop_secs })}
                  </Row>
                )}
                {info.live_narration && (
                  <Row label={t("settings.system.liveNarration")}>
                    {info.live_narration.base_url
                      ? `${info.live_narration.model} · ${info.live_narration.base_url}`
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.journal && (
                  <>
                    <Row label={t("settings.system.journalProvider")}>
                      {info.journal.provider.model ? `${info.journal.provider.name} · ${info.journal.provider.model}` : info.journal.provider.name}
                    </Row>
                    <Row label={t("settings.system.journalSpeechDays")}>
                      {info.journal.speech_days === 0
                        ? t("settings.system.journalSpeechForever")
                        : t("settings.system.journalSpeechDaysValue", { count: info.journal.speech_days })}
                    </Row>
                  </>
                )}
                {info.benchmarks && (
                  <Row label={t("settings.system.benchmarks")}>
                    {info.benchmarks.key_configured
                      ? t("settings.system.benchmarksValue", {
                        count: info.benchmarks.cached_models,
                        hours: info.benchmarks.ttl_hours,
                      })
                      : t("settings.system.benchmarksUnconfigured", { hours: info.benchmarks.ttl_hours })}
                  </Row>
                )}
                {info.service_health_secs != null && (
                  <Row label={t("settings.system.serviceHealth")}>
                    {t("settings.system.sessionScanEvery", { count: info.service_health_secs })}
                  </Row>
                )}
                {info.task_services_max != null && (
                  <Row label={t("settings.system.taskServicesMax")}>{count(info.task_services_max)}</Row>
                )}
                {info.credential_ttl_secs != null && (
                  <Row label={t("settings.system.credentialTtl")}>
                    {t("settings.system.sessionScanEvery", { count: info.credential_ttl_secs })}
                  </Row>
                )}
                {info.stdio_idle_secs != null && (
                  <Row label={t("settings.system.stdioIdle")}>
                    {t("settings.system.sessionScanEvery", { count: info.stdio_idle_secs })}
                  </Row>
                )}
                {info.tool_output_chars != null && (
                  <Row label={t("settings.system.toolOutput")}>
                    {t("settings.system.toolOutputValue", { count: info.tool_output_chars })}
                  </Row>
                )}
                {info.claude_plan_tools != null && (
                  <Row label={t("settings.system.claudePlanTools")}>
                    {t(info.claude_plan_tools ? "settings.system.claudePlanToolsOn" : "settings.system.claudePlanToolsOff")}
                  </Row>
                )}
                {info.jdk_dirs != null && (
                  <Row label={t("settings.system.jdkDirs")}>
                    {info.jdk_dirs.length > 0 ? (
                      <span className="flex flex-col font-mono text-xs">
                        {info.jdk_dirs.map((dir) => <span key={dir} className="break-all">{dir}</span>)}
                      </span>
                    ) : (
                      t("settings.system.jdkDirsDefault")
                    )}
                  </Row>
                )}
                {limits.github_status_secs != null && (
                  <Row label={t("settings.system.githubStatusCache")}>
                    {limits.github_status_secs > 0
                      ? t("settings.system.githubStatusCacheSeconds", { count: limits.github_status_secs })
                      : t("settings.system.off")}
                  </Row>
                )}
                {info.claude_homes && info.claude_homes.length > 0 && (
                  <Row label={t("settings.system.claudeHomes")}>
                    <span className="flex flex-col font-mono text-xs">
                      {info.claude_homes.map((home) => <span key={home} className="break-all">{home}</span>)}
                    </span>
                  </Row>
                )}
                {info.limits_dir && (
                  <Row label={t("settings.system.limitsDir")}>
                    <span className="font-mono text-xs break-all">{info.limits_dir}</span>
                  </Row>
                )}
              </dl>
            </AccordionPanel>
          </AccordionItem>
        </Accordion>
      )}

      {agents.length > 0 && (
        <section aria-labelledby="settings-system-agents" className="flex flex-col gap-2">
          <h3 id="settings-system-agents" className="text-sm font-medium">{t("settings.system.agents")}</h3>
          <ul aria-labelledby="settings-system-agents" className="border-line flex flex-col gap-2 rounded-lg border p-3 text-sm">
            {agents.map((agent) => (
              <li key={agent.kind} className="flex min-w-0 items-center gap-3">
                <AgentChip agent={agent.kind} />
                {agent.available ? (
                  <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <code className="min-w-0 truncate font-mono text-xs" title={agent.path ?? undefined}>{agent.path}</code>
                    <AgentVersion kind={agent.kind} active={active} />
                  </span>
                ) : (
                  <span className="text-failed">{t("settings.system.agentMissing", { binary: agent.binary })}</span>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}

      {info?.formats && <FormatsSection formats={info.formats} />}

      {info && <ToolsSection active={active} />}
    </>
  );
}

/** Linhas de log das CLIs que nenhum parser reconheceu: sinal de que a CLI mudou o formato. */
function FormatsSection({ formats }: { formats: FormatStats[] }) {
  const { t } = useTranslation();
  return (
    <section aria-labelledby="settings-system-formats" className="flex flex-col gap-2">
      <h3 id="settings-system-formats" className="text-sm font-medium">{t("settings.system.formats")}</h3>
      <p className="text-muted-fg text-xs">{t("settings.system.formatsHint")}</p>
      {formats.length === 0 ? (
        <p className="text-muted-fg text-sm">{t("settings.system.formatsEmpty")}</p>
      ) : (
        <ul aria-labelledby="settings-system-formats" className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
          {formats.map((f) => (
            <li key={`${f.agent}-${f.source}`} className="flex min-w-0 items-start gap-3">
              <AgentChip agent={f.agent} />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span>
                  <span className="font-medium">{t(f.source === "stream" ? "settings.system.formatStream" : "settings.system.formatSession")}</span>
                  {" · "}
                  <span className={cx(f.unknown_lines > 0 ? "text-failed" : "text-muted-fg")}>
                    {t("settings.system.formatUnknown", { unknown: count(f.unknown_lines), lines: count(f.lines) })}
                  </span>
                  {f.last_unknown_at && (
                    <span className="text-muted-fg"> · {t("settings.system.formatLastUnknown", { when: dateTime(f.last_unknown_at) })}</span>
                  )}
                </span>
                {f.unknown_types.length > 0 && (
                  <span className="text-muted-fg flex flex-wrap gap-x-3 gap-y-0.5 text-xs">
                    {f.unknown_types.map((u) => (
                      <code key={u.name} className="font-mono">
                        {t("settings.system.formatType", { name: u.name, count: count(u.count) })}
                      </code>
                    ))}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * `gh`, `az` e o editor como o daemon os enxerga: instalados, versão e login. O assistente de configuração
 * mostra só `gh` e `az` (`editor` falso), com o título dele.
 */
export function ToolsSection({ active, editor = true, title }: { active: boolean; editor?: boolean; title?: string }) {
  const { t } = useTranslation();
  const tools = useSystemTools(active);
  const checking = tools.isFetching;
  const headingId = useId();
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h3 id={headingId} className="text-sm font-medium">{title ?? t("settings.system.tools")}</h3>
        <Button
          onClick={() => void tools.refetch()} disabled={checking}
          className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
        >
          <RefreshCwIcon aria-hidden className={cx("size-3", checking && "animate-spin")} />
          {t("settings.system.toolsRecheck")}
        </Button>
      </div>
      {tools.isPending ? (
        <p className="text-muted-fg text-sm">{t("settings.system.toolsChecking")}</p>
      ) : tools.isError ? (
        <p className="text-failed text-sm">{t("settings.system.toolsError", { error: tools.error.message })}</p>
      ) : (
        <ul aria-labelledby={headingId} className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
          {tools.data.integrations.map((tool) => (
            <li key={tool.provider} className="flex min-w-0 items-start gap-3">
              <ToolState ok={!!tool.path && !tool.error && (tool.provider !== "azure_devops" || !!tool.extension)} missing={!tool.path} />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="font-medium">
                  {t(tool.provider === "github" ? "settings.system.toolGithub" : "settings.system.toolAzure")}{" "}
                  <code className="text-muted-fg font-mono text-xs">{tool.binary}</code>
                </span>
                {!tool.path ? (
                  <span className="text-failed">{t("settings.system.agentMissing", { binary: tool.binary })}</span>
                ) : (
                  <>
                    <code className="min-w-0 truncate font-mono text-xs" title={tool.path}>{tool.path}</code>
                    <span className="text-muted-fg text-xs">
                      {tool.version ? t("settings.system.versionOf", { version: tool.version }) : t("settings.system.versionUnknown")}
                    </span>
                    {tool.account ? (
                      <span className="text-xs">{t("settings.system.loggedAs", { account: tool.account })}</span>
                    ) : (
                      <span className="text-failed min-w-0 break-words text-xs">
                        {t("settings.system.notLogged", { error: tool.error ?? t("settings.system.noAccount") })}
                      </span>
                    )}
                    {tool.provider === "azure_devops" && (
                      tool.extension ? (
                        <span className="text-muted-fg text-xs">{t("settings.system.azExtension", { version: tool.extension })}</span>
                      ) : (
                        <span className="text-failed text-xs">{t("settings.system.azExtensionMissing")}</span>
                      )
                    )}
                  </>
                )}
              </span>
            </li>
          ))}
          {editor && <li className="flex min-w-0 items-start gap-3">
            <ToolState ok={!!tools.data.editor.path} missing={!tools.data.editor.path} />
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="font-medium">
                {t("settings.system.toolEditor")}{" "}
                <code className="text-muted-fg font-mono text-xs">{tools.data.editor.command}</code>
              </span>
              {tools.data.editor.path ? (
                <code className="min-w-0 truncate font-mono text-xs" title={tools.data.editor.path}>{tools.data.editor.path}</code>
              ) : (
                <span className="text-failed">{t("settings.system.editorMissing")}</span>
              )}
            </span>
          </li>}
        </ul>
      )}
    </section>
  );
}

function ToolState({ ok, missing }: { ok: boolean; missing: boolean }) {
  const { t } = useTranslation();
  const label = t(ok ? "settings.system.toolOk" : missing ? "settings.system.toolMissing" : "settings.system.toolProblem");
  return (
    <span role="img" aria-label={label} title={label} className="mt-1.5 flex">
      <span aria-hidden className={cx("size-2 rounded-pill", ok ? "bg-completed" : "bg-failed")} />
    </span>
  );
}

function AgentVersion({ kind, active }: { kind: AgentKind; active: boolean }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const version = useAgentVersion(kind, active);
  const [checking, setChecking] = useState(false);
  const recheck = async () => {
    setChecking(true);
    // Erro fica no estado da consulta e aparece abaixo; aqui não há o que tratar.
    await qc
      .fetchQuery({ queryKey: ["agent-version", kind], queryFn: () => api.agentVersion(kind, true), staleTime: 0 })
      .catch(() => {});
    setChecking(false);
  };
  return (
    <span className="flex items-center gap-2 text-xs">
      {version.isPending || checking ? (
        <span className="text-muted-fg">{t("settings.system.versionChecking")}</span>
      ) : version.isError ? (
        <span className="text-failed min-w-0 break-words">{t("settings.system.versionError", { error: version.error.message })}</span>
      ) : (
        <span className="text-muted-fg">{t("settings.system.versionOf", { version: version.data.version })}</span>
      )}
      <Button
        aria-label={t("settings.system.versionRecheck", { agent: AGENT_LABEL[kind] })}
        title={t("settings.system.versionRecheck", { agent: AGENT_LABEL[kind] })}
        onClick={() => void recheck()} disabled={checking}
        className="text-muted-fg h-auto border-transparent bg-transparent p-0.5 shadow-none"
      >
        <RefreshCwIcon aria-hidden className="size-3" />
      </Button>
    </span>
  );
}

function Row({ label, mono, children }: { label: string; mono?: boolean; children: React.ReactNode }) {
  return (
    <>
      <dt className="text-muted-fg">{label}</dt>
      <dd className={cx("min-w-0", mono ? "font-mono text-xs leading-5 break-all" : "break-words")}>{children}</dd>
    </>
  );
}
