// A seção Servidores dos painéis de detalhes do chat, da tarefa e da sessão local (ADR 0032): os serviços do projeto
// da conversa, com estado, endereço e os controles da janela Serviços. O agent alcança os mesmos serviços pelas
// ferramentas MCP; só a tarefa que subiu um serviço o vê marcado como dela.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ExternalLinkIcon, PlayIcon, RotateCwIcon, SquareIcon } from "lucide-react";
import type { Service } from "@/api";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import {
  SERVICE_DOT,
  portUrl,
  selectService,
  serviceControls,
  usePendingServiceActions,
  useServiceAction,
  useServices,
} from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";

const HEADING = "text-muted-fg text-xs font-semibold tracking-wide uppercase";
const ICON = "text-muted-fg hover:text-fg size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none";

function openServices(id?: string) {
  if (id) selectService(id);
  toolWindows.show("services", { focus: true });
}

export function ChatServers({ projectId, taskId }: { projectId: string; taskId?: string }) {
  const { t } = useTranslation();
  const services = (useServices().data ?? []).filter((service) => service.project_id === projectId);
  const action = useServiceAction();
  const pending = usePendingServiceActions();

  return (
    <section aria-label={t("chat.servers")} className="flex flex-col gap-2">
      <h3 className={HEADING}>{t("chat.servers")}</h3>
      {services.length === 0 ? (
        <div className="flex flex-col items-start gap-1">
          <p className="text-muted-fg text-xs">{t("chat.noServers")}</p>
          <Button className="h-7 px-2 text-xs" onClick={() => openServices()}>{t("chat.openServices")}</Button>
        </div>
      ) : (
        <ul aria-label={t("chat.serverList")} className="flex flex-col gap-1">
          {services.map((service) => (
            <ServerRow
              key={service.id}
              service={service}
              mine={taskId != null && service.started_by === taskId}
              busy={pending[service.id] !== undefined}
              onAction={(kind) => action.mutate({ id: service.id, action: kind })}
            />
          ))}
        </ul>
      )}
      {action.isError && <p role="alert" className="text-failed text-xs">{action.error.message}</p>}
    </section>
  );
}

function ServerRow({ service, mine, busy, onAction }: {
  service: Service;
  mine: boolean;
  busy: boolean;
  onAction: (action: "start" | "stop" | "restart") => void;
}) {
  const { t } = useTranslation();
  const controls = serviceControls(service.status);
  const name = service.name;
  const url = service.port != null ? portUrl(service.port) : null;
  return (
    <li className="flex min-w-0 items-center gap-1 text-sm">
      <button
        type="button"
        title={t("chat.openService", { name })}
        onClick={() => openServices(service.id)}
        className="focus-visible:outline-primary hover:bg-muted flex min-w-0 flex-1 flex-col items-start rounded-md px-1 py-0.5 text-start focus-visible:outline-2"
      >
        <span className="flex max-w-full min-w-0 items-center gap-2">
          <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
          <span className="truncate font-medium">{name}</span>
        </span>
        <span className="text-muted-fg max-w-full truncate ps-4 text-xs">
          {[t(`services.status.${service.status}`), ...(mine ? [t("chat.startedHere")] : [])].join(" · ")}
        </span>
      </button>
      {url && (
        <Button
          aria-label={t("services.openPort", { port: service.port })}
          title={url}
          onClick={() => void openExternal(url)}
          className={cx(ICON, "w-auto gap-1 px-1 text-xs tabular-nums")}
        >
          :{service.port}
          <ExternalLinkIcon aria-hidden className="size-3" />
        </Button>
      )}
      {controls.restart && (
        <Button aria-label={t("services.restartNamed", { name })} title={t("services.restart")} disabled={busy}
          onClick={() => onAction("restart")} className={ICON}>
          <RotateCwIcon aria-hidden className="size-4" />
        </Button>
      )}
      {controls.stop || service.status === "stopping" ? (
        <Button aria-label={t("services.stopNamed", { name })} title={t("services.stop")} disabled={busy || !controls.stop}
          onClick={() => onAction("stop")} className={cx(ICON, "text-failed")}>
          <SquareIcon aria-hidden className="size-4" />
        </Button>
      ) : (
        <Button aria-label={t("services.startNamed", { name })} title={t("services.start")} disabled={busy || !controls.start}
          onClick={() => onAction("start")} className={cx(ICON, "text-running")}>
          <PlayIcon aria-hidden className="size-4" />
        </Button>
      )}
    </li>
  );
}
