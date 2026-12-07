// O rosto de quem trabalha numa tarefa. A tarefa já diz quem é: o bot que a abriu (`meta` `bot.id`), o preset de onde
// saiu (`preset_id`) e a CLI (`agent`). O rosto é o do primeiro que existir; a CLI sempre tem um, o padrão daqui ou o
// escolhido em Configurações → Aparência. Identidade, não enfeite: a cor do estado continua sendo a do estado.
import type { AgentKind, Avatar, Task } from "@/api";
import { AGENT_LABEL } from "@/api";

/** Rosto padrão de cada CLI: uma arte do app num tom perto do da marca. Nunca o logo do fornecedor. */
export const CLI_FACE: Readonly<Record<AgentKind, Avatar>> = {
  claude_code: { kind: "art", id: "fox" },
  codex: { kind: "art", id: "robot" },
  omp: { kind: "art", id: "octopus" },
};

type Named = { id: string; name: string; avatar?: Avatar | null };

export interface Face {
  /** De onde veio o rosto: com `bot` ou `preset`, quem mostra põe a marca da CLI junto. */
  kind: "bot" | "preset" | "cli";
  avatar: Avatar | null;
  name: string;
}

/** O rosto da CLI: o escolhido, senão o padrão. */
export function cliFace(agent: AgentKind, chosen?: Partial<Record<AgentKind, Avatar>>): Face {
  return { kind: "cli", avatar: chosen?.[agent] ?? CLI_FACE[agent], name: AGENT_LABEL[agent] };
}

/**
 * O rosto da tarefa: o do bot que a abriu, senão o do preset, senão o da CLI. Bot apagado ainda vale pelo nome
 * gravado na tarefa (a arte padrão do nome); preset apagado cai para a CLI.
 */
export function taskFace(
  task: Pick<Task, "agent" | "preset_id" | "meta">,
  presets: readonly Named[] | undefined,
  bots: readonly Named[] | undefined,
  chosen?: Partial<Record<AgentKind, Avatar>>,
): Face {
  const botId = task.meta?.["bot.id"];
  if (botId) {
    const bot = bots?.find((b) => b.id === botId);
    const name = bot?.name ?? task.meta?.["bot.name"];
    if (name) return { kind: "bot", avatar: bot?.avatar ?? null, name };
  }
  const preset = task.preset_id ? presets?.find((p) => p.id === task.preset_id) : undefined;
  if (preset) return { kind: "preset", avatar: preset.avatar ?? null, name: preset.name };
  return cliFace(task.agent, chosen);
}
