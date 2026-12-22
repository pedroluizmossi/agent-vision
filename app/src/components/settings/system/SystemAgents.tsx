import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { RefreshCwIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { api, type AgentInfo, type BinarySource, type ToolBinary, type ToolCheck } from "@/api";
import { CopyButton } from "@/components/CopyButton";
import { AgentChip } from "@/components/StatusBadge";
import { FieldMeta, HelpLink } from "@/components/settings/system/SystemRow";
import { keys } from "@/lib/daemon/cache";
import { recheckAgentVersion, useAgentVersion, useSystemTools } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { INSTALL_DOCS_URL } from "@/lib/setup-wizard";
import { fieldLabel, systemField } from "@/lib/system-fields";

type State = "ok" | "missing" | "problem" | "optional";

/** As CLIs dos agents: estado, origem, caminho pedido e achado e a versão, com "Verificar novamente". */
export function AgentsList({ agents, active }: { agents: readonly AgentInfo[]; active: boolean }) {
  const { t } = useTranslation();
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <h4 id={id} className="text-muted-fg text-xs font-medium">{t("settings.system.agents")}</h4>
      <ul aria-labelledby={id} className="border-line divide-line flex flex-col divide-y rounded-lg border text-sm">
        {agents.map((agent) => <AgentItem key={agent.kind} agent={agent} active={active} />)}
      </ul>
    </section>
  );
}

function AgentItem({ agent, active }: { agent: AgentInfo; active: boolean }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const version = useAgentVersion(agent.kind, active && agent.available);
  const [checking, setChecking] = useState(false);
  const field = systemField(`cli.${agent.kind}`);
  const recheck = async () => {
    setChecking(true);
    // A lista diz de novo se a CLI existe; a versão só para a que existe.
    await qc.refetchQueries({ queryKey: keys.agents });
    const fresh = qc.getQueryData<AgentInfo[]>(keys.agents)?.find((a) => a.kind === agent.kind);
    if (fresh?.available) await recheckAgentVersion(qc, agent.kind);
    setChecking(false);
  };
  const state: State = !agent.available ? "missing" : version.isError ? "problem" : "ok";
  const label = t("settings.system.recheckOne", { name: agent.label });
  return (
    <li data-system-field={`cli.${agent.kind}`} className="flex min-w-0 scroll-mt-4 items-start gap-3 px-3 py-2 data-highlight:bg-primary/10">
      <StateDot state={state} />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex items-center gap-2">
          <AgentChip agent={agent.kind} />
          <Button aria-label={label} title={label} onClick={() => void recheck()} disabled={checking}
            className="text-muted-fg ms-auto h-auto border-transparent bg-transparent p-0.5 shadow-none">
            <RefreshCwIcon aria-hidden className={cx("size-3.5", checking && "animate-spin")} />
          </Button>
        </span>
        <BinaryLines binary={agent.binary} requested={agent.requested} source={agent.source} env={agent.env_var} path={agent.path} />
        {agent.available ? (
          <span className="text-xs">
            {version.isPending || checking ? (
              <span className="text-muted-fg">{t("settings.system.versionChecking")}</span>
            ) : version.isError ? (
              <span className="text-failed break-words">{t("settings.system.versionError", { error: version.error.message })}</span>
            ) : (
              <span className="text-muted-fg">{t("settings.system.versionOf", { version: version.data.version })}</span>
            )}
          </span>
        ) : (
          <HelpLink href={INSTALL_DOCS_URL} label={t("settings.system.installHelp")}>
            <span className="text-xs">{t("settings.system.installHelp")}</span>
          </HelpLink>
        )}
        {field && <FieldMeta field={field} label={agent.label} />}
      </span>
    </li>
  );
}

/**
 * O caminho pedido (`AV_*_BIN` ou o nome padrão), a origem e o caminho achado. Sem nada achado, diz qual
 * caminho falhou em vez de "não encontrado no PATH" quando o pedido veio da variável.
 */
function BinaryLines({ binary, requested, source, env, path, optional }: {
  binary: string;
  requested?: string | null;
  source?: BinarySource | null;
  env?: string | null;
  path: string | null;
  optional?: boolean;
}) {
  const { t } = useTranslation();
  const asked = requested ?? binary;
  return (
    <>
      <span className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs">
        <span className="text-muted-fg">
          {source === "env" ? t("settings.system.requestedEnv", { env }) : source === "user_install"
            ? t("settings.system.requestedUserInstall")
            : t("settings.system.requestedPath")}
        </span>
        <code className="min-w-0 font-mono break-all">{asked}</code>
        <CopyButton text={asked} label={t("settings.system.copyValue", { label: asked })} className="-my-0.5" />
      </span>
      {path ? (
        <span className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-xs">
          <span className="text-muted-fg">{t("settings.system.resolved")}</span>
          <code className="min-w-0 font-mono break-all">{path}</code>
          <CopyButton text={path} label={t("settings.system.copyValue", { label: path })} className="-my-0.5" />
        </span>
      ) : (
        <span className={cx("text-xs break-words", optional ? "text-muted-fg" : "text-failed")}>
          {source === "env"
            ? t("settings.system.notFoundEnv", { path: asked, env })
            : t(optional ? "settings.system.notFoundOptional" : "settings.system.notFoundPath", { binary: asked, env })}
        </span>
      )}
    </>
  );
}

/**
 * `gh`, `az`, o editor e o ai-memory como o daemon os enxerga: instalados, origem, versão e login. O assistente
 * de configuração mostra só `gh` e `az` (`editor` falso), com o título dele.
 */
