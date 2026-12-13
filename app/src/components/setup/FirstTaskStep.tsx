import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@ui-sdk/react/select";
import { CircleAlertIcon, PencilIcon, SendIcon } from "lucide-react";
import { AGENT_LABEL, type Project } from "@/api";
import { CopyButton } from "@/components/CopyButton";
import { useAgentLogin, useAgents, useClaudeAccounts, usePresets } from "@/lib/daemon";
import { useUserSettings } from "@/lib/settings-context";
import { STARTER_PROMPTS, loggedOut, loginCommand, type SetupStep } from "@/lib/setup-wizard";
import { defineControl } from "@/lib/control-actions";

const useAction = defineControl("firstTaskStep.use", "setup.task.use");
const ownAction = defineControl("firstTaskStep.own", "setup.task.own");
const toAgentsAction = defineControl("firstTaskStep.toAgents", "setup.task.toAgents");


/**
 * Passo 6: pedidos prontos só leitura que abrem o Delegar já preenchido com o projeto do passo Projeto, ou o
 * Delegar com o pedido em branco. A tarefa vai com o agent padrão ou com um preset. Delegar conclui o
 * assistente (quem chama decide isso em `onDelegate`).
 */
export function FirstTaskStep({ project, onDelegate, onStep }: {
  project: Project | undefined;
  onDelegate: (prompt: string, readOnly: boolean, role: string) => void;
  onStep: (step: SetupStep) => void;
}) {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const presets = usePresets().data ?? [];
  const [presetId, setPresetId] = useState("");
  const preset = presets.find((p) => p.id === presetId);
  const agent = preset?.agent ?? settings.agent;
  const available = useAgents().data?.some((a) => a.kind === agent && a.available) ?? false;
  if (!project) return <p className="text-muted-fg text-sm">{t("setup.task.noProject")}</p>;
  const role = preset?.name ?? "";
  const options: [string, string][] = [
    ["", t("setup.task.withAgent", { agent: AGENT_LABEL[settings.agent] })],
    ...presets.map((p): [string, string] => [p.id, t("setup.task.withPreset", { name: p.name, agent: AGENT_LABEL[p.agent] })]),
  ];
  return (
    <div className="flex flex-col gap-4">
      {presets.length > 0 && (
        <Field className="flex flex-col gap-1">
          <FieldLabel>{t("setup.task.who")}</FieldLabel>
          <Select value={presetId} onValueChange={(v) => typeof v === "string" && setPresetId(v)}
            items={options.map(([value, label]) => ({ value, label }))}>
            <SelectTrigger className="w-full justify-between sm:w-80"><SelectValue /></SelectTrigger>
            <SelectContent>
              {options.map(([value, label]) => <SelectItem key={value || "agent"} value={value}>{label}</SelectItem>)}
            </SelectContent>
          </Select>
          <FieldDescription>{t(preset ? "setup.task.presetHint" : "setup.task.whoHint")}</FieldDescription>
        </Field>
      )}
      <p className="text-muted-fg text-sm">
        {preset
          ? t("setup.task.contextPreset", { project: project.name, preset: preset.name, agent: AGENT_LABEL[agent] })
          : t("setup.task.context", { project: project.name, agent: AGENT_LABEL[agent] })}
      </p>
      {available && <LoginWarning agent={agent} account={agent === "claude_code" ? settings.claudeAccount || null : null} onStep={onStep} />}
      <ul aria-label={t("setup.task.prompts")} className="grid gap-3 lg:grid-cols-3">
        {STARTER_PROMPTS.map((key) => {
          const prompt = t(`setup.task.prompt.${key}`);
          return (
            <li key={key} className="border-line flex flex-col gap-3 rounded-lg border p-3 text-sm">
              <span className="font-medium">{t(`setup.task.title.${key}`)}</span>
              <p className="text-muted-fg flex-1 text-xs">{prompt}</p>
              <Button {...useAction.button(() => onDelegate(prompt, true, role))} aria-label={t("setup.task.use", { title: t(`setup.task.title.${key}`) })}
                className="self-start text-xs">
                <SendIcon aria-hidden className="size-3.5" />
                <span>{t("setup.task.delegate")}</span>
              </Button>
            </li>
          );
        })}
      </ul>
      <p className="text-muted-fg text-xs">{t("setup.task.readOnly")}</p>
      <Button {...ownAction.button(() => onDelegate("", false, role))} className="self-start">
        <PencilIcon aria-hidden className="size-3.5" />
        <span>{t("setup.task.own")}</span>
      </Button>
    </div>
  );
}

/**
 * A CLI disse que não há login na conta que a tarefa vai usar: o aviso vem antes de delegar, com o comando e
 * o atalho para o passo Agents. Login não conferido, `unknown` ou sem comando de status (Oh My Pi): nada.
 */
function LoginWarning({ agent, account, onStep }: {
  agent: keyof typeof AGENT_LABEL;
  account: string | null;
  onStep: (step: SetupStep) => void;
}) {
  const { t } = useTranslation();
  const login = useAgentLogin(agent, true);
  const missing = loggedOut(login.data, account);
  const path = useClaudeAccounts(missing && account !== null).data?.accounts.find((a) => a.name === account)?.path;
  if (!missing) return null;
  const command = loginCommand(agent, path);
  return (
    <div role="note" aria-label={t("setup.task.loginTitle")} className="border-cancelled/40 bg-cancelled/10 flex flex-col gap-2 rounded-lg border p-3 text-sm">
      <p className="flex items-start gap-2">
        <CircleAlertIcon aria-hidden className="text-cancelled mt-0.5 size-4 shrink-0" />
        <span>{account ? t("setup.task.loginAccount", { agent: AGENT_LABEL[agent], account }) : t("setup.task.login", { agent: AGENT_LABEL[agent] })}</span>
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <code className="bg-muted min-w-0 truncate rounded-sm px-1.5 py-0.5 font-mono text-xs" title={command}>{command}</code>
        <CopyButton text={command} label={t("setup.task.copyLogin", { agent: AGENT_LABEL[agent] })} />
        <Button {...toAgentsAction.button(() => onStep("agents"))} className="text-xs">{t("setup.task.toAgents")}</Button>
      </div>
    </div>
  );
}
