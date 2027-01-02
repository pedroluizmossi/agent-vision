import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { DAEMON_ADDR, type DaemonHealth, type SystemInfo } from "@/api";
import { SystemRow, SystemRows } from "@/components/settings/system/SystemRow";
import { runAction } from "@/lib/actions";
import { bytes, count, dateTime } from "@/lib/format";
import { providerOf } from "@/lib/providers";
import { useOwnDaemon } from "@/lib/daemon";
import { cacheFor, duration, every } from "@/lib/system-diagnostics";
import { tauri, useDaemonEmbedded } from "@/lib/tauri";

/** Daemon e armazenamento: endereço, processo, ciclo de vida, banco, pastas e o barramento. */
export function DaemonRows({ info, health }: { info: SystemInfo; health?: DaemonHealth }) {
  const { t } = useTranslation();
  // Só o app desktop sabe se subiu o daemon; no navegador a linha não aparece.
  const desktop = tauri() !== undefined;
  const embedded = useDaemonEmbedded();
  const own = useOwnDaemon();
  const addr = info.addr ?? DAEMON_ADDR;
  return (
    <SystemRows>
      <SystemRow id="address" mono copy={addr}>{addr}</SystemRow>
      {info.machines_addr !== undefined && (
        <SystemRow id="machinesAddr" mono={info.machines_addr !== null} tone={info.machines_addr ? undefined : "muted"} copy={info.machines_addr}>
          {info.machines_addr ?? t("settings.system.machinesAddrOff")}
        </SystemRow>
      )}
      {/* Só quem recebe máquinas guarda cópia das conversas delas. */}
      {info.machines_addr && info.remote_cache_mb != null && (
        <SystemRow id="remoteCache">
          {/* Como a variável foi escrita: 512 é "512 MB". */}
          {info.remote_cache_mb > 0 ? bytes(info.remote_cache_mb * 1_000_000) : t("settings.system.noLimit")}
        </SystemRow>
      )}
      {info.remote_code_mb != null && (
        <SystemRow id="remoteCode">
          {info.remote_code_mb > 0 ? bytes(info.remote_code_mb * 1_000_000) : t("settings.system.noLimit")}
        </SystemRow>
      )}
      <SystemRow id="process" mono copy={info.executable}>
        {info.executable ?? "—"} · {t("settings.system.pidValue", { pid: info.pid })}
      </SystemRow>
      {desktop && (
        <SystemRow id="lifecycle">{t(embedded ? "settings.system.lifecycleEmbedded" : own ? "settings.system.lifecycleOwn" : "settings.system.lifecycleExternal")}</SystemRow>
      )}
      <SystemRow id="startedAt">{dateTime(info.started_at)}</SystemRow>
      <SystemRow id="database" mono copy={info.db_path}>{info.db_path}</SystemRow>
      {health?.db_bytes != null && <SystemRow id="dbSize">{bytes(health.db_bytes)}</SystemRow>}
      {info.db_backup != null && (
        <SystemRow id="dbBackup" tone={info.db_backup ? undefined : "muted"}>
          {t(info.db_backup ? "settings.system.dbBackupOn" : "settings.system.dbBackupOff")}
        </SystemRow>
      )}
      <SystemRow id="worktrees" mono copy={info.worktrees}>{info.worktrees}</SystemRow>
      {info.projects_dir && <SystemRow id="projectsDir" mono copy={info.projects_dir}>{info.projects_dir}</SystemRow>}
      {info.clone_hosts && (
        <SystemRow id="cloneHosts" mono={info.clone_hosts.length > 0}>
          {info.clone_hosts.join(", ") || t("settings.system.cloneHostsNone")}
        </SystemRow>
      )}
      {info.skills_dir && <SystemRow id="skillsDir" mono copy={info.skills_dir}>{info.skills_dir}</SystemRow>}
      {health?.subscribers != null && <SystemRow id="subscribers">{count(health.subscribers)}</SystemRow>}
      {health?.bus_lagged != null && (
        <SystemRow id="busLagged" tone={health.bus_lagged > 0 ? "failed" : undefined}
          detail={health.bus_lagged > 0 ? t("settings.system.busLaggedHint") : undefined}>
          {count(health.bus_lagged)}
        </SystemRow>
      )}
    </SystemRows>
  );
}

