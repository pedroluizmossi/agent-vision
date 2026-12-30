import { useTranslation } from "react-i18next";
import { ScrollTextIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import type { Service, ServiceUsage } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { PlainButton } from "@/components/PlainButton";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import { portUrl, selectService, SERVICE_DOT, type ServiceAction, usageParts, usePendingServiceActions, useServiceAction } from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";

const icon = "text-muted-fg h-auto border-transparent bg-transparent px-1.5 py-1 shadow-none";

/** Um serviço com processo, numa linha: estado, porta, consumo e os controles. O log inteiro fica na janela Serviços. */
export function ServiceRow({ service, usage }: { service: Service; usage?: ServiceUsage }) {
  const { t } = useTranslation();
  const action = useServiceAction();
  const pending = usePendingServiceActions()[service.id];
  const target = {
    kind: "service" as const, id: service.id,
    source: { service, busy: !!pending, perform: (kind: ServiceAction) => action.mutate({ id: service.id, action: kind }) },
  };
  const resources = usageParts(t, usage);
  const log = t("live.serviceLog", { name: service.name });
  return (
    <li aria-label={service.name} className="flex min-w-0 flex-wrap items-center gap-x-2 px-3 py-1.5 text-xs">
      <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
      <span className="min-w-0 truncate font-medium">{service.name}</span>
      <span className="text-muted-fg shrink-0">{t(`services.status.${service.status}`)}</span>
      {service.port != null && (
        <PlainButton aria-label={t("services.openPort", { port: service.port })} onClick={() => void openExternal(portUrl(service.port!))} className="shrink-0 cursor-pointer font-mono hover:underline">
          :{service.port}
        </PlainButton>
      )}
      {resources.length > 0 && <span title={t("services.usage")} className="text-muted-fg shrink-0 tabular-nums">{resources.join(" · ")}</span>}
      <span className="ms-auto flex shrink-0">
        <Button className={icon} aria-label={log} title={log} onClick={() => {
          selectService(service.id);
          toolWindows.show("services", { focus: true });
        }}>
          <ScrollTextIcon aria-hidden className="size-4" />
        </Button>
        <ActionButton id="services.restart" target={target} iconOnly label={t("services.restartNamed", { name: service.name })} className={icon} />
        <ActionButton id="services.stop" target={target} iconOnly label={t("services.stopNamed", { name: service.name })} className={icon} />
      </span>
      {action.isError && <p role="alert" className="text-failed basis-full">{action.error.message}</p>}
    </li>
  );
}
