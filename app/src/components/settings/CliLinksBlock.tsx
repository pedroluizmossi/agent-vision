import { Trans, useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { CircleAlertIcon, RefreshCwIcon } from "lucide-react";
import { AGENT_LABEL, type CliLink } from "@/api";
import { CopyButton } from "@/components/CopyButton";
import { type CliTarget, useCliLinks, useSetCliLink, useSetCliSessionHooks, useSetCliSkill } from "@/lib/connections";
import { cx } from "@/lib/cx";
import { defineControl } from "@/lib/control-actions";

const relinkAction = defineControl("cliLinksBlock.relink", "connections.relink");
const linkAction = defineControl("cliLinksBlock.link", "contextMenu.actions");
const skillAction = defineControl("cliLinksBlock.skill", "contextMenu.actions");
const hooksAction = defineControl("cliLinksBlock.hooks", "contextMenu.actions");
const skillRemoveAction = defineControl("cliLinksBlock.skillRemove", "connections.skillRemove");
const recheckAction = defineControl("cliLinksBlock.recheck", "contextMenu.actions");


type Tone = "ok" | "warn" | "off";

function State({ label, text, tone, path }: { label: string; text: string; tone: Tone; path?: string }) {
  const color = tone === "ok" ? "text-completed" : tone === "warn" ? "text-cancelled" : "text-muted-fg";
  return (
    <p className="flex min-w-0 flex-wrap items-baseline gap-x-2 text-xs">
      <span className="text-muted-fg w-12 shrink-0">{label}</span>
      <span className={color}>{text}</span>
      {path && <code className="text-muted-fg min-w-0 font-mono break-all">{path}</code>}
    </p>
  );
}

/** O servidor MCP e a skill do agent-vision em cada CLI: o que está instalado, onde, e instalar ou tirar. */
export function CliLinksBlock() {
  const { t } = useTranslation();
  const links = useCliLinks();
  const setLink = useSetCliLink();
  const setSkill = useSetCliSkill();
  const setHooks = useSetCliSessionHooks();
  const busy = setLink.isPending || setSkill.isPending || setHooks.isPending;
  const error = setLink.error ?? setSkill.error ?? setHooks.error;
  const target = (cli: CliLink): CliTarget => ({ agent: cli.agent, account: cli.account });
  const link = (cli: CliLink, on: boolean) => { setSkill.reset(); setHooks.reset(); setLink.mutate({ ...target(cli), on }); };
  const skill = (cli: CliLink, on: boolean) => { setLink.reset(); setHooks.reset(); setSkill.mutate({ ...target(cli), on }); };
  const hooks = (cli: CliLink, on: boolean) => { setLink.reset(); setSkill.reset(); setHooks.mutate({ ...target(cli), on }); };
  // A conta padrão do Claude Code (`~/.claude`) fica só com o nome da CLI.
  // O daemon só manda a conta quando há mais de uma.
  const cliName = (cli: CliLink) =>
    cli.account ? t("connections.cliAccount", { cli: AGENT_LABEL[cli.agent], account: cli.account }) : AGENT_LABEL[cli.agent];
  const mcp = (cli: CliLink): [string, Tone] =>
    cli.linked
      ? cli.command_found ? [t("connections.linked"), "ok"] : [t("connections.commandMissing"), "warn"]
      : [t(cli.available ? "connections.notLinked" : "connections.cliMissing"), "off"];
  const tone: Record<CliLink["skill"], Tone> = { current: "ok", outdated: "warn", foreign: "warn", missing: "off" };
  return (
    <section aria-labelledby="cli-links-title" className="border-line flex flex-col gap-2 rounded-lg border p-3">
      <div className="flex flex-col gap-0.5">
        <h4 id="cli-links-title" className="text-sm font-medium">{t("connections.clis")}</h4>
        <p className="text-muted-fg text-xs">{t("connections.clisHint")}</p>
        {links.data?.clis.some((cli) => cli.session_hooks != null) && (
          <p className="text-muted-fg text-xs">{t("connections.sessionHooksHint")}</p>
        )}
      </div>
      {links.isError && <p role="alert" className="text-failed text-sm">{links.error.message}</p>}
      {links.data && !links.data.av && <NoAv checking={links.isFetching} onRecheck={() => void links.refetch()} />}
      <ul aria-label={t("connections.clis")} className="flex flex-col gap-3">
        {(links.data?.clis ?? []).map((cli) => {
          const name = cliName(cli);
          const [text, mcpTone] = mcp(cli);
          // Ligada a um programa que sumiu: ligar de novo corrige o caminho.
          const relink = cli.linked && !cli.command_found;
          return (
            <li key={`${cli.agent}:${cli.account ?? ""}`} aria-label={name} className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
              <div className="flex min-w-0 flex-1 basis-72 flex-col gap-0.5">
                <span className="font-medium">{name}</span>
                <State label="MCP" text={text} tone={mcpTone} path={cli.command ?? undefined} />
                <State label={t("connections.skill")} text={t(`connections.skillState.${cli.skill}`)} tone={tone[cli.skill]}
                  path={cli.skill === "missing" ? undefined : cli.skill_path} />
                {cli.session_hooks != null && (
                  <State label={t("connections.sessionHooksLabel")} tone={cli.session_hooks ? "ok" : "off"}
                    text={t(cli.session_hooks ? "connections.sessionHooksOn" : "connections.sessionHooksOff")} />
                )}
              </div>
              <div className={cx("flex flex-wrap gap-2", busy && "opacity-70")}>
                {relink && (
                  <Button {...relinkAction.button(() => link(cli, true), { disabled: busy || !links.data?.av || !cli.available })}>
                    {t("connections.relink", { cli: name })}
                  </Button>
                )}
                <Button {...linkAction.button(() => link(cli, !cli.linked), { disabled: busy || (!cli.available && !cli.linked) || !links.data?.av })}>
                  {t(cli.linked ? "connections.unlink" : "connections.link", { cli: name })}
                </Button>
                {/* Ligar já instala a skill: o botão à parte é para a CLI que já estava ligada. */}
                {(cli.skill === "outdated" || (cli.skill === "missing" && cli.linked)) && (
                  <Button {...skillAction.button(() => skill(cli, true), { disabled: busy })}>
                    {t(cli.skill === "outdated" ? "connections.skillUpdate" : "connections.skillInstall", { cli: name })}
                  </Button>
                )}
                {cli.session_hooks != null && (
                  <Button
                    {...hooksAction.button(() => hooks(cli, !cli.session_hooks), { disabled: busy || (!cli.session_hooks && (!cli.available || !links.data?.av)) })}>
                    {t(cli.session_hooks ? "connections.sessionHooksRemove" : "connections.sessionHooksEnable", { cli: name })}
                  </Button>
                )}
                {cli.skill === "current" && (
                  <Button {...skillRemoveAction.button(() => skill(cli, false), { disabled: busy })}>{t("connections.skillRemove", { cli: name })}</Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {error && <p role="alert" className="text-failed text-sm break-words">{error.message || t("connections.cliError")}</p>}
    </section>
  );
}

const AV_INSTALL = "cargo install --path crates/cli";
const CODE = { code: <code className="bg-muted rounded-sm px-1 font-mono" /> };

/**
 * Sem a CLI `av` no PATH do daemon não há o que registrar nas CLIs (`av mcp`). Comum com o daemon embutido do
 * app, que não traz o binário: diz o que é, como instalar e onde ele precisa estar, e confere de novo.
 */
function NoAv({ checking, onRecheck }: { checking: boolean; onRecheck: () => void }) {
  const { t } = useTranslation();
  return (
    <div role="alert" className="border-cancelled/40 bg-cancelled/10 flex flex-col gap-2 rounded-md border p-3 text-sm">
      <p className="flex items-start gap-2 font-medium">
        <CircleAlertIcon aria-hidden className="text-cancelled mt-0.5 size-4 shrink-0" />
        {t("connections.noAv")}
      </p>
      <p className="text-muted-fg text-xs"><Trans i18nKey="connections.noAvWhy" components={CODE} /></p>
      <ol className="text-muted-fg flex list-decimal flex-col gap-1 ps-5 text-xs">
        <li>
          <span className="flex flex-wrap items-center gap-1">
            <Trans i18nKey="connections.noAvInstall" components={CODE} />
            <code className="bg-muted rounded-sm px-1.5 py-0.5 font-mono">{AV_INSTALL}</code>
            <CopyButton text={AV_INSTALL} label={t("connections.noAvCopy")} />
          </span>
        </li>
        <li><Trans i18nKey="connections.noAvPath" components={CODE} /></li>
        <li><Trans i18nKey="connections.noAvRestart" components={CODE} /></li>
      </ol>
      <Button {...recheckAction.button(onRecheck, { disabled: checking })} className="self-start text-xs">
        <RefreshCwIcon aria-hidden className={cx("size-3.5", checking && "animate-spin motion-reduce:animate-none")} />
        <span>{t(checking ? "connections.noAvChecking" : "connections.noAvRecheck")}</span>
      </Button>
    </div>
  );
}
