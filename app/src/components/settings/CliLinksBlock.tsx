import { Trans, useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronRightIcon, CircleAlertIcon, CircleCheckIcon, CircleMinusIcon, DownloadIcon, RefreshCwIcon } from "lucide-react";
import { AGENT_LABEL, api, type AgentKind, type CliLink } from "@/api";
import { ActionButton } from "@/components/ActionButton";
import { SettingLine, SettingsGroup } from "@/components/settings/SettingsGroup";
import { CLI_CHANGE_KEY, useCliLinks } from "@/lib/connections";
import { cx } from "@/lib/cx";
import { isRunning, useLatestJob, useStartJob } from "@/lib/jobs";
import { openExternal } from "@/lib/links";
import { useLastMutation } from "@/lib/mutation-state";
import { AV_DOCS_URL } from "@/lib/setup-wizard";

type Tone = "ok" | "warn" | "off";

function State({ label, text, tone, path }: { label: string; text: string; tone: Tone; path?: string }) {
  return (
    <p className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-xs">
      <span className="text-muted-fg w-12 shrink-0">{label}</span>
      <span className={TONE_CLASS[tone]}>{text}</span>
      {path && <code className="text-muted-fg min-w-0 font-mono break-all">{path}</code>}
    </p>
  );
}

const SKILL_TONE: Record<CliLink["skill"], Tone> = { current: "ok", outdated: "warn", foreign: "warn", missing: "off" };
export const TONE_CLASS: Record<Tone, string> = { ok: "text-completed", warn: "text-cancelled", off: "text-muted-fg" };

/** O nome da CLI, com a conta quando há mais de uma (o daemon só a manda nesse caso). */
export function useCliName() {
  const { t } = useTranslation();
  return (cli: CliLink) =>
    cli.account ? t("connections.cliAccount", { cli: AGENT_LABEL[cli.agent], account: cli.account }) : AGENT_LABEL[cli.agent];
}

export function useMcpState() {
  const { t } = useTranslation();
  return (cli: CliLink): [string, Tone] =>
    cli.linked
      ? cli.command_found ? [t("connections.linked"), "ok"] : [t("connections.commandMissing"), "warn"]
      : [t(cli.available ? "connections.notLinked" : "connections.cliMissing"), "off"];
}

/**
 * O servidor MCP e a skill do agent-vision em cada CLI: o que está instalado, onde, e instalar ou tirar. Mudar é ação
 * da CLI (`lib/actions/cli-links.ts`); daqui sai o rótulo com o nome dela e a recusa da última mudança.
 */
