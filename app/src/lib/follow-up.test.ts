import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import type { Task } from "@/api";
import { followUpPrompt } from "@/lib/follow-up";

test("o prompt de continuação leva pedido, resultado, branch e arquivos", async () => {
  await i18n.changeLanguage("pt-BR");
  const task = {
    id: "t1", prompt: "crie a tela de login", summary: "Tela criada.", status: "completed",
    worktree: { state: "active", branch: "av/t1", dir: "/w", path: "/w", name: "t1" },
  } as unknown as Task;
  const files = Array.from({ length: 32 }, (_, i) => ({ path: `src/f${i}.ts`, additions: i, deletions: 1 }));
  const text = followUpPrompt(task, files, i18n.t);
  expect(text).toContain("Pedido anterior:\ncrie a tela de login");
  expect(text).toContain("Resultado:\nTela criada.");
  expect(text).toContain("av/t1");
  expect(text).toContain("- src/f0.ts (+0 −1)");
  expect(text).not.toContain("src/f31.ts");
  expect(text).toContain("e mais 2 arquivos");
  expect(text.trimEnd().endsWith("Próximo passo:")).toBe(true);
});
