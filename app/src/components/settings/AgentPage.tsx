import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { Button } from "@ui-sdk/react/button";
import { ChevronRightIcon, CircleAlertIcon } from "lucide-react";
import { AGENT_LABEL, type AgentKind } from "@/api";
import { ClaudeAccountsSettings } from "@/components/ClaudeAccountsSettings";
import { AgentFace } from "@/components/TaskFace";
import { BlockedModelsLine } from "@/components/settings/BlockedModelsLine";
import { AgentLinks, useLinkWarning } from "@/components/settings/CliLinksBlock";
import { CodeModeLine } from "@/components/settings/CodeModeLine";
import { CompactionLine } from "@/components/settings/CompactionLine";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { ClaudeAccount, CliFace, DefaultModel } from "@/components/settings/custom";
import { AgentItem } from "@/components/settings/system/SystemAgents";
import { AgentRows } from "@/components/settings/system/SystemLimits";
import { SystemRowContext } from "@/components/settings/system/SystemRow";
import { useFieldHighlight } from "@/hooks/use-field-highlight";
import { cx } from "@/lib/cx";
import { useAgents, useAgentVersion, useSystem } from "@/lib/daemon";
import { systemTargetId } from "@/lib/system-fields";
import type { UserSettings } from "@/lib/user-settings";

export const AGENT_KINDS = Object.keys(AGENT_LABEL) as AgentKind[];

type Props = { settings: UserSettings; update: (patch: Partial<UserSettings>) => void };

/** `codex-cli 0.179.0` e `2.1.358 (Claude Code)` → só o número; sem um, o texto da CLI. */
const shortVersion = (text: string) => text.match(/\d+(\.\d+)+[\w.+-]*/)?.[0] ?? text;

/** A CLI do agent numa frase; `attention` quando ela falta ou não responde. */
function useInstallation(agent: AgentKind): { text: string; tone: string; attention: boolean } {
  const { t } = useTranslation();
  const info = useAgents().data?.find((item) => item.kind === agent);
  const version = useAgentVersion(agent, info?.available === true);
  if (!info) return { text: t("settings.system.versionChecking"), tone: "bg-muted-fg", attention: false };
  if (!info.available) return { text: t("settings.cliMissing"), tone: info.source === "env" ? "bg-failed" : "bg-muted-fg", attention: true };
  if (version.isError) return { text: t("settings.agents.noVersion"), tone: "bg-failed", attention: true };
  const text = version.data ? t("settings.system.versionOf", { version: shortVersion(version.data.version) }) : t("settings.system.versionChecking");
  return { text, tone: "bg-completed", attention: false };
}

function Installation({ agent }: { agent: AgentKind }) {
  const { text, tone } = useInstallation(agent);
  return (
    <span className="flex min-w-0 items-center gap-2">
      <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", tone)} />
      <span className="truncate">{text}</span>
    </span>
  );
}

/** O aviso da ligação, ao lado da versão, na lista. */
function LinkWarning({ agent }: { agent: AgentKind }) {
  const warning = useLinkWarning(agent);
  if (!warning) return null;
  return (
    <span className="text-cancelled flex items-center gap-1">
      <CircleAlertIcon aria-hidden className="size-3.5 shrink-0" />
      {warning}
    </span>
  );
}

/** As CLIs, no alto da seção Agents: cada uma leva à página dela, e "Definir padrão" troca a padrão. */
export function AgentsOverview({ settings, update, onOpen }: Props & { onOpen: (agent: AgentKind) => void }) {
  const { t } = useTranslation();
  const rows = useRef<Partial<Record<AgentKind, HTMLButtonElement | null>>>({});
  return (
    <section aria-labelledby="settings-agents" data-setting="agent" className="flex flex-col gap-2 rounded-lg data-highlight:bg-primary/10">
      <div className="flex flex-col gap-0.5">
        <h3 id="settings-agents" className="text-sm font-medium">{t("settings.agents.clis")}</h3>
        <p className="text-muted-fg text-[13px]">{t("settings.agents.clisHint")}</p>
      </div>
      <ul aria-labelledby="settings-agents" className="border-line divide-line flex flex-col divide-y rounded-lg border">
        {AGENT_KINDS.map((agent) => (
          <li key={agent} className="hover:bg-muted relative flex min-w-0 items-center gap-3 rounded-lg px-3 py-2.5 text-sm">
            {/* Cobre a linha inteira; "Definir padrão" fica por cima. */}
            <button type="button" ref={(node) => { rows.current[agent] = node; }} onClick={() => onOpen(agent)}
              className="after:focus-visible:outline-primary flex min-w-0 flex-1 items-center gap-3 text-start outline-none after:absolute after:inset-0 after:rounded-lg after:focus-visible:outline-2">
              <AgentFace agent={agent} size="md" />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="font-medium">{AGENT_LABEL[agent]}</span>
                <span className="text-muted-fg flex min-w-0 flex-wrap gap-x-3 text-xs"><Installation agent={agent} /><LinkWarning agent={agent} /></span>
              </span>
            </button>
            {settings.agent === agent ? <DefaultBadge /> : (
              <Button aria-label={t("settings.agents.makeDefaultOf", { agent: AGENT_LABEL[agent] })} className="relative z-10 h-7 shrink-0 px-2 text-xs"
                onClick={() => {
                  update({ agent });
                  // O botão some da linha: o foco fica nela.
                  rows.current[agent]?.focus();
                }}>
                {t("settings.agents.makeDefault")}
              </Button>
            )}
            <ChevronRightIcon aria-hidden className="text-muted-fg size-4 shrink-0" />
          </li>
        ))}
      </ul>
    </section>
  );
}