export function CliLinksBlock() {
  const { t } = useTranslation();
  const links = useCliLinks();
  const clis = links.data?.clis ?? [];
  const title = t("connections.clis");
  // A última mudança, de qualquer uma das três: em andamento, o bloco esmaece; recusada, o motivo fica embaixo.
  const last = useLastMutation(CLI_CHANGE_KEY);
  const busy = last?.status === "pending";
  const error = last?.status === "error" ? last.error as Error : null;
  const cliName = useCliName();
  const mcp = useMcpState();
  return (
    <section aria-labelledby="cli-links-title" className="border-line flex flex-col gap-2 rounded-lg border p-3">
      <div className="flex flex-col gap-0.5">
        <h4 id="cli-links-title" className="text-sm font-medium">{title}</h4>
        <p className="text-muted-fg text-xs">{t("connections.clisHint")}</p>
        {clis.some((cli) => cli.session_hooks != null) && (
          <p className="text-muted-fg text-xs">{t("connections.sessionHooksHint")}</p>
        )}
      </div>
      {links.isError && <p role="alert" className="text-failed text-sm">{links.error.message}</p>}
      {links.data && !links.data.av && <NoAv checking={links.isFetching} onRecheck={() => void links.refetch()} />}
      <ul aria-label={title} className="flex flex-col gap-3">
        {clis.map((cli) => {
          const name = cliName(cli);
          const [text, mcpTone] = mcp(cli);
          const target = { kind: "cli" as const, cli, av: !!links.data?.av };
          return (
            <li key={`${cli.agent}:${cli.account ?? ""}`} aria-label={name} className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
              <div className="flex min-w-0 flex-1 basis-72 flex-col gap-0.5">
                <span className="font-medium">{name}</span>
                <State label="MCP" text={text} tone={mcpTone} path={cli.command ?? undefined} />
                <State label={t("connections.skill")} text={t(`connections.skillState.${cli.skill}`)} tone={SKILL_TONE[cli.skill]}
                  path={cli.skill === "missing" ? undefined : cli.skill_path} />
                {cli.session_hooks != null && (
                  <State label={t("connections.sessionHooksLabel")} tone={cli.session_hooks ? "ok" : "off"}
                    text={t(cli.session_hooks ? "connections.sessionHooksOn" : "connections.sessionHooksOff")} />
                )}
              </div>
              <div className={cx("flex flex-wrap gap-2", busy && "opacity-70")}>
                <ActionButton id="cli.relink" target={target}>{t("connections.relink", { cli: name })}</ActionButton>
                <ActionButton id="cli.link" target={target}>{t(cli.linked ? "connections.unlink" : "connections.link", { cli: name })}</ActionButton>
                <ActionButton id="cli.skill" target={target}>
                  {t(cli.skill === "outdated" ? "connections.skillUpdate" : "connections.skillInstall", { cli: name })}
                </ActionButton>
                <ActionButton id="cli.hooks" target={target}>
                  {t(cli.session_hooks ? "connections.sessionHooksRemove" : "connections.sessionHooksEnable", { cli: name })}
                </ActionButton>
                <ActionButton id="cli.skillRemove" target={target}>{t("connections.skillRemove", { cli: name })}</ActionButton>
              </div>
            </li>
          );
        })}
      </ul>
      {error && <p role="alert" className="text-failed text-sm break-words">{error.message || t("connections.cliError")}</p>}
    </section>
  );
}

/** O estado e o caminho de uma ligação, embaixo do nome dela. */
function LinkState({ text, tone, path }: { text: string; tone: Tone; path?: string }) {
  return (
    <span className="flex min-w-0 flex-wrap gap-x-2">
      <span className={cx("inline-block first-letter:uppercase", TONE_CLASS[tone])}>{text}</span>
      {path && <code className="min-w-0 font-mono break-all">{path}</code>}
    </span>
  );
}

type Health = { state: "missing" | "unlinked" | "broken" | "skillOutdated" | "skillMissing" | "noEvents" | "ok"; attention: boolean; fix?: string };

/** Como está a ligação de uma CLI, pelo problema que vem primeiro, e a ação que o resolve. */
function linkHealth(cli: CliLink): Health {
  if (!cli.linked) return cli.available ? { state: "unlinked", attention: true, fix: "cli.link" } : { state: "missing", attention: false };
  if (!cli.command_found) return { state: "broken", attention: true, fix: "cli.relink" };
  if (cli.skill === "outdated") return { state: "skillOutdated", attention: true, fix: "cli.skill" };
  if (cli.skill === "missing") return { state: "skillMissing", attention: true, fix: "cli.skill" };
  // Os eventos são opcionais: oferece, sem alarmar.
  if (cli.session_hooks === false) return { state: "noEvents", attention: false, fix: "cli.hooks" };
  return { state: "ok", attention: false };
}

/** O aviso curto da lista de CLIs, quando a ligação de alguma conta precisa de atenção. */
export function useLinkWarning(agent: AgentKind): string | undefined {
  const { t } = useTranslation();
  const states = (useCliLinks().data?.clis ?? []).filter((cli) => cli.agent === agent).map(linkHealth).filter((health) => health.attention);
  if (states.length === 0) return undefined;
  return t(states.some(({ state }) => state === "unlinked") ? "settings.agents.warn.unlinked" : "settings.agents.warn.problem");
}

/**
 * A ligação de uma CLI com o agent-vision, no alto da página dela: uma linha por conta diz se está tudo certo ou o que
 * falta, com o botão que resolve; o MCP, a skill e os eventos, um a um, ficam nos detalhes.
 */
