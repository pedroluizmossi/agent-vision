// Comandos de barra no campo da conversa: a lista que a CLI informou no começo do último turno (`session_started`),
// filtrada pelo que se digita. O comando vai como texto da mensagem (`/compact`, `/code-review ...`): quem o executa é
// a CLI. Só o Claude Code informa a lista; nos outros agents o menu não aparece.
import type { UIMessage } from "@tanstack/ai";

/** Os comandos do turno mais recente que trouxe a lista. */
export function commandsOf(messages: ReadonlyArray<UIMessage>): string[] {
  for (let i = messages.length - 1; i >= 0; i--) {
    const commands = (messages[i]!.metadata as { commands?: string[] } | undefined)?.commands;
    if (commands?.length) return commands;
  }
  return [];
}

/** A mensagem é um comando (`/compact ...`), e não um caminho (`/home/...`). A CLI só o executa no começo do texto. */
export const isCommand = (text: string): boolean => /^\/[\w:.-]+(\s|$)/.test(text.trimStart());

/** O campo vazio ganhou uma `/`: abre o menu, como o `@` abre o de arquivos. */
export const typedSlash = (before: string, after: string): boolean => before === "" && after === "/";

/** Os que casam com a busca: primeiro os que começam com ela, depois os que a contêm; na ordem da CLI. */
export function rankCommands(commands: readonly string[], query: string, limit = 50): string[] {
  const q = query.trim().replace(/^\//, "").toLowerCase();
  if (!q) return commands.slice(0, limit);
  const starts = commands.filter((c) => c.toLowerCase().startsWith(q));
  const contains = commands.filter((c) => !c.toLowerCase().startsWith(q) && c.toLowerCase().includes(q));
  return [...starts, ...contains].slice(0, limit);
}

/** O texto com o comando no começo: troca a `/` digitada (ou o que já havia de comando) e mantém o resto. */
export function withCommand(text: string, command: string): string {
  const rest = /^\/\S*\s?/.test(text) ? text.replace(/^\/\S*\s?/, "") : text;
  return `/${command} ${rest}`;
}
