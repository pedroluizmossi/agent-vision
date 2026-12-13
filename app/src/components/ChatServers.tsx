import { ActionButton } from "./ActionButton";
// A seção Servidores dos painéis de detalhes do chat, da tarefa e da sessão local (ADR 0032): os serviços do projeto
// da conversa, com estado, endereço e os controles da janela Serviços. O agent alcança os mesmos serviços pelas
// ferramentas MCP; só a tarefa que subiu um serviço o vê marcado como dela.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { ExternalLinkIcon } from "lucide-react";
import type { Service } from "@/api";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import {
  type ServiceAction,
  SERVICE_DOT,
  portUrl,
  selectService,
  serviceControls,
  usePendingServiceActions,
  useServiceAction,
  useServices,
} from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";
import { defineControl } from "@/lib/control-actions";

const openServicesAction = defineControl("chatServers.openServices", "chat.openServices");
const openServiceAction = defineControl("chatServers.openService", "chat.openService");
const openPortAction = defineControl("chatServers.openPort", "services.openPort");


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
          <Button className="h-7 px-2 text-xs" {...openServicesAction.button(() => openServices())}>{t("chat.openServices")}</Button>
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
  onAction: (action: ServiceAction) => void;
}) {
  const { t } = useTranslation();
  const controls = serviceControls(service.status);
  const name = service.name;
  const target = { kind: "service" as const, id: service.id, source: { service, busy, perform: onAction } };
  const url = service.port != null ? portUrl(service.port) : null;
  return (
    <li className="flex min-w-0 items-center gap-1 text-sm">
      <button
        type="button"
        title={t("chat.openService", { name })}
        {...openServiceAction.button(() => openServices(service.id))}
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
          {...openPortAction.button(() => void openExternal(url))}
          className={cx(ICON, "w-auto gap-1 px-1 text-xs tabular-nums")}
        >
          :{service.port}
          <ExternalLinkIcon aria-hidden className="size-3" />
        </Button>
      )}
      {controls.restart && (
        <ActionButton id="services.restart" target={target} iconOnly label={t("services.restartNamed", { name })} className={ICON} />
      )}
      {controls.stop || service.status === "stopping" ? (
        <ActionButton id="services.stop" target={target} iconOnly label={t("services.stopNamed", { name })} className={cx(ICON, "text-failed")} />
      ) : (
        <ActionButton id="services.start" target={target} iconOnly label={t("services.startNamed", { name })} className={cx(ICON, "text-running")} />
      )}
    </li>
  );
}
