import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Field, FieldDescription, FieldLabel } from "@ui-sdk/react/field";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { CheckCircle2Icon, CircleAlertIcon, LayersIcon } from "lucide-react";
import { isAgentKind, type AgentKind, type AgentLogin, type Autonomy } from "@/api";
import { AgentChip } from "@/components/StatusBadge";
import { PresetsDialog } from "@/components/PresetsDialog";
import { useAgentLogins, useAgents, usePresets } from "@/lib/daemon";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { accountLogin, preferredAgent, useSetupState } from "@/lib/setup-wizard";
import { AgentFace } from "@/components/TaskFace";
import { EntityAvatar } from "@/components/EntityAvatar";
import { defineControl } from "@/lib/control-actions";

const presetsManageAction = defineControl("defaultsStep.presetsManage", "setup.defaults.presetsManage");


const AUTONOMIES: readonly Autonomy[] = ["read_only", "edit", "full"];
const CARD = "border-line flex items-start gap-2 rounded-md border p-2 text-sm has-[[data-checked]]:border-primary has-[[data-checked]]:ring-1 has-[[data-checked]]:ring-primary";

/**
 * Passo 4: os padrões do Delegar, gravados na hora nas preferências (as mesmas de Configurações → Tarefas),
 * com o login de cada agent (do cache do passo Agents) e os presets que o daemon já criou.
 */
export function DefaultsStep() {
  const { t } = useTranslation();
  const settings = useUserSettings();
  const update = useUpdateUserSettings();
  const state = useSetupState();
  const agents = useAgents().data ?? [];
  const available = agents.filter((a) => a.available);
  const { logins, settled: loginsSettled } = useAgentLogins(available.map((a) => a.kind));
  const account = settings.claudeAccount || null;
  const accountOf = (kind: AgentKind) => (kind === "claude_code" ? account : null);

  // Primeira passagem pelo passo: um agent sem CLI ou sem login dá lugar a um com login, uma vez, quando
  // todos os logins já responderam. Escolher à mão (ou já ter confirmado o passo) vale mais.
  const decided = useRef(state.confirmed.includes("defaults"));
  const settled = available.length > 0 && loginsSettled;
  useEffect(() => {
    if (decided.current || !settled) return;
    decided.current = true;
    const next = preferredAgent(agents, logins, settings.agent, account);
    if (next) update({ agent: next });
  }, [settled, agents, logins, settings.agent, account, update]);

  return (
    <div className="flex flex-col gap-6">
      <Field>
        <FieldLabel>{t("setup.defaults.agent")}</FieldLabel>
        <FieldDescription>{t("setup.defaults.agentHint")}</FieldDescription>
        {available.length === 0 ? (
          <p className="text-muted-fg text-sm">{t("setup.defaults.noAgent")}</p>
        ) : (
          <RadioGroup
            value={settings.agent}
            onValueChange={(v) => {
              decided.current = true;
              if (isAgentKind(v)) update({ agent: v });
            }}
            className="grid gap-2 sm:grid-cols-3"
          >
            {available.map((agent) => (
              <label key={agent.kind} className={CARD}>
                <Radio value={agent.kind} aria-label={agent.label} className="mt-0.5">
                  <RadioIndicator />
                </Radio>
                <span className="flex min-w-0 flex-col items-start gap-1">
                  <span className="flex items-center gap-1.5"><AgentFace agent={agent.kind} size="sm" /><AgentChip agent={agent.kind} /></span>
                  <LoginBadge login={logins[agent.kind]} account={accountOf(agent.kind)} />
                </span>
              </label>
            ))}
          </RadioGroup>
        )}
      </Field>

      <Field>
        <FieldLabel>{t("setup.defaults.autonomy")}</FieldLabel>
        <FieldDescription>{t("setup.defaults.autonomyHint")}</FieldDescription>
        <RadioGroup
          value={settings.autonomy}
          onValueChange={(v) => AUTONOMIES.includes(v as Autonomy) && update({ autonomy: v as Autonomy })}
          className="grid gap-2 sm:grid-cols-3"
        >
          {AUTONOMIES.map((level) => (
            <label key={level} className={CARD}>
              <Radio value={level} aria-label={t(`delegate.autonomy.${level}`)} className="mt-0.5">
                <RadioIndicator />
              </Radio>
              <span className="flex min-w-0 flex-col gap-0.5">
                <span className="font-medium">{t(`delegate.autonomy.${level}`)}</span>
                <span className={level === "full" ? "text-failed text-xs" : "text-muted-fg text-xs"}>
                  {t(`delegate.autonomyHint.${level}`)}
                </span>
              </span>
            </label>
          ))}
        </RadioGroup>
        {settings.agent === "omp" && settings.autonomy === "edit" && (
          <p className="text-cancelled text-xs">{t("setup.defaults.ompEdit")}</p>
        )}
      </Field>

      <Field>
        <div className="flex items-start justify-between gap-4">
          <div className="flex min-w-0 flex-col gap-1">
            <FieldLabel>{t("settings.delegateIsolated")}</FieldLabel>
            <FieldDescription>{t("settings.delegateIsolatedDescription")}</FieldDescription>
          </div>
          <Switch checked={settings.delegateIsolated} onCheckedChange={(on) => update({ delegateIsolated: on })}>
            <SwitchThumb />
          </Switch>
        </div>
      </Field>

      <Presets />
    </div>
  );
}

