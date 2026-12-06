import { afterEach, expect, test } from "vitest";
import type { Bot, BotInput, BotLink, Project } from "@/api";
import {
  botInputOf,
  botSentences,
  missingRefs,
  linkSentences,
  linkTitle,
  reviewsDocs,
  runSource,
  templateDraft,
  triggerActions,
  triggerText,
  triggerVariables,
} from "@/lib/bots";
import { emptyLink } from "@/lib/docbot";
import i18n from "@/lib/i18n";

const projects: Pick<Project, "id" | "name">[] = [
  { id: "p-api", name: "api" },
  { id: "p-docs", name: "docs" },
  { id: "p-sdk", name: "sdk" },
];
const link = (patch: Partial<BotLink>): BotLink => ({
  ...emptyLink(),
  id: "l1",
  name: "",
  from_project: "p-api",
  to_project: "p-docs",
  ...patch,
});

afterEach(async () => {
  await i18n.changeLanguage("en");
});

const pt = async () => {
  await i18n.changeLanguage("pt-BR");
  return i18n.t.bind(i18n);
};

test("o resumo do bot diz, em frases, quando ele age e o que faz", async () => {
  const t = await pt();
  const input: BotInput = {
    name: "Docs",
    description: "",
    instructions: "",
    link_ids: ["l1", "l2"],
    triggers: [
      { id: "t1", event: "pull_opened", enabled: true, action: "docs_review", prompt: "" },
      { id: "t2", event: "pull_merged", enabled: true, action: "run", prompt: "Anote a mudança no changelog" },
      { id: "t3", event: "pull_updated", enabled: false, action: "docs_review", prompt: "" },
    ],
    preset_id: "pr1",
  };
  const sentences = botSentences(t, input, {
    projects,
    presets: [{ id: "pr1", name: "Revisor" }],
    links: [link({}), link({ id: "l2", to_project: "p-sdk", edit: "off" })],
    schedules: [{ enabled: true, recurrence: { every: "daily", time: "09:00", weekdays: [1] }, target: { kind: "bot", bot_id: "b1", prompt: "Resuma a semana" } }],
  });
  expect(sentences).toEqual([
    "Sempre que você pedir, o bot Docs roda o pedido como uma tarefa.",
    "As execuções rodam em api, com Revisor.",
    "Quando um PR for aberto em api, o bot Docs confere a documentação de docs e sdk, aponta o que ficou desatualizado e propõe a correção.",
    "Quando um PR for mesclado em api, o bot Docs abre uma tarefa com o pedido “Anote a mudança no changelog”.",
    "Toda segunda às 09:00, o bot Docs roda com o pedido “Resuma a semana”.",
    "1 gatilho ou agendamento está desligado.",
  ]);
});

test("sem vínculos, o resumo avisa que os gatilhos de PR não têm o que acompanhar", async () => {
  const t = await pt();
  const input: BotInput = {
    name: "Revisor",
    description: "",
    instructions: "",
    link_ids: [],
    triggers: [{ id: "t1", event: "pull_opened", enabled: true, action: "run", prompt: "" }],
    paused: true,
  };
  const sentences = botSentences(t, input, { projects, presets: [], links: [], schedules: [] });
  expect(sentences).toContain("As execuções rodam no projeto que você escolher ao pedir, com o agent padrão do app.");
  expect(sentences).toContain("Quando um PR for aberto em um projeto vinculado, o bot Revisor abre uma tarefa com a missão dele.");
  expect(sentences).toContain("Sem vínculos, nenhum PR é acompanhado: adicione um vínculo para os gatilhos de PR funcionarem.");
  expect(sentences.at(-1)).toBe("Pausado: gatilhos e agendamentos esperam; só os seus pedidos rodam.");
});

test("tarefa que falha e item novo valem nos projetos que o bot alcança, só rodando uma tarefa", async () => {
  const t = await pt();
  const input: BotInput = {
    name: "Investigador",
    description: "",
    instructions: "",
    link_ids: ["l1"],
    home_project: "p-sdk",
    triggers: [
      { id: "t1", event: "task_failed", enabled: true, action: "run", prompt: "Investigue a falha" },
      { id: "t2", event: "work_item_added", enabled: true, action: "run", prompt: "" },
    ],
  };
  const sentences = botSentences(t, input, { projects, presets: [], links: [link({})], schedules: [] });
  expect(sentences).toContain("Quando uma tarefa falhar em sdk, api e docs, o bot Investigador abre uma tarefa com o pedido “Investigue a falha”.");
  expect(sentences).toContain("Quando aparecer um work item novo nos boards de sdk, api e docs, o bot Investigador abre uma tarefa com a missão dele.");
  // Sem casa e sem vínculos, o bot não alcança nada: o resumo avisa (e não fala de PR).
  const alone = botSentences(t, { ...input, link_ids: [], home_project: undefined }, { projects, presets: [], links: [], schedules: [] });
  expect(alone).toContain("Sem projeto da casa nem vínculos, o bot não alcança nenhum projeto: tarefas que falham e itens novos não o disparam.");
  expect(alone).not.toContain("Sem vínculos, nenhum PR é acompanhado: adicione um vínculo para os gatilhos de PR funcionarem.");
  expect(triggerActions("task_failed")).toEqual(["run"]);
  expect(triggerActions("pull_opened")).toEqual(["run", "docs_review"]);
  expect(triggerVariables("task_failed")).toEqual(["{{task.title}}", "{{task.id}}", "{{task.error}}", "{{bot.name}}", "{{project.name}}"]);
  expect(triggerVariables("work_item_added")).toContain("{{item.provider}}");
});