export function DefaultBadge() {
  const { t } = useTranslation();
  return <span className="border-line text-muted-fg shrink-0 rounded-pill border px-2 text-xs leading-5">{t("settings.defaultAgent")}</span>;
}

/**
 * Tudo que é de uma CLI só, num lugar. A ligação com o agent-vision vem primeiro, porque é o que pode estar faltando;
 * a CLI que não responde sobe acima dela. Depois, preferências, contas e instalação.
 * Tudo em grupos de linhas iguais (`SettingsGroup`). Só entra o que aquele agent tem. A instalação fica recolhida e abre sozinha quando a CLI falta ou não responde,
 * ou quando a busca pede uma linha dela (`target`, `system:<id>`).
 */
export function AgentPage({ agent, settings, update, target }: Props & { agent: AgentKind; target?: string }) {
  const { t } = useTranslation();
  const claude = agent === "claude_code";
  const { attention } = useInstallation(agent);
  // Uma vez no alto, a instalação fica ali: descer assim que a CLI responde tiraria da vista o que a pessoa acabou de usar.
  const [broken, setBroken] = useState<AgentKind | undefined>(() => (attention ? agent : undefined));
  useEffect(() => {
    if (attention) setBroken(agent);
  }, [attention, agent]);
  const installation = <InstallationBlock key="installation" agent={agent} target={systemTargetId(target)} />;
  return (
    <div className="flex flex-col gap-6">
      {broken === agent && installation}
      <AgentLinks key="links" agent={agent} />
      <SettingsGroup title={t("settings.agents.preferences")}>
        <SettingLine id="defaultModels" label={t("settings.agents.model")} hint={t("settings.agents.modelHint")} help={t("settings.agents.modelHelp")}>
          <div className="w-64 max-w-full"><DefaultModel agent={agent} settings={settings} update={update} label={t("settings.agents.model")} /></div>
        </SettingLine>
        <BlockedModelsLine agent={agent} />
        <CompactionLine agent={agent} />
        {claude && <CodeModeLine />}
        {settings.agentFaces && (
          <SettingLine inline id="cliFaces" label={t("settings.agents.face")} hint={t("settings.agents.faceHint")} help={t("settings.agents.faceHelp")}>
            <CliFace agent={agent} settings={settings} update={update} />
          </SettingLine>
        )}
      </SettingsGroup>
      {claude && (
        <ClaudeAccountsSettings>
          <ClaudeAccount settings={settings} update={update} label={t("settings.claudeAccount")} description={t("settings.claudeAccountDescription")} />
        </ClaudeAccountsSettings>
      )}
      {broken !== agent && installation}
    </div>
  );
}

function InstallationBlock({ agent, target }: { agent: AgentKind; target?: string }) {
  const { t } = useTranslation();
  const root = useRef<HTMLElement>(null);
  const info = useAgents().data?.find((item) => item.kind === agent);
  const system = useSystem(true).data;
  const { attention } = useInstallation(agent);
  // Abre quando há o que resolver ou o que mostrar, uma vez só: abrir monta a linha da CLI, que consulta a versão de
  // novo, e seguir `attention` fecharia o bloco enquanto a resposta não chega.
  const [open, setOpen] = useState(() => !!target || attention);
  useEffect(() => {
    if (attention) setOpen(true);
  }, [attention]);
  const [focus, setFocus] = useState(target);
  useFieldHighlight(root, focus, () => setFocus(undefined));
  return (
    <section ref={root} aria-labelledby="settings-agent-installation" className="flex flex-col gap-2">
      <h3 id="settings-agent-installation" className="text-sm font-medium">{t("settings.agents.installation")}</h3>
      <Collapsible open={open} onOpenChange={setOpen} className="border-line rounded-lg border">
        <CollapsibleTrigger className="group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2.5 text-start text-sm font-normal shadow-none">
          <Installation agent={agent} />
          <ChevronRightIcon aria-hidden className="text-muted-fg ms-auto size-4 shrink-0 group-aria-expanded:rotate-90" />
        </CollapsibleTrigger>
        <CollapsiblePanel>
          <SystemRowContext.Provider value={{ envSet: system?.env_set }}>
            <div className="border-line divide-line flex flex-col divide-y border-t">
              {info && <AgentItem agent={info} />}
              {system && <AgentRows agent={agent} info={system} />}
            </div>
          </SystemRowContext.Provider>
        </CollapsiblePanel>
      </Collapsible>
    </section>
  );
}
