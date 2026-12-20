import { useId, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangleIcon, ChevronRightIcon, CircleAlertIcon, RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { DaemonHealth, SystemInfo } from "@/api";
import { cx } from "@/lib/cx";
import { count, span, timeOfDay } from "@/lib/format";
import type { Connection, Problem } from "@/lib/system-diagnostics";

const DOT: Record<Connection["state"], string> = {
  connecting: "bg-queued animate-pulse",
  healthy: "bg-completed",
  degraded: "bg-failed",
  denied: "bg-failed",
  offline: "bg-failed",
};

/**
 * O topo da aba: o estado real da conexão (com o motivo, a hora da última leitura boa e se o dado está velho),
 * "Verificar novamente" e um resumo do daemon: versão, tempo no ar, tarefas (rodando, na fila e processos) e memória.
 */
export function SystemOverview({ connection, info, health, usage, checking, onRecheck, tools }: {
  connection: Connection;
  info?: SystemInfo;
  health?: DaemonHealth;
  usage: string[];
  checking: boolean;
  onRecheck: () => void;
  /** Botões a mais na barra (o "Copiar diagnóstico"). */
  tools?: ReactNode;
}) {
  const { t } = useTranslation();
  const titleId = useId();
  const bad = connection.state !== "healthy" && connection.state !== "connecting";
  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h3 id={titleId} className="sr-only">{t("settings.system.overview")}</h3>
          <p role="status" data-system-field="status" className="flex items-center gap-2 text-sm font-medium data-highlight:bg-primary/10">
            <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", DOT[connection.state])} />
            <span className={cx(bad && "text-failed")}>{t(`settings.system.connection.${connection.state}`)}</span>
          </p>
          {connection.reason && (
            <p className="text-muted-fg text-xs break-words">
              {t(`settings.system.reason.${connection.reason}`, { status: connection.status })}
              {connection.detail && <> · {t("settings.system.reasonDetail", { detail: connection.detail })}</>}
            </p>
          )}
          <p className="text-muted-fg text-xs">
            {connection.updatedAt
              ? t("settings.system.updatedAt", { time: timeOfDay(new Date(connection.updatedAt).toISOString()) })
              : t("settings.system.neverUpdated")}
            {connection.stale && <span className="text-failed"> · {t("settings.system.staleData")}</span>}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-1">
          {tools}
          <Button onClick={onRecheck} disabled={checking} className="h-auto gap-1.5 px-2 py-1 text-xs">
            <RefreshCwIcon aria-hidden className={cx("size-3.5", checking && "animate-spin")} />
            {t("settings.system.recheck")}
          </Button>
        </div>
      </div>
      {info && (
        <dl className="grid grid-cols-[repeat(auto-fill,minmax(9rem,1fr))] gap-2">
          <Tile id="version" label={t("settings.system.version")} mono>{info.version}</Tile>
          {health?.uptime_secs != null && <Tile id="uptime" label={t("settings.system.uptime")}>{span(health.uptime_secs)}</Tile>}
          {health?.tasks && (
            <Tile id="activeTasks" label={t("settings.system.activeTasks")}>
              {t("settings.system.activeTasksValue", { running: health.tasks.running, queued: health.tasks.queued })}
              <span className="text-muted-fg block text-xs">{t("settings.system.processes", { count: health.tasks.processes })}</span>
            </Tile>
          )}
          {usage.length > 0 && <Tile id="usage" label={t("settings.system.usage")}>{usage.join(" · ")}</Tile>}
        </dl>
      )}
    </section>
  );
}

function Tile({ id, label, mono, children }: { id: string; label: string; mono?: boolean; children: ReactNode }) {
  return (
    <div data-system-field={id} className="border-line flex min-w-0 flex-col gap-0.5 rounded-lg border px-3 py-2 data-highlight:bg-primary/10">
      <dt className="text-muted-fg text-xs">{label}</dt>
      <dd className={cx("min-w-0 text-sm", mono ? "font-mono text-xs leading-5 break-all" : "break-words")}>{children}</dd>
    </div>
  );
}

/** Os problemas encontrados, os erros primeiro, cada um com o caminho para a linha do detalhe. */
export function SystemAttention({ problems, onOpen }: { problems: readonly Problem[]; onOpen: (problem: Problem) => void }) {
  const { t } = useTranslation();
  const id = useId();
  if (problems.length === 0) return null;
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <h3 id={id} className="text-sm font-medium">
        {t("settings.system.attention")} <span className="text-muted-fg font-normal">({count(problems.length)})</span>
      </h3>
      <ul aria-labelledby={id} className="border-line divide-line flex flex-col divide-y rounded-lg border text-sm">
        {problems.map((problem) => {
          const Icon = problem.severity === "error" ? CircleAlertIcon : AlertTriangleIcon;
          const text = t(problem.key, problem.values ?? {});
          return (
            <li key={problem.id} className="flex min-w-0 items-start gap-2 px-3 py-2">
              <Icon aria-hidden className={cx("mt-0.5 size-4 shrink-0", problem.severity === "error" ? "text-failed" : "text-queued")} />
              <span className="sr-only">{t(`settings.system.severity.${problem.severity}`)}:</span>
              <span className="min-w-0 flex-1 break-words">{text}</span>
              <Button onClick={() => onOpen(problem)} aria-label={t("settings.system.seeDetail", { problem: text })}
                className="text-muted-fg h-auto shrink-0 gap-1 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none">
                {t("settings.system.seeDetailShort")}
                <ChevronRightIcon aria-hidden className="size-3.5" />
              </Button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
