import type { Bot } from "@/api";

/** Bots que executam com o preset escolhido, na ordem do nome. */
export function botsUsingAgent(bots: readonly Bot[], presetId: string): Bot[] {
  return bots.filter((bot) => bot.preset_id === presetId).sort((a, b) => a.name.localeCompare(b.name));
}