test("as permissões do vínculo em linguagem simples", async () => {
  const t = await pt();
  expect(linkSentences(t, link({ read: ["content/**/*.md"], surface: ["src/auth/**"], edit: "propose", publish: "on_source_release" }), projects)).toEqual([
    "Mudanças em api podem afetar docs.",
    "Conta as mudanças em src/auth/** de api.",
    "Lê content/**/*.md em docs.",
    "Propõe edições em docs; você decide quando começar.",
    "Publicar avisa até a mudança de api entrar numa release.",
  ]);
  expect(linkSentences(t, link({ to_project: "p-api", edit: "off", read: ["a", "b", "c", "d", "e"] }), projects)).toEqual([
    "A documentação de api fica no próprio api.",
    "Conta qualquer arquivo alterado em api.",
    "Lê a, b, c +2 em api.",
    "Não edita api: só aponta o que falta.",
  ]);
});

test("o vínculo sem nome aparece como origem → destino", () => {
  expect(linkTitle(link({}), projects)).toBe("api → docs");
  expect(linkTitle(link({ name: " Portal " }), projects)).toBe("Portal");
  expect(linkTitle(link({ to_project: "sumiu-123456789" }), projects)).toBe("api → sumiu-12");
});

test("os modelos já trazem os gatilhos e, no relatório, o agendamento em rascunho", async () => {
  const t = await pt();
  const docs = templateDraft(t, "docs_review");
  expect(docs.input.kind).toBe("docs");
  expect(docs.input.triggers?.map((tr) => [tr.event, tr.action])).toEqual([["pull_opened", "docs_review"], ["pull_updated", "docs_review"]]);
  const review = templateDraft(t, "pr_review");
  // As variáveis do PR ficam no texto, para o daemon trocar na hora.
  expect(review.input.triggers?.[0]?.prompt).toBe("Revise o PR {{pull.url}} ({{pull.title}}).");
  const report = templateDraft(t, "daily_report");
  expect(report.input.triggers).toEqual([]);
  expect(report.schedules).toHaveLength(1);
  expect(report.schedules[0]?.recurrence).toEqual({ every: "daily", time: "09:00", weekdays: [1, 2, 3, 4, 5] });
  expect(templateDraft(t, "blank").input.name).toBe("");
  const failures = templateDraft(t, "failure_investigator");
  expect(failures.input.name).toBe("Investigador de falhas");
  expect(failures.input.triggers?.map((tr) => [tr.event, tr.action, tr.prompt]))
    .toEqual([["task_failed", "run", "Investigue por que a tarefa falhou e proponha a correção, sem editar."]]);
  const triage = templateDraft(t, "item_triage");
  expect(triage.input.triggers?.map((tr) => [tr.event, tr.action, tr.prompt]))
    .toEqual([["work_item_added", "run", "Faça a triagem do item: resuma, estime e sugira o próximo passo."]]);
});

test("gatilho em frase curta e a origem de uma execução", async () => {
  const t = await pt();
  expect(triggerText(t, { id: "t", event: "pull_updated", enabled: true, action: "docs_review", prompt: "" }))
    .toBe("Um PR recebe commits novos: revisa a documentação dos projetos vinculados");
  expect(runSource({ meta: { "bot.source": "schedule" } })).toBe("schedule");
  expect(runSource({ meta: { "bot.source": "task_failed" } })).toBe("task_failed");
  expect(runSource({ meta: { "bot.source": "work_item_added" } })).toBe("work_item_added");
  expect(triggerText(t, { id: "t", event: "task_failed", enabled: true, action: "run", prompt: "" })).toBe("Uma tarefa falha: roda a missão");
  expect(runSource({ meta: {} })).toBe("manual");
  expect(runSource({})).toBe("manual");
});

test("Pedidos de PR aparecem para quem revisa documentação, também o bot antigo sem gatilhos", () => {
  expect(reviewsDocs({ kind: "general", triggers: [{ id: "t", event: "pull_opened", enabled: false, action: "docs_review", prompt: "" }] })).toBe(true);
  expect(reviewsDocs({ kind: "docs", triggers: [] })).toBe(true);
  expect(reviewsDocs({ kind: "general", triggers: [] })).toBe(false);
});

test("preset ou projeto apagado sai da entrada do bot, para salvar e pausar continuarem funcionando", () => {
  const bot: Bot = {
    id: "b1", name: "Docs", kind: "docs", description: "", avatar: null, preset_id: "gone", instructions: "",
    home_project: "p-sumiu", triggers: [], analyst_preset_id: "pr1", editor_preset_id: "gone-too", paused: false,
    link_ids: [], links: [], created_at: "", updated_at: "",
  };
  const known = { presets: [{ id: "pr1" }], projects };
  expect(missingRefs(botInputOf({ ...bot }), known)).toEqual(["preset_id", "editor_preset_id", "home_project"]);
  const input = botInputOf({ ...bot }, known);
  expect(input.preset_id).toBeUndefined();
  expect(input.editor_preset_id).toBeUndefined();
  expect(input.home_project).toBeUndefined();
  expect(input.analyst_preset_id).toBe("pr1");
  // Enquanto as listas não chegaram, nada é descartado.
  expect(botInputOf({ ...bot }).preset_id).toBe("gone");
});