export function AgentLinks({ agent }: { agent: AgentKind }) {
  const { t } = useTranslation();
  const links = useCliLinks();
  const cliName = useCliName();
  const mcp = useMcpState();
  const last = useLastMutation(CLI_CHANGE_KEY);
  const clis = (links.data?.clis ?? []).filter((cli) => cli.agent === agent);
  const title = t("settings.agents.links");
  if (links.data && clis.length === 0) return null;
  const error = links.error ?? (last?.status === "error" ? last.error as Error : null);
  return (
    <SettingsGroup title={title} description={t("settings.agents.linksHint")}>
      {links.isPending && <p role="status" className="text-muted-fg px-3 py-3 text-xs">{t("settings.agents.linksLoading")}</p>}
      {links.data && !links.data.av && <div className="p-3"><NoAv checking={links.isFetching} onRecheck={() => void links.refetch()} /></div>}
      {clis.length > 0 && (
        <ul aria-label={title} className={cx("divide-input flex flex-col divide-y", last?.status === "pending" && "opacity-70")}>
          {clis.map((cli) => {
            const name = cliName(cli);
            const [text, tone] = mcp(cli);
            const { state, attention, fix } = linkHealth(cli);
            const Icon = attention ? CircleAlertIcon : state === "missing" ? CircleMinusIcon : CircleCheckIcon;
            const target = { kind: "cli" as const, cli, av: !!links.data?.av };
            // O que resolve o problema fica no resumo, e não se repete nos detalhes.
            const button = (id: string, short: string, label: string, summary = false) => (id === fix) === summary && (
              <ActionButton id={id} target={target} variant={summary && attention ? "solid" : undefined} aria-label={t(label, { cli: name })}>
                {t(`settings.agents.link.${short}`)}
              </ActionButton>
            );
            const actions = (summary: boolean) => ({
              mcp: <>
                {button("cli.relink", "relink", "connections.relink", summary)}
                {cli.linked ? button("cli.link", "unlink", "connections.unlink", summary) : button("cli.link", "link", "connections.link", summary)}
              </>,
              skill: cli.skill === "outdated"
                ? button("cli.skill", "update", "connections.skillUpdate", summary)
                : button("cli.skill", "install", "connections.skillInstall", summary),
              hooks: cli.session_hooks
                ? button("cli.hooks", "disable", "connections.sessionHooksRemove", summary)
                : button("cli.hooks", "enable", "connections.sessionHooksEnable", summary),
            });
            const fixes = actions(true);
            const rest = actions(false);
            return (
              <li key={cli.account ?? ""} aria-label={name}>
                <Collapsible>
                  <div className={cx("@container px-3 py-3", attention && "bg-cancelled/10")}>
                    <div className="flex flex-col gap-3 @md:flex-row @md:items-center @md:gap-6">
                      <div className="flex min-w-0 flex-1 items-start gap-3">
                        <Icon aria-hidden className={cx("mt-0.5 size-5 shrink-0", attention ? "text-cancelled" : state === "missing" ? "text-muted-fg" : "text-completed")} />
                        <div className="flex min-w-0 flex-col gap-0.5">
                          <p className="flex flex-wrap items-baseline gap-x-2 text-sm font-medium">
                            {t(`settings.agents.health.${state}`)}
                            {cli.account && <code className="text-muted-fg font-mono text-xs font-normal">{cli.account}</code>}
                          </p>
                          <p className="text-muted-fg text-[13px]">{t(`settings.agents.healthHint.${state}`)}</p>
                        </div>
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-2 ps-8 @md:ps-0">
                        {fixes.mcp}{fixes.skill}{fixes.hooks}
                        <CollapsibleTrigger aria-label={t("settings.agents.linkDetailsOf", { cli: name })} data-variant="ghost" className="group flex items-center gap-1 text-xs">
                          {t("settings.agents.linkDetails")}
                          <ChevronRightIcon aria-hidden className="size-4 group-aria-expanded:rotate-90" />
                        </CollapsibleTrigger>
                      </div>
                    </div>
                  </div>
                  <CollapsiblePanel>
                    <div className="border-line divide-line flex flex-col divide-y border-t ps-8">
                      <SettingLine label={t("settings.agents.mcp")} hint={<LinkState text={text} tone={tone} path={cli.command ?? undefined} />}>{rest.mcp}</SettingLine>
                      <SettingLine label={t("connections.skill")} hint={<>
                        <LinkState text={t(`connections.skillState.${cli.skill}`)} tone={SKILL_TONE[cli.skill]} path={cli.skill === "missing" ? undefined : cli.skill_path} />
                        {!cli.linked && cli.skill === "missing" && <p>{t("settings.agents.skillWithLink")}</p>}
                      </>}>
                        {rest.skill}
                        {button("cli.skillRemove", "remove", "connections.skillRemove")}
                      </SettingLine>
                      {cli.session_hooks != null && (
                        <SettingLine label={t("settings.agents.hooks")} hint={<>
                          <LinkState text={t(cli.session_hooks ? "connections.sessionHooksOn" : "connections.sessionHooksOff")} tone={cli.session_hooks ? "ok" : "off"} />
                          <p>{t(agent === "codex" ? "settings.agents.hooksHintCodex" : "settings.agents.hooksHint")}</p>
                        </>}>
                          {rest.hooks}
                        </SettingLine>
                      )}
                    </div>
                  </CollapsiblePanel>
                </Collapsible>
              </li>
            );
          })}
        </ul>
      )}
      {error && <p role="alert" className="text-failed px-3 py-2 text-xs break-words">{error.message || t("connections.cliError")}</p>}
    </SettingsGroup>
  );
}

