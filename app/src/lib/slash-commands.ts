// Comandos de barra no campo da conversa: a lista que a CLI informou no começo do último turno (`session_started`),
// filtrada pelo que se digita. O comando vai como texto da mensagem (`/compact`, `/code-review ...`): quem o traduz para a
// CLI é o daemon. Sem lista, o menu não aparece.
import type { UIMessage } from "@tanstack/ai";
import type { AgentKind, CommandDetail } from "@/api";
import { textMatcher } from "@/lib/text-search";

/** Os comandos do turno mais recente que trouxe a lista, com a descrição mais recente que a CLI deu deles. */
export function commandsOf(messages: ReadonlyArray<UIMessage>): CommandDetail[] {
  let names: string[] | undefined;
  let details: CommandDetail[] | undefined;
  for (let i = messages.length - 1; i >= 0 && !(names && details); i--) {
    const meta = messages[i]!.metadata as { commands?: string[]; commandDetails?: CommandDetail[] } | undefined;
    if (meta?.commands?.length) names ??= meta.commands;
    if (meta?.commandDetails?.length) details ??= meta.commandDetails;
  }
  const known = new Map(details?.map((detail) => [detail.name, detail]));
  return names?.map((name) => known.get(name) ?? { name, skill: false }) ?? [];
}

/** Um comando no menu. `own`: quem o atende é o agent-vision, e não a CLI (`lib/chat-commands.ts`). */
export type MenuCommand = CommandDetail & { own?: true };

export type CommandGroups = { recent: MenuCommand[]; own: MenuCommand[]; commands: MenuCommand[]; skills: MenuCommand[] };

/** O menu: sem busca, os usados há pouco vêm antes; com busca, só os que casam, cada um no seu grupo. */
export function groupCommands(
  all: readonly MenuCommand[], recent: readonly string[], query: string, describe?: (command: MenuCommand) => string,
): CommandGroups {
  const matches = rankCommands(all, query, describe);
  const used = query.trim().replace(/^\//, "") ? [] : recent.flatMap((name) => all.find((c) => c.name === name) ?? []);
  const rest = matches.filter((c) => !used.includes(c));
  return { recent: used, own: rest.filter((c) => c.own), commands: rest.filter((c) => !c.skill && !c.own), skills: rest.filter((c) => c.skill) };
}

const RECENT_KEY = "av.commands.recent";
const MAX_RECENT = 4;

function readRecent(): Record<string, unknown> {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "null");
    return saved && typeof saved === "object" && !Array.isArray(saved) ? { ...saved } : {};
  } catch {
    return {};
  }
}

/** Os últimos comandos escolhidos no menu com esta CLI, do mais novo ao mais antigo. */
export function recentCommands(agent: AgentKind): string[] {
  const list = readRecent()[agent];
  return Array.isArray(list) ? list.filter((name): name is string => typeof name === "string").slice(0, MAX_RECENT) : [];
}

export function rememberCommand(agent: AgentKind, name: string) {
  const list = [name, ...recentCommands(agent).filter((other) => other !== name)].slice(0, MAX_RECENT);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify({ ...readRecent(), [agent]: list }));
  } catch {
    // Sem armazenamento, o menu só perde os recentes.
  }
}

/** A mensagem é um comando (`/compact ...`), e não um caminho (`/home/...`). A CLI só o executa no começo do texto. Como o `split_command` do core. */
export const isCommand = (text: string): boolean => /^\/[\p{L}\p{N}_:.-]+(\s|$)/u.test(text.trimStart());

/** O campo vazio ganhou uma `/`: abre o menu, como o `@` abre o de arquivos. */
export const typedSlash = (before: string, after: string): boolean => before === "" && after === "/";

/** Os que casam com a busca: os que começam com ela e os que a contêm; sem nenhum, os que a têm na descrição. Na ordem da CLI. */
export function rankCommands(
  commands: readonly MenuCommand[], query: string, describe = (c: MenuCommand) => c.description ?? "",
): MenuCommand[] {
  const q = query.trim().replace(/^\//, "").toLowerCase();
  if (!q) return [...commands];
  const starts = commands.filter((c) => c.name.toLowerCase().startsWith(q));
  const contains = commands.filter((c) => !starts.includes(c) && c.name.toLowerCase().includes(q));
  // Só quando nenhum nome casa: o menu separa comandos de skills, e o Enter pegaria um comando que só cita o nome da skill.
  if (starts.length + contains.length > 0) return [...starts, ...contains];
  const matches = textMatcher(q);
  return commands.filter((c) => matches(describe(c)));
}

/** O texto com o comando no começo: troca a `/` digitada (ou o que já havia de comando) e mantém o resto. */
export function withCommand(text: string, command: string): string {
  const typed = text.trimStart();
  // Um caminho (`/home/ana/x explica`) não é comando: fica inteiro no pedido.
  const rest = isCommand(typed) || /^\/(\s|$)/.test(typed) ? typed.replace(/^\/\S*\s?/, "") : text;
  return `/${command} ${rest}`;
}
