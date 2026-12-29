import { expect, test } from "vitest";
import type { Bot } from "@/api";
import { triggerChips } from "@/lib/bots-overview";
import i18n from "@/lib/i18n";

test("a dica da pílula de um gatilho é o evento dele, em texto", async () => {
  await i18n.changeLanguage("pt-BR");
  const trigger = (id: string, enabled = true) => ({ id, event: "pull_opened", enabled, action: "run", prompt: "" });
  const bot = { id: "b", triggers: [trigger("1"), trigger("2"), { ...trigger("3", false), event: "task_failed" }] } as unknown as Bot;
  expect(triggerChips(i18n.t, bot, [])).toEqual([{ key: "pull_opened", kind: "pull_opened", text: "PR aberto", hint: "Um PR é aberto" }]);
  await i18n.changeLanguage("en");
});