/** Serviços e ambiente: o shell, o que está de pé, prazos dos serviços e as pastas de JDKs. */
export function ServiceRows({ info, health }: { info: SystemInfo; health?: DaemonHealth }) {
  const { t } = useTranslation();
  return (
    <SystemRows>
      {info.shell && (
        <SystemRow id="shell" mono copy={info.shell}>
          {info.shell}{info.shell_kind && ` · ${t(`settings.system.shellKind.${info.shell_kind}`)}`}
        </SystemRow>
      )}
      {health?.services != null && <SystemRow id="runningServices">{count(health.services)}</SystemRow>}
      {health?.terminals != null && <SystemRow id="terminals">{count(health.terminals)}</SystemRow>}
      {info.service_stop_secs != null && (
        <SystemRow id="serviceStop">{t("settings.system.serviceStopValue", { span: duration(info.service_stop_secs) })}</SystemRow>
      )}
      {info.service_health_secs != null && <SystemRow id="serviceHealth">{every(t, info.service_health_secs)}</SystemRow>}
      {info.task_services_max != null && <SystemRow id="taskServicesMax">{count(info.task_services_max)}</SystemRow>}
      {info.jdk_dirs != null && (
        <SystemRow id="jdkDirs" mono={info.jdk_dirs.length > 0} copy={info.jdk_dirs.length ? info.jdk_dirs.join("\n") : null}>
          {info.jdk_dirs.length > 0
            ? <span className="flex flex-col">{info.jdk_dirs.map((dir) => <span key={dir}>{dir}</span>)}</span>
            : t("settings.system.jdkDirsDefault")}
        </SystemRow>
      )}
    </SystemRows>
  );
}

/** Automações e agendamentos: o relógio dos agendamentos e as vigias que releem fontes de fora. */
export function AutomationRows({ info }: { info: SystemInfo }) {
  const { t } = useTranslation();
  const repoStatusSecs = info.limits.repo_status_secs;
  // As vigias têm a mesma forma: intervalo em segundos, zero desliga.
  const watches = [
    ["workWatch", info.work_watch_secs],
    ["botPrWatch", info.bot_pr_watch_secs],
    ["taskPrWatch", info.task_pr_watch_secs],
  ] as const;
  return (
    <SystemRows>
      {info.schedules_enabled != null && (
        <SystemRow id="schedules" tone={info.schedules_enabled ? undefined : "muted"}>
          {t(info.schedules_enabled ? "settings.system.schedulesOn" : "settings.system.schedulesOff")}
        </SystemRow>
      )}
      {watches.map(([id, secs]) => secs != null && <SystemRow key={id} id={id}>{every(t, secs)}</SystemRow>)}
      {info.idle_watch_factor != null && (
        <SystemRow id="idleWatch" detail={t("settings.system.idleWatchHint")}>
          {info.idle_watch_factor > 1 ? t("settings.system.idleWatchValue", { factor: count(info.idle_watch_factor) }) : t("settings.system.idleWatchSame")}
        </SystemRow>
      )}
      {repoStatusSecs != null && (
        <SystemRow id="repoStatusCache">{cacheFor(t, repoStatusSecs)}</SystemRow>
      )}
    </SystemRows>
  );
}

/** Benchmarks: a fonte, o cache, a chave e a validade. */
export function BenchmarkRows({ info }: { info: SystemInfo }) {
  const { t } = useTranslation();
  const configure = (tab: string) => (
    <Button onClick={() => runAction("app.settings", { tab })}
      className="text-muted-fg ms-1 h-auto shrink-0 border-transparent bg-transparent px-1 py-0 text-xs shadow-none">
      {t("settings.system.configure")}
    </Button>
  );
  const bench = info.benchmarks;
  return (
    <SystemRows>
      {bench && (
        <SystemRow id="benchmarks" action={configure("benchmarks")}
          detail={(
            <span className="flex flex-col">
              <span>
                {bench.key_configured
                  ? t("settings.system.benchmarksKeyStored")
                  : t("settings.system.benchmarksKeyNone")}
              </span>
              <span className={bench.stale && bench.key_configured ? "text-failed" : undefined}>
                {bench.fetched_at ? t("settings.system.benchmarksFetched", { when: dateTime(bench.fetched_at) }) : t("settings.system.benchmarksNever")}
                {bench.stale && ` · ${t("settings.system.benchmarksStale")}`}
              </span>
            </span>
          )}>
          {t("settings.system.benchmarksValue", { count: bench.cached_models, source: (bench.provider && providerOf(bench.provider)?.label) ?? t("settings.system.benchmarksNoSource"), hours: bench.ttl_hours })}
        </SystemRow>
      )}
    </SystemRows>
  );
}
