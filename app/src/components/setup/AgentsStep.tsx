import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@ui-sdk/react/button";
import { BookOpenIcon, CheckCircle2Icon, CircleAlertIcon, CircleDashedIcon, RefreshCwIcon } from "lucide-react";
import type { AccountLogin, AgentInfo, SetupTools } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { CopyButton } from "@/components/CopyButton";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { SettingRows } from "@/components/settings/SettingRow";
import { agentLoginQuery, agentsQuery, recheckAgentVersion, useAgentLogin, useAgentVersion, useAgents, useSetupTools } from "@/lib/daemon";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { LOGIN_COMMANDS } from "@/lib/remedies";
import { GIT_URL, GIT_WINGET_COMMAND, INSTALL_DOCS_URL, installOf } from "@/lib/setup-wizard";
import { openExternal } from "@/lib/links";
import { cx } from "@/lib/cx";
import { AgentFace } from "@/components/TaskFace";

/**
 * Passo 2: as CLIs que o daemon encontra, a versão, as contas do Claude Code e o login de cada uma, e o aviso se falta o Git. Com mais
 * de uma conta, o apelido de cada uma e a conta com que o Delegar começa, como em Configurações → CLIs → Claude Code.
 */
export function AgentsStep() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const agents = useAgents();
  const tools = useSetupTools();
  const claude = agents.data?.find((a) => a.kind === "claude_code");
  const [checking, setChecking] = useState(false);
  const recheck = async () => {
    setChecking(true);
    try {
      void tools.refetch();
      const list = await qc.fetchQuery({ ...agentsQuery, staleTime: 0 });
      await Promise.all(
        list.filter((a) => a.available).flatMap((a) => [
          recheckAgentVersion(qc, a.kind),
          qc.fetchQuery({ ...agentLoginQuery(a.kind), staleTime: 0 }),
        ]),
      );
    } catch {
      // Cada erro fica na consulta dele e aparece no cartão.
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-muted-fg text-sm">{t("setup.agents.hint")}</p>
        <Button onClick={() => void recheck()} disabled={checking}>
          <RefreshCwIcon aria-hidden className={cx("size-3.5", checking && "animate-spin motion-reduce:animate-none")} />
          <span>{t(checking ? "setup.agents.checking" : "setup.agents.recheck")}</span>
        </Button>
      </div>
      {agents.isError && <p role="alert" className="text-failed text-sm">{agents.error.message}</p>}
      <ul aria-label={t("setup.agents.list")} className="grid gap-3 lg:grid-cols-3">
        {(agents.data ?? []).map((agent) => <AgentCard key={agent.kind} agent={agent} tools={tools.data} />)}
      </ul>
      {tools.data && !tools.data.git.path && <NoGit tools={tools.data} />}
      {claude?.available && (claude.accounts?.length ?? 0) > 1 && <ClaudeAccounts />}
    </div>
  );
}

/** Um comando para copiar e rodar num terminal. */
function CommandLine({ command, label }: { command: string; label: string }) {
  return (
    <span className="flex items-center gap-1">
      <code className="bg-muted min-w-0 flex-1 truncate rounded-sm px-1.5 py-0.5 font-mono text-xs" title={command}>{command}</code>
      <CopyButton text={command} label={label} />
    </span>
  );
}

/** Sem o Git o app funciona, menos a clonagem (as worktrees não dependem dele); os agents é que costumam usá-lo. */
function NoGit({ tools }: { tools: SetupTools }) {
  const { t } = useTranslation();
  return (
    <section role="note" aria-labelledby="setup-no-git" className="border-cancelled/40 bg-cancelled/10 flex flex-col gap-2 rounded-lg border p-3 text-sm">
      <h4 id="setup-no-git" className="flex items-center gap-2 font-medium">
        <CircleAlertIcon aria-hidden className="text-cancelled size-4 shrink-0" />
        {t(tools.git.needs_restart ? "setup.agents.gitRestart" : "setup.agents.noGit")}
      </h4>
      <p className="text-muted-fg text-xs">{t(tools.git.needs_restart ? "setup.agents.restartHint" : "setup.agents.noGitHint")}</p>
      {!tools.git.needs_restart && (tools.winget.path
        ? <CommandLine command={GIT_WINGET_COMMAND} label={t("setup.agents.copyGit")} />
        : (
          <Button onClick={() => void openExternal(GIT_URL)} className="self-start text-xs">
            <BookOpenIcon aria-hidden className="size-3.5" />
            <span>{t("setup.agents.gitSite")}</span>
          </Button>
        ))}
    </section>
  );
}

function ClaudeAccounts() {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  return (
    <section aria-labelledby="setup-claude-accounts" className="border-line flex flex-col gap-3 rounded-lg border p-3">
      <div className="flex flex-col gap-0.5">
        <h4 id="setup-claude-accounts" className="text-sm font-medium">{t("setup.agents.claudeAccounts")}</h4>
        <p className="text-muted-fg text-xs">{t("setup.agents.claudeAccountsHint")}</p>
      </div>
      <SettingRows ids={["claudeAccount"]} settings={settings} update={update} />
      <ClaudeAccountsSettings compact />
    </section>
  );
}

