import { useTranslation } from "react-i18next";
import { Button } from "@ui-sdk/react/button";
import { AGENT_LABEL, type CliLink } from "@/api";
import { type CliTarget, useCliLinks, useSetCliLink, useSetCliSessionHooks, useSetCliSkill } from "@/lib/connections";
import { cx } from "@/lib/cx";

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
      {links.data && !links.data.av && <p role="alert" className="text-failed text-sm">{t("connections.noAv")}</p>}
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
                  <Button disabled={busy || !links.data?.av || !cli.available} onClick={() => link(cli, true)}>
                    {t("connections.relink", { cli: name })}
                  </Button>
                )}
                <Button disabled={busy || (!cli.available && !cli.linked) || !links.data?.av} onClick={() => link(cli, !cli.linked)}>
                  {t(cli.linked ? "connections.unlink" : "connections.link", { cli: name })}
                </Button>
                {/* Ligar já instala a skill: o botão à parte é para a CLI que já estava ligada. */}
                {(cli.skill === "outdated" || (cli.skill === "missing" && cli.linked)) && (
                  <Button disabled={busy} onClick={() => skill(cli, true)}>
                    {t(cli.skill === "outdated" ? "connections.skillUpdate" : "connections.skillInstall", { cli: name })}
                  </Button>
                )}
                {cli.session_hooks != null && (
                  <Button disabled={busy || (!cli.session_hooks && (!cli.available || !links.data?.av))}
                    onClick={() => hooks(cli, !cli.session_hooks)}>
                    {t(cli.session_hooks ? "connections.sessionHooksRemove" : "connections.sessionHooksEnable", { cli: name })}
                  </Button>
                )}
                {cli.skill === "current" && (
                  <Button disabled={busy} onClick={() => skill(cli, false)}>{t("connections.skillRemove", { cli: name })}</Button>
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