/** Com login ou sem login, conforme a CLI respondeu; sem resposta, sem comando (Oh My Pi) ou `unknown`, nada. */
function LoginBadge({ login, account }: { login: AgentLogin | undefined; account: string | null }) {
  const { t } = useTranslation();
  const state = accountLogin(login, account)?.state;
  if (state === "logged_in") {
    return (
      <span className="text-completed flex items-center gap-1 text-xs">
        <CheckCircle2Icon aria-hidden className="size-3.5" /> {t("setup.defaults.loggedIn")}
      </span>
    );
  }
  if (state === "logged_out") {
    return (
      <span className="text-cancelled flex items-center gap-1 text-xs">
        <CircleAlertIcon aria-hidden className="size-3.5" /> {t("setup.defaults.loggedOut")}
      </span>
    );
  }
  return null;
}

/** Os presets que o daemon criou na primeira subida (e os do usuário): nome, agent e para que servem. */
function Presets() {
  const { t } = useTranslation();
  const presets = usePresets();
  const settings = useUserSettings();
  // O editor de agents abre por cima do assistente, sem tirar a pessoa do passo.
  const [managing, setManaging] = useState(false);
  const list = presets.data ?? [];
  return (
    <section aria-labelledby="setup-presets" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 flex-col gap-0.5">
          <h4 id="setup-presets" className="text-sm font-medium">{t("setup.defaults.presets")}</h4>
          <p className="text-muted-fg text-xs">{t("setup.defaults.presetsHint")}</p>
        </div>
        <Button {...presetsManageAction.button(() => setManaging(true))} className="text-xs">
          <LayersIcon aria-hidden className="size-3.5" />
          <span>{t("setup.defaults.presetsManage")}</span>
        </Button>
      </div>
      {presets.isError ? (
        <p role="alert" className="text-failed text-sm">{presets.error.message}</p>
      ) : list.length === 0 ? (
        <p className="text-muted-fg text-sm">{t(presets.isPending ? "setup.defaults.presetsLoading" : "setup.defaults.presetsEmpty")}</p>
      ) : (
        <ul aria-label={t("setup.defaults.presets")} className="grid gap-2 sm:grid-cols-2">
          {list.map((preset) => (
            <li key={preset.id} aria-label={preset.name} className="border-line flex min-w-0 flex-col gap-1 rounded-md border p-2 text-sm">
              <span className="flex min-w-0 flex-wrap items-center gap-2">
                <EntityAvatar avatar={preset.avatar} name={preset.name} size="xs" />
                <span className="truncate font-medium">{preset.name}</span>
                <AgentChip agent={preset.agent} />
                {preset.builtin && <span className="text-muted-fg text-xs">{t("presets.builtin")}</span>}
              </span>
              {preset.description && <p className="text-muted-fg line-clamp-2 text-xs">{preset.description}</p>}
            </li>
          ))}
        </ul>
      )}
      <PresetsDialog open={managing} onOpenChange={setManaging} defaults={settings} />
    </section>
  );
}