function AgentCard({ agent, tools }: { agent: AgentInfo; tools?: SetupTools }) {
  const { t } = useTranslation();
  const version = useAgentVersion(agent.kind, agent.available);
  const login = useAgentLogin(agent.kind, agent.available);
  const install = installOf(agent.kind, tools);
  return (
    <li aria-label={agent.label} className="border-line flex min-w-0 flex-col gap-2 rounded-lg border p-3 text-sm">
      <div className="flex items-center justify-between gap-2">
        <span className="flex items-center gap-2"><AgentFace agent={agent.kind} size="md" /><AgentChip agent={agent.kind} /></span>
        <span className={cx("flex items-center gap-1 text-xs", agent.available ? "text-completed" : "text-muted-fg")}>
          {agent.available ? <CheckCircle2Icon aria-hidden className="size-3.5" /> : <CircleDashedIcon aria-hidden className="size-3.5" />}
          {t(agent.available ? "setup.agents.found" : "setup.agents.missing")}
        </span>
      </div>
      {agent.available ? (
        <>
          <code className="text-muted-fg min-w-0 truncate font-mono text-xs" title={agent.path ?? undefined}>{agent.path}</code>
          <span className="text-muted-fg text-xs">
            {version.isPending
              ? t("settings.system.versionChecking")
              : version.isError
                ? t("settings.system.versionError", { error: version.error.message })
                : t("settings.system.versionOf", { version: version.data.version })}
          </span>
          {(agent.accounts?.length ?? 0) > 0 && (
            <span className="text-muted-fg text-xs">
              {t("setup.agents.accountList", {
                count: agent.accounts!.length,
                list: agent.accounts!.map((a) => a.label ?? a.name).join(", "),
              })}
            </span>
          )}
          <LoginBlock agent={agent} login={login} />
        </>
      ) : (
        <div className="flex flex-col gap-2">
          {install.command && (
            <div className="flex flex-col gap-1">
              <span className="text-muted-fg text-xs">{t("setup.agents.install")}</span>
              <CommandLine command={install.command} label={t("setup.agents.copyInstall", { agent: agent.label })} />
            </div>
          )}
          {install.needsNode && <p className="text-muted-fg text-xs">{t("setup.agents.needsNode")}</p>}
          <p className="text-muted-fg text-xs">{t("setup.agents.binHint", { variable: `AV_${agent.kind === "claude_code" ? "CLAUDE" : agent.kind.toUpperCase()}_BIN` })}</p>
          <Button onClick={() => void openExternal(INSTALL_DOCS_URL)} className="self-start text-xs">
            <BookOpenIcon aria-hidden className="size-3.5" />
            <span>{t("setup.agents.docs")}</span>
          </Button>
        </div>
      )}
    </li>
  );
}

function LoginBlock({ agent, login }: { agent: AgentInfo; login: ReturnType<typeof useAgentLogin> }) {
  const { t } = useTranslation();
  const label = (name: string | null | undefined) => {
    if (!name) return null;
    return agent.accounts?.find((a) => a.name === name)?.label ?? name;
  };
  if (login.isPending) return <p role="status" className="av-shimmer text-muted-fg text-xs">{t("setup.agents.loginChecking")}</p>;
  if (login.isError) return <p className="text-failed text-xs break-words">{t("setup.agents.loginError", { error: login.error.message })}</p>;
  if (!login.data.supported) {
    return (
      <p className="text-muted-fg text-xs">
        {t("setup.agents.loginUnsupported", { agent: agent.label, command: LOGIN_COMMANDS[agent.kind] })}
      </p>
    );
  }
  const multiple = login.data.accounts.length > 1;
  return (
    <div className="flex flex-col gap-1">
      <ul aria-label={t("setup.agents.loginList", { agent: agent.label })} className="flex flex-col gap-1">
        {login.data.accounts.map((row) => (
          <LoginRow key={row.account ?? ""} row={row} account={multiple ? label(row.account) : null} command={LOGIN_COMMANDS[agent.kind]} />
        ))}
      </ul>
    </div>
  );
}

function LoginRow({ row, account, command }: { row: AccountLogin; account: string | null; command: string }) {
  const { t } = useTranslation();
  const text =
    row.state === "logged_in"
      ? t(`setup.agents.loggedIn.${row.method ?? "other"}`)
      : row.state === "logged_out"
        ? t("setup.agents.loggedOut", { command })
        : t("setup.agents.loginUnknown", { error: row.error ?? "" });
  return (
    <li className="flex min-w-0 items-start gap-1.5 text-xs">
      {row.state === "logged_in"
        ? <CheckCircle2Icon aria-hidden className="text-completed mt-px size-3.5 shrink-0" />
        : <CircleAlertIcon aria-hidden className={cx("mt-px size-3.5 shrink-0", row.state === "logged_out" ? "text-cancelled" : "text-muted-fg")} />}
      <span className="min-w-0 break-words">
        {account && <span className="font-medium">{account}: </span>}
        {text}
      </span>
    </li>
  );
}
