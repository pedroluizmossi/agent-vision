import { ActionButton } from "@/components/ActionButton";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ExternalLinkIcon, ScrollTextIcon, ServerIcon } from "lucide-react";
import type { Project, Service, ServiceUsage } from "@/api";
import { openExternal } from "@/lib/links";
import { useServiceTail, type TailEntry } from "@/lib/service-live";
import { SERVICE_DOT, portUrl, selectService, type ServiceAction, usePendingServiceActions, useServiceAction, usageParts } from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";
import { elapsed } from "@/lib/format";
import { cx } from "@/lib/cx";
import { CARD, cardButton, type CardFrame, cardSize, FocusButton, useStickToEnd } from "./card";
import { PlainButton } from "@/components/PlainButton";

const LEVEL_CLASS: Record<NonNullable<TailEntry["level"]>, string> = {
  error: "text-failed font-medium",
  warn: "text-cancelled font-medium",
  info: "text-muted-fg",
  debug: "text-muted-fg opacity-70",
};

/** Uma entrada do log numa linha: nível, logger e mensagem; o stack trace vira um resumo embaixo. */
function LogEntry({ entry, wrap }: { entry: TailEntry; wrap: boolean }) {
  const { t } = useTranslation();
  const tone = entry.level === "error" ? "text-failed" : undefined;
  const text = wrap ? "break-words whitespace-pre-wrap" : "truncate";
  return (
    <li className="grid grid-cols-[3.25rem_minmax(0,9rem)_minmax(0,1fr)] gap-x-2">
      {entry.label ? (
        <>
          <span className={entry.level ? LEVEL_CLASS[entry.level] : "text-muted-fg"}>{entry.label}</span>
          <span className="text-muted-fg truncate" title={entry.logger}>{entry.logger}</span>
          <span className={cx(text, tone)} title={wrap ? undefined : entry.message}>{entry.message}</span>
        </>
      ) : (
        <span className={cx("col-span-3", text)} title={wrap ? undefined : entry.message}>{entry.message}</span>
      )}
      {entry.extra > 0 && (
        <span className={cx("text-muted-fg col-span-2 col-start-2 flex min-w-0 gap-2", entry.level === "error" && "text-failed/80")}>
          <span className={text} title={wrap ? undefined : entry.detail}>{entry.detail}</span>
          {entry.extra > 1 && <span className="shrink-0">{t("live.moreLines", { count: entry.extra - 1 })}</span>}
        </span>
      )}
    </li>
  );
}

/** Um serviço com processo no daemon: estado, fim do log ao vivo e os controles de parar e reiniciar. */
export function ServiceCard({
  service,
  usage,
  project,
  patterns,
  now,
  focused,
  roomy,
  compact,
  onFocus,
}: { service: Service; usage?: ServiceUsage; project?: Project; patterns: readonly RegExp[]; now: number } & CardFrame) {
  const { t } = useTranslation();
  const resources = usageParts(t, usage);
  const entries = useServiceTail(service, patterns);
  const action = useServiceAction();
  const pending = usePendingServiceActions()[service.id];
  const target = {
    kind: "service" as const, id: service.id,
    source: { service, busy: !!pending, perform: (kind: ServiceAction) => action.mutate({ id: service.id, action: kind }) },
  };
  const started = service.started_at ? Date.parse(service.started_at) : NaN;
  const last = entries.at(-1);
  const list = useStickToEnd<HTMLOListElement>(`${compact}:${last?.n}:${last?.extra}:${focused}`);
  const openLog = () => {
    selectService(service.id);
    toolWindows.show("services", { focus: true });
  };
  return (
    <li aria-label={service.name} data-flip-id={`service:${service.id}`} className={cx(CARD, cardSize(focused, roomy, compact))}>
      <div className="border-line flex flex-col gap-1 border-b px-3 py-2">
        <div className="flex items-center gap-2">
          <ServerIcon role="img" aria-label={t("live.badgeService")} className="text-muted-fg size-4 shrink-0" />
          <span className="min-w-0 flex-1 truncate text-sm font-medium" title={service.name}>{service.name}</span>
          <span className="flex shrink-0">
            <Button
              className={cardButton}
              aria-label={t("live.serviceLog", { name: service.name })}
              title={t("live.serviceLog", { name: service.name })}
              onClick={openLog}
            >
              <ScrollTextIcon aria-hidden className="size-4" />
            </Button>
            <ActionButton id="services.restart" target={target} iconOnly label={t("services.restartNamed", { name: service.name })} className={cardButton} />
            <ActionButton id="services.stop" target={target} iconOnly label={t("services.stopNamed", { name: service.name })} className={cardButton} />
            <FocusButton name={service.name} focused={focused} onFocus={onFocus} />
          </span>
        </div>
        <div className="text-muted-fg flex flex-wrap items-center gap-x-3 gap-y-0.5 text-xs tabular-nums">
          <span className="text-fg flex items-center gap-1.5">
            <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
            {t(`services.status.${service.status}`)}
          </span>
          {service.port != null && (
            <PlainButton
              className="hover:text-fg flex shrink-0 items-center gap-1 font-mono underline-offset-2 hover:underline"
              aria-label={t("services.openPort", { port: service.port })}
              onClick={() => void openExternal(portUrl(service.port!))}
            >
              :{service.port} <ExternalLinkIcon aria-hidden className="size-3" />
            </PlainButton>
          )}
          {Number.isFinite(started) && <span>{t("services.uptime", { duration: elapsed(now - started) })}</span>}
          {resources.length > 0 && <span title={t("services.usage")}>{resources.join(" · ")}</span>}
          {service.pid != null && <span>{t("services.pid", { pid: service.pid })}</span>}
          {project && <span className="min-w-0 truncate" title={project.path}>{project.name}</span>}
        </div>
      </div>
      {action.isError && <p role="alert" className="text-failed px-3 pt-2 text-xs">{action.error.message}</p>}
      <ol
        ref={list.ref}
        onScroll={list.onScroll}
        tabIndex={0}
        aria-label={t("live.serviceLines")}
        className="min-h-0 flex-1 overflow-y-auto px-3 py-2 font-mono text-xs leading-5"
      >
        {entries.length === 0 && <li className="text-muted-fg font-sans">{t("live.serviceNoLines")}</li>}
        {(compact ? entries.slice(-1) : entries).map((entry) => <LogEntry key={entry.n} entry={entry} wrap={focused} />)}
      </ol>
    </li>
  );
}