const CODE = { code: <code className="bg-muted rounded-sm px-1 font-mono" /> };

/**
 * Sem o `av` não há o que registrar nas CLIs (`av mcp`). O app instalado já o traz; aqui cai quem o compilou à mão ou o apagou. Baixa o
 * da mesma versão do daemon, por um job, e a lista é relida quando ele termina (`lib/jobs.ts`).
 */
export function NoAv({ checking, onRecheck }: { checking: boolean; onRecheck: () => void }) {
  const { t } = useTranslation();
  const install = useStartJob(() => api.installAv());
  const job = useLatestJob("av.install", "");
  const running = install.isPending || (!!job && isRunning(job));
  const error = install.error?.message ?? (job?.status === "failed" ? job.error ?? t("connections.avFailed") : null);
  const percent = job && isRunning(job) ? job.progress?.step : undefined;
  return (
    <div role="alert" className="border-cancelled/40 bg-cancelled/10 flex flex-col gap-2 rounded-md border p-3 text-sm">
      <p className="flex items-start gap-2 font-medium">
        <CircleAlertIcon aria-hidden className="text-cancelled mt-0.5 size-4 shrink-0" />
        {t("connections.noAv")}
      </p>
      <p className="text-muted-fg text-xs"><Trans i18nKey="connections.noAvWhy" components={CODE} /></p>
      <div className="flex flex-wrap gap-2 text-xs">
        <Button data-variant="solid" onClick={() => install.mutate(undefined)} disabled={running}>
          <DownloadIcon aria-hidden className="size-3.5" />
          <span>{running ? t(percent == null ? "connections.avInstalling" : "connections.avProgress", { percent }) : t("connections.avInstall")}</span>
        </Button>
        <Button onClick={onRecheck} disabled={checking || running}>
          <RefreshCwIcon aria-hidden className={cx("size-3.5", checking && "animate-spin motion-reduce:animate-none")} />
          <span>{t(checking ? "connections.noAvChecking" : "connections.noAvRecheck")}</span>
        </Button>
        <Button data-variant="ghost" onClick={() => void openExternal(AV_DOCS_URL)}>{t("connections.avOther")}</Button>
      </div>
      {error && !running && <p className="text-failed text-xs break-words">{error}</p>}
    </div>
  );
}
