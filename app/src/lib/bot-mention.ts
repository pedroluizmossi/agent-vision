// O `@bot` da conversa (issue #57): a mensagem que começa com `@<nome do bot>` vira um pedido àquele bot, aberto como
// subtarefa da conversa (`POST /api/bots/{id}/run` com `parent_id`). A regra da execução (autonomia, limites, entrega)
// é do daemon; aqui só se reconhece a menção.

type Named = { id: string; name: string };

/** O bot citado no começo da mensagem e o pedido sem a menção. O nome mais longo ganha ("Revisor" e "Revisor PR"). */
export function botMention<T extends Named>(text: string, bots: readonly T[]): { bot: T; prompt: string } | null {
  const start = text.trimStart();
  if (!start.startsWith("@")) return null;
  const rest = start.slice(1);
  const lower = rest.toLowerCase();
  let found: T | null = null;
  for (const bot of bots) {
    const name = bot.name.toLowerCase();
    if (!name || !lower.startsWith(name)) continue;
    const next = rest.charAt(name.length);
    if (next !== "" && !/\s/.test(next)) continue;
    if (!found || name.length > found.name.length) found = bot;
  }
  return found ? { bot: found, prompt: rest.slice(found.name.length).trim() } : null;
}

/** Põe `@<bot> ` no começo da mensagem, tirando o `@` digitado em `mention` (se houver) e outra menção de bot. */
export function insertBotMention<T extends Named>(
  text: string,
  bot: T,
  bots: readonly T[],
  mention: number | null,
): { text: string; caret: number } {
  let body = mention != null && text[mention] === "@" ? text.slice(0, mention) + text.slice(mention + 1) : text;
  const current = botMention(body, bots);
  if (current) body = current.prompt;
  const head = `@${bot.name} `;
  const next = head + body.trimStart();
  return { text: next, caret: next.length };
}
