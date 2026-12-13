import { LinkIcon, PlugIcon, RefreshCwIcon, SparklesIcon, Trash2Icon } from "lucide-react";
import type { CliLink } from "@/api";
import type { ActionContext } from "@/lib/actions";
import { resourceAction, targetReader } from "./resource";

/**
 * Ligar uma CLI ao agent-vision (`av mcp`), instalar ou tirar a skill embutida e ligar os eventos de sessão,
 * declarados uma vez: o bloco das CLIs aparece em Conexões, no Sistema e no assistente de configuração. O alvo
 * leva a CLI e se o daemon achou a `av` (`av`), sem a qual não há o que registrar. Quem executa é o
 * `CliLinkActionHost`; uma mudança de cada vez, e a recusa aparece no bloco, lida do cache de mutações.
 */
export type CliLinkTarget = { kind: "cli"; cli: CliLink; av: boolean };

export const cliLinkOf = targetReader<CliLinkTarget>("cli", "cli");
const cli = resourceAction("cli", cliLinkOf);
const allowed = (rule: (target: CliLinkTarget) => boolean) => (ctx: Pick<ActionContext, "payload">) => {
  const target = cliLinkOf(ctx);
  return !!target && rule(target);
};

export const CLI_LINK_ACTIONS = [
  // Ligada a um programa que sumiu: ligar de novo corrige o caminho.
  cli("cli.relink", "connections.menu.relink", RefreshCwIcon, [0, 0], {
    rule: ({ cli }) => cli.linked && !cli.command_found,
    enabled: allowed(({ cli, av }) => av && cli.available),
  }),
  cli("cli.link", "connections.menu.link", PlugIcon, [0, 1], {
    titleFor: (ctx) => cliLinkOf(ctx)?.cli.linked ? "connections.menu.unlink" : "connections.menu.link",
    enabled: allowed(({ cli, av }) => av && (cli.available || cli.linked)),
  }),
  // Ligar já instala a skill: esta é para a CLI que já estava ligada, ou com a skill antiga.
  cli("cli.skill", "connections.menu.skillInstall", SparklesIcon, [1, 0], {
    rule: ({ cli }) => cli.skill === "outdated" || (cli.skill === "missing" && cli.linked),
    titleFor: (ctx) => cliLinkOf(ctx)?.cli.skill === "outdated" ? "connections.menu.skillUpdate" : "connections.menu.skillInstall",
  }),
  cli("cli.hooks", "connections.menu.hooksEnable", LinkIcon, [1, 1], {
    rule: ({ cli }) => cli.session_hooks != null,
    titleFor: (ctx) => cliLinkOf(ctx)?.cli.session_hooks ? "connections.menu.hooksRemove" : "connections.menu.hooksEnable",
    // Desligar vale sempre; ligar precisa da CLI e da `av`.
    enabled: allowed(({ cli, av }) => !!cli.session_hooks || (cli.available && av)),
  }),
  cli("cli.skillRemove", "connections.menu.skillRemove", Trash2Icon, [2, 0], { rule: ({ cli }) => cli.skill === "current" }),
];
