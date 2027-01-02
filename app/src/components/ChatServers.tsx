import { ActionButton } from "./ActionButton";
// A seção Servidores dos painéis de detalhes do chat, da tarefa e da sessão local (ADR 0032): os serviços do projeto
// da conversa, com estado, endereço e os controles da janela Serviços. O agent alcança os mesmos serviços pelas
// ferramentas MCP; só a tarefa que subiu um serviço o vê marcado como dela.
// Numa tarefa isolada com a worktree aberta (ADR 0037), a seção mostra antes a versão da tarefa: os mesmos serviços
// rodando o código da worktree, em porta própria, ao lado dos do projeto.
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { useUserSettings } from "@/lib/settings-context";
import { count } from "@/lib/format";
import { useProjects } from "@/lib/daemon";
import { DetailGroup } from "./DetailGroup";
import { ExternalLinkIcon, ServerIcon } from "lucide-react";
import type { Service } from "@/api";
import { cx } from "@/lib/cx";
import { openExternal } from "@/lib/links";
import {
  type ServiceAction,
  SERVICE_DOT,
  hasProcess,
  portUrl,
  selectService,
  serviceControls,
  usePendingServiceActions,
  usePendingTaskServiceActions,
  useServiceAction,
  useServicePrefs,
  useServices,
  useTaskServiceAction,
  useTaskServices,
} from "@/lib/services";
import { toolWindows } from "@/lib/tool-windows";
import { PlainButton } from "@/components/PlainButton";

const ICON = "text-muted-fg hover:text-fg size-7 shrink-0 border-transparent bg-transparent p-0 shadow-none";

function openServices(id?: string) {
  if (id) selectService(id);
  toolWindows.show("services", { focus: true });
}

export function ChatServers({ projectId, taskId, worktreeOpen = false }: { projectId: string; taskId?: string; worktreeOpen?: boolean }) {
  const { t } = useTranslation();
  // O que o projeto escolheu mostrar, de qualquer projeto (ADR 0082); sem escolha, os dele. Os de fora que importam agora (rodando, ou
  // que caíram depois de esta conversa os iniciar) vão para um grupo à parte; os outros ficam na janela Serviços.
  const chosen = useServicePrefs(projectId).prefs?.shown;
  const projects = useProjects().data ?? [];
  const all = useServices().data ?? [];
  const services = all
    .filter((service) => chosen ? chosen.includes(service.id) : service.project_id === projectId)
    .sort((a, b) => Number(b.project_id === projectId) - Number(a.project_id === projectId));
  const outside = chosen ? [] : all.filter((service) => service.project_id !== projectId
    && (hasProcess(service.status) || (service.status === "exited" && taskId != null && service.started_by === taskId)));
  // A escolha é da lista do projeto: a versão da tarefa é o trabalho dela, e aparece mesmo com os serviços dele escondidos.
  const own = all.some((service) => service.project_id === projectId);
  const { detailStopped, detailActiveFirst } = useUserSettings();
  const active = services.filter(s => hasProcess(s.status));
  const visible = !detailStopped ? active : detailActiveFirst ? [...active, ...services.filter(s => !hasProcess(s.status))] : services;
  const action = useServiceAction();
  const pending = usePendingServiceActions();
  const row = (service: Service) => (
    <ServerRow
      key={service.id}
      service={service}
      from={service.project_id === projectId ? undefined : projects.find((p) => p.id === service.project_id)?.name}
      mine={taskId != null && service.started_by === taskId}
      busy={pending[service.id] !== undefined}
      onAction={(kind) => action.mutate({ id: service.id, action: kind })}
    />
  );

  return (
    <DetailGroup id="servers" initial={false} label={t("chat.servers")} icon={ServerIcon}
      summary={t("details.active", { active: count(active.length), total: count(services.length) })}>
      {taskId && worktreeOpen && own && <TaskServers taskId={taskId} />}
      {services.length === 0 ? (
        <p className="text-muted-fg text-xs">{t("chat.noServers")}</p>
      ) : (
        <ul aria-label={t("chat.serverList")} className="flex flex-col gap-1">
          {visible.map(row)}
        </ul>
      )}
      {outside.length > 0 && (
        <div className="border-line flex flex-col gap-1 border-t pt-2">
          <p className="text-xs font-medium">{t("chat.otherServers")}</p>
          <ul aria-label={t("chat.otherServers")} className="flex flex-col gap-1">{outside.map(row)}</ul>
        </div>
      )}
      <Button className="text-muted-fg h-7 self-start border-0 bg-transparent px-1 text-xs shadow-none" onClick={() => openServices()}>
        {t("chat.openServices")}
      </Button>
      {action.isError && <p role="alert" className="text-failed text-xs">{action.error.message}</p>}
    </DetailGroup>
  );
}

/** A versão da tarefa: os serviços do projeto rodando na worktree dela. */
function TaskServers({ taskId }: { taskId: string }) {
  const { t } = useTranslation();
  const query = useTaskServices(taskId, true);
  const action = useTaskServiceAction(taskId);
  const pending = usePendingTaskServiceActions(taskId);
  if (!query.data?.length) return null;
  return (
    <div className="border-line flex flex-col gap-1 border-b pb-2">
      <p className="text-xs font-medium">{t("chat.taskServers")}</p>
      <p className="text-muted-fg text-xs">{t("chat.taskServersHint")}</p>
      <ul aria-label={t("chat.taskServerList")} className="flex flex-col gap-1">
        {query.data.map((service) => (
          <ServerRow
            key={service.id}
            service={service}
            mine={false}
            inWorktree
            busy={pending[service.id] !== undefined}
            onAction={(kind) => kind !== "prepare" && action.mutate({ id: service.id, action: kind })}
          />
        ))}
      </ul>
      {action.isError && <p role="alert" className="text-failed text-xs">{action.error.message}</p>}
    </div>
  );
}

function ServerRow({ service, from, mine, busy, onAction, inWorktree = false }: {
  service: Service;
  /** O projeto do serviço, quando não é o da conversa. */
  from?: string;
  mine: boolean;
  busy: boolean;
  onAction: (action: ServiceAction) => void;
  /** A execução é a da worktree da tarefa: o log dela não está na janela Serviços. */
  inWorktree?: boolean;
}) {
  const { t } = useTranslation();
  const controls = serviceControls(service.status);
  const name = service.name;
  const target = { kind: "service" as const, id: service.id, source: { service, busy, perform: onAction } };
  const url = hasProcess(service.status) && service.port != null ? portUrl(service.port) : null;
  return (
    <li className="flex min-w-0 items-center gap-1 text-sm">
      <PlainButton
        title={[...(inWorktree ? [] : [t("chat.openService", { name })]), t(`services.status.${service.status}`)].join(" · ")}
        onClick={() => (inWorktree ? url && void openExternal(url) : openServices(service.id))}
        className="focus-visible:outline-primary hover:bg-muted flex min-w-0 flex-1 flex-col items-start rounded-md px-1 py-0.5 text-start focus-visible:outline-2"
      >
        <span className="flex max-w-full min-w-0 items-center gap-2">
          <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", SERVICE_DOT[service.status])} />
          <span className="truncate font-medium">{name}</span>
          {from && <span className="text-muted-fg truncate text-xs">{from}</span>}
        </span>
        <span className={mine || inWorktree || service.status === "exited" ? "text-muted-fg max-w-full truncate ps-4 text-xs" : "sr-only"}>
          {[t(`services.status.${service.status}`), ...(mine ? [t("chat.startedHere")] : [])].join(" · ")}
        </span>
      </PlainButton>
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
