import { expect, test } from "vitest";
import { compactionOptions, contextCeiling, limitOrigin, replacesModels } from "@/lib/compaction";

const range = { min: 100_000, max: 10_000_000 };

test("o seletor mantém o valor salvo que não é um dos oferecidos", () => {
  expect(compactionOptions({ tokens: null, ...range })).not.toContain(250_000);
  const options = compactionOptions({ tokens: 250_000, ...range });
  expect(options.slice(options.indexOf(200_000), options.indexOf(300_000) + 1)).toEqual([200_000, 250_000, 300_000]);
  expect(compactionOptions({ tokens: null, min: 200_000, max: 400_000 })).toEqual([200_000, 300_000, 400_000]);
});

test("a porcentagem conta até o limite, e até a janela sem ele", () => {
  expect(contextCeiling({ used: 1, window: 1_000_000, limit: { tokens: 600_000, inherited: true } })).toBe(600_000);
  expect(contextCeiling({ used: 1, window: 1_000_000 })).toBe(1_000_000);
  expect(contextCeiling({ used: 1 })).toBeUndefined();
});

test("a origem do limite só nomeia a CLI quando veio dela", () => {
  const context = (inherited: boolean) => ({ used: 1, limit: { tokens: 600_000, inherited } });
  expect(limitOrigin({ agent: "codex", context: context(true) })).toEqual({ tokens: 600_000, agent: "codex" });
  expect(limitOrigin({ agent: "codex", context: context(false) })).toEqual({ tokens: 600_000, agent: null });
  expect(limitOrigin({ agent: "codex", context: { used: 1 } })).toBeNull();
});

test("avisa só quando o valor daqui passa por cima dos limites por modelo", () => {
  const inherited = [{ tokens: 600_000, model: "claude-opus-5-5", source: "settings.json" }];
  expect(replacesModels({ agent: "claude_code", tokens: 300_000, inherited, ...range })).toBe(true);
  expect(replacesModels({ agent: "claude_code", tokens: null, inherited, ...range })).toBe(false);
});