export function ToolsSection({ active, editor = true, title }: { active: boolean; editor?: boolean; title?: string }) {
  const { t } = useTranslation();
  const tools = useSystemTools(active);
  const checking = tools.isFetching;
  const headingId = useId();
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <h4 id={headingId} className={cx(title ? "text-sm font-medium" : "text-muted-fg text-xs font-medium")}>{title ?? t("settings.system.tools")}</h4>
        <Button
          onClick={() => void tools.refetch()} disabled={checking}
          className="text-muted-fg h-auto gap-1.5 border-transparent bg-transparent px-1.5 py-0.5 text-xs shadow-none"
        >
          <RefreshCwIcon aria-hidden className={cx("size-3", checking && "animate-spin")} />
          {t("settings.system.toolsRecheck")}
        </Button>
      </div>
      {tools.isPending ? (
        <p role="status" className="text-muted-fg text-sm">{t("settings.system.toolsChecking")}</p>
      ) : tools.isError ? (
        <p role="alert" className="text-failed text-sm">{t("settings.system.toolsError", { error: tools.error.message })}</p>
      ) : (
        <ul aria-labelledby={headingId} className="border-line divide-line flex flex-col divide-y rounded-lg border text-sm">
          {tools.data.integrations.map((tool) => <IntegrationItem key={tool.provider} tool={tool} />)}
          {editor && (
            <ToolItem field="tool.editor" state={tools.data.editor.path ? "ok" : "missing"}
              title={<>{t("settings.system.toolEditor")} <code className="text-muted-fg font-mono text-xs">{tools.data.editor.command}</code></>}>
              <BinaryLines binary={tools.data.editor.command} requested={tools.data.editor.requested} source={tools.data.editor.source}
                env="AV_EDITOR" path={tools.data.editor.path} />
            </ToolItem>
          )}
          {editor && tools.data.ai_memory && <AiMemoryItem key={tools.data.ai_memory.path} binary={tools.data.ai_memory} />}
        </ul>
      )}
    </section>
  );
}

function IntegrationItem({ tool }: { tool: ToolCheck }) {
  const { t } = useTranslation();
  const ok = !!tool.path && !tool.error && (tool.provider !== "azure_devops" || !!tool.extension);
  // Fora do PATH e sem variável: não instalada, o que só importa para quem usa a integração.
  const state: State = ok ? "ok" : !tool.path ? (tool.source === "env" ? "problem" : "missing") : "problem";
  return (
    <ToolItem field={`tool.${tool.provider}`} state={state}
      title={<>{t(tool.provider === "github" ? "settings.system.toolGithub" : "settings.system.toolAzure")}{" "}
        <code className="text-muted-fg font-mono text-xs">{tool.binary}</code></>}>
      <BinaryLines binary={tool.binary} requested={tool.requested} source={tool.source} env={tool.env_var} path={tool.path} />
      {tool.path && (
        <>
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
    </ToolItem>
  );
}

function AiMemoryItem({ binary }: { binary: ToolBinary }) {
  const { t } = useTranslation();
  const check = useMutation({ mutationFn: api.aiMemoryDiagnostic });
  const status = check.isError ? "unknown" : check.data?.state;
  const state: State = !binary.path ? (binary.source === "env" ? "problem" : "optional")
    : status && status !== "ready" ? "problem" : "ok";
  return (
    <ToolItem field="tool.ai_memory" state={state}
      title={<>ai-memory <span className="text-muted-fg text-xs">{t("settings.system.optional")}</span></>}>
      <BinaryLines binary="ai-memory" requested={binary.requested} source={binary.source} env={binary.env_var} path={binary.path}
        optional={binary.source !== "env"} />
      {binary.path && (
        <span className="flex flex-wrap items-center gap-2 text-xs">
          <Button onClick={() => check.mutate()} disabled={check.isPending} className="h-auto gap-1 px-2 py-1 text-xs">
            <RefreshCwIcon aria-hidden className={cx("size-3", check.isPending && "animate-spin")} />
            {t("settings.system.memoryCheck")}
          </Button>
          <span role="status" className={cx("break-all", state === "problem" && "text-failed")}>
            {check.isPending ? t("settings.system.memoryChecking") : status && [
              t(`settings.system.memory.${status}`), check.data?.server, check.data?.version && `v${check.data.version}`,
            ].filter(Boolean).join(" · ")}
          </span>
        </span>
      )}
    </ToolItem>
  );
}

function ToolItem({ field: id, state, title, children }: { field: string; state: State; title: ReactNode; children: ReactNode }) {
  const { t } = useTranslation();
  const field = systemField(id);
  return (
    <li data-system-field={id} className="flex min-w-0 scroll-mt-4 items-start gap-3 px-3 py-2 data-highlight:bg-primary/10">
      <StateDot state={state} />
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="font-medium">{title}</span>
        {children}
        {field && <FieldMeta field={field} label={fieldLabel(field, t)} />}
      </span>
    </li>
  );
}

function StateDot({ state }: { state: State }) {
  const { t } = useTranslation();
  const label = t(`settings.system.toolState.${state}`);
  return (
    <span role="img" aria-label={label} title={label} className="mt-1.5 flex">
      <span aria-hidden className={cx("size-2 rounded-pill", state === "ok" ? "bg-completed" : state === "optional" ? "bg-muted-fg" : "bg-failed")} />
    </span>
  );
}
