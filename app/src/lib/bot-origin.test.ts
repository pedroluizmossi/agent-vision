import { expect, test } from "vitest";
import type { Bot, BotLink, Schedule } from "@/api";
import { originLabel, projectBots, projectSchedules, pullNumber, taskOrigin } from "@/lib/bot-origin";
import i18n from "@/lib/i18n";

test("a origem sai só da meta: pedido, agenda, e PR", () => {
  expect(taskOrigin({ meta: {} })).toBeNull();
  expect(taskOrigin({ meta: { "bot.id": "b1", "bot.name": "Revisor", "bot.source": "manual" } })).toMatchObject({ kind: "manual", botName: "Revisor" });
  expect(taskOrigin({ meta: { "bot.id": "b1", "bot.source": "schedule", "schedule.id": "s1", "schedule.name": "Diário" } }))
    .toMatchObject({ kind: "schedule", scheduleName: "Diário" });
  // Agendamento de tarefa comum: sem bot.
  expect(taskOrigin({ meta: { "schedule.id": "s2" } })).toMatchObject({ kind: "schedule", botId: undefined });
  expect(taskOrigin({ meta: { "bot.id": "b1", "bot.source": "pull_merged", "bot.pull": "https://github.com/o/r/pull/7" } }))
    .toMatchObject({ kind: "pull_merged", pullNumber: 7 });
  // Origem desconhecida (daemon mais novo): vale como pedido.
  expect(taskOrigin({ meta: { "bot.id": "b1", "bot.source": "webhook" } })).toMatchObject({ kind: "manual" });
});

test("tarefa que falhou e item novo: a origem leva a tarefa e o item, e o rótulo os nomeia", async () => {
  await i18n.changeLanguage("pt-BR");
  const t = i18n.t.bind(i18n);
  const failed = taskOrigin({ meta: { "bot.id": "b1", "bot.source": "task_failed", "bot.task": "t-9" } });
  expect(failed).toMatchObject({ kind: "task_failed", failedTaskId: "t-9" });
  expect(originLabel(t, failed!, "Investigador")).toBe("Tarefa que falhou");
  const item = taskOrigin({ meta: {
    "bot.id": "b1", "bot.source": "work_item_added", "bot.item_provider": "github", "bot.item_id": "12",
    "bot.item_url": "https://github.com/o/r/issues/12",
  } });
  expect(item).toMatchObject({ kind: "work_item_added", itemProvider: "github", itemId: "12", itemUrl: "https://github.com/o/r/issues/12" });
  expect(originLabel(t, item!, "Triagem")).toBe("Item novo #12");
  expect(originLabel(t, { ...item!, itemProvider: "jira", itemId: "PROJ-12" }, "Triagem")).toBe("Item novo PROJ-12");
  expect(originLabel(t, { ...item!, itemId: undefined }, "Triagem")).toBe("Item novo");
  const event = taskOrigin({ meta: { "bot.id": "b1", "bot.source": "plugin_event", "bot.plugin_event": "Sentry: Alerta novo", "bot.plugin_url": "https://sentry.io/1" } });
  expect(event).toMatchObject({ kind: "plugin_event", pluginUrl: "https://sentry.io/1" });
  expect(originLabel(t, event!, "Plantão")).toBe("Sentry: Alerta novo");
  await i18n.changeLanguage("en");
});

test("o número do PR vem do fim do endereço", () => {
  expect(pullNumber("https://github.com/o/r/pull/42")).toBe(42);
  expect(pullNumber("https://github.com/o/r/pull/42/files")).toBe(42);
  expect(pullNumber("https://dev.azure.com/o/p/_git/r/pullrequest/42")).toBe(42);
  expect(pullNumber("https://github.com/o/r/issues/42")).toBeUndefined();
  expect(pullNumber(undefined)).toBeUndefined();
});

const link = (from: string, to: string): BotLink => ({
  id: `${from}-${to}`, name: "", from_project: from, to_project: to, role: "", read: [],
  edit: "off", ceiling: "full", instructions: "",
});

const bot = (id: string, name: string, home: string | null, links: BotLink[]) =>
  ({ id, name, home_project: home, links, paused: false }) as unknown as Bot;

test("os bots do projeto: os que rodam aqui primeiro, depois os que só o alcançam por vínculo", () => {
  const bots = [
    bot("b1", "Zeta", "api", []),
    bot("b2", "Docs", null, [link("api", "docs")]),
    bot("b3", "Alfa", "web", [link("web", "api")]),
    bot("b4", "Fora", "web", []),
  ];
  expect(projectBots(bots, "api").map(({ bot, role }) => `${bot.name}:${role}`)).toEqual(["Docs:home", "Zeta:home", "Alfa:linked"]);
  expect(projectBots(bots, "docs").map(({ bot }) => bot.name)).toEqual(["Docs"]);
});

test("os agendamentos do projeto: tarefa com alvo nele e os dos bots dele", () => {
  const schedule = (id: string, target: Schedule["target"]) => ({ id, target }) as Schedule;
  const all = [
    schedule("s1", { kind: "task", project_id: "api", preset_id: null, prompt: "" }),
    schedule("s2", { kind: "task", project_id: "web", preset_id: null, prompt: "" }),
    schedule("s3", { kind: "bot", bot_id: "b1", prompt: "" }),
    schedule("s4", { kind: "bot", bot_id: "b9", prompt: "" }),
  ];
  expect(projectSchedules(all, "api", new Set(["b1"])).map((s) => s.id)).toEqual(["s1", "s3"]);
});
