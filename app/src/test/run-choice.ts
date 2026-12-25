import { vi } from "vitest";
import { api, type AgentKind, type RunChoice, type RunDefaults, type SavedRunDefaults } from "@/api";

/** O que o daemon responderia sem nada no projeto nem no preset; o teste que precisa de outra camada passa `patch`. */
export function runChoice(patch: Partial<Omit<RunChoice, "chosen_by">> & { chosen_by?: Partial<RunChoice["chosen_by"]> } = {}): RunChoice {
  return {
    agent: "claude_code", agent_from: "cli", model: null, effort: null, account: null, ...patch,
    chosen_by: { model: "cli", effort: "cli", ...patch.chosen_by },
  };
}

/** Um daemon de mentira que guarda os padrões de execução em memória. */
export function mockRunDefaults() {
  let state: SavedRunDefaults = { saved: false, defaults: { agent: null, models: {}, account: null } };
  vi.spyOn(api, "runDefaults").mockImplementation(async () => state);
  vi.spyOn(api, "saveRunDefaults").mockImplementation(async (defaults: RunDefaults, onlyIfUnset = false) => {
    if (!onlyIfUnset || !state.saved) state = { saved: true, defaults };
    return state;
  });
  vi.spyOn(api, "runChoice").mockImplementation(async ({ agent }: { agent?: AgentKind | null }) => {
    const { defaults } = state;
    const kind = agent ?? defaults.agent ?? "claude_code";
    const model = defaults.models[kind] ?? null;
    const account = kind === "claude_code" ? defaults.account : null;
    return runChoice({
      agent: kind, agent_from: agent ? "request" : defaults.agent ? "defaults" : "cli", model, account,
      chosen_by: { model: model ? "defaults" : "cli", ...(account ? { account: "defaults" as const } : {}) },
    });
  });
}
