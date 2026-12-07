import { expect, test } from "vitest";
import { CLI_FACE, cliFace, taskFace } from "./agent-faces";

const presets = [{ id: "p1", name: "Revisor", avatar: { kind: "art" as const, id: "owl" } }];
const bots = [{ id: "b1", name: "Relatório diário", avatar: { kind: "icon" as const, icon: "sparkles", color: "green" } }];

test("o rosto da tarefa é o do bot, senão o do preset, senão o da CLI", () => {
  expect(taskFace({ agent: "codex", preset_id: "p1", meta: { "bot.id": "b1" } }, presets, bots)).toEqual({
    kind: "bot", avatar: bots[0]!.avatar, name: "Relatório diário",
  });
  expect(taskFace({ agent: "codex", preset_id: "p1", meta: {} }, presets, bots)).toEqual({
    kind: "preset", avatar: presets[0]!.avatar, name: "Revisor",
  });
  expect(taskFace({ agent: "codex", preset_id: null, meta: undefined }, presets, bots)).toEqual({
    kind: "cli", avatar: CLI_FACE.codex, name: "Codex",
  });
});

test("bot apagado vale pelo nome gravado; preset apagado cai para a CLI", () => {
  expect(taskFace({ agent: "claude_code", preset_id: null, meta: { "bot.id": "sumiu", "bot.name": "Antigo" } }, presets, bots))
    .toEqual({ kind: "bot", avatar: null, name: "Antigo" });
  expect(taskFace({ agent: "claude_code", preset_id: "sumiu", meta: {} }, presets, bots).kind).toBe("cli");
  // A lista ainda não chegou: sem nome, nem o bot vale.
  expect(taskFace({ agent: "omp", preset_id: null, meta: { "bot.id": "b1" } }, undefined, undefined).kind).toBe("cli");
});

test("o rosto escolhido para a CLI vale no lugar do padrão", () => {
  const chosen = { claude_code: { kind: "art" as const, id: "cat" } };
  expect(cliFace("claude_code", chosen).avatar).toEqual({ kind: "art", id: "cat" });
  expect(cliFace("codex", chosen).avatar).toEqual(CLI_FACE.codex);
});
