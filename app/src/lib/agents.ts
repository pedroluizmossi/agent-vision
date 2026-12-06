import type { Bot } from "@/api";

/** Em que papel um bot usa um agent (preset): o das execuções, o analista ou o editor da revisão de documentação. */
export type AgentRole = "runs" | "analyst" | "editor";

/** Os bots que usam o agent `presetId`, com os papéis de cada um, na ordem do nome. */
export function botsUsingAgent(bots: readonly Bot[], presetId: string): { bot: Bot; roles: AgentRole[] }[] {
  return bots
    .map((bot) => {
      const roles: AgentRole[] = [];
      if (bot.preset_id === presetId) roles.push("runs");
      if (bot.analyst_preset_id === presetId) roles.push("analyst");
      if (bot.editor_preset_id === presetId) roles.push("editor");
      return { bot, roles };
    })
    .filter(({ roles }) => roles.length > 0)
    .sort((a, b) => a.bot.name.localeCompare(b.bot.name));
}
