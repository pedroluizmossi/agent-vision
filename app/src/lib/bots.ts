// Bots genéricos (ADR 0034): regras puras do app. Os modelos do assistente, as frases que explicam o que um bot
// fará e o que cada vínculo permite. O daemon confere tudo de novo ao salvar.
import type { TFunction } from "i18next";
import type {
  Bot,
  BotInput,
  BotLink,
  BotLinkInput,
  BotTrigger,
  PluginInfo,
  PluginTrigger,
  Preset,
  Project,
  Recurrence,
  RunSource,
  ScheduleInput,
  ScheduleTarget,
  Task,
  TriggerEvent,
} from "@/api";
import { projectName } from "@/lib/bot-links";
import i18n from "@/lib/i18n";
import { WORKDAYS, recurrenceText, targetPrompt } from "@/lib/schedules";

/** Prefixo das consultas de vínculos no cache do Query. */
export const LINKS_KEY = ["links"] as const;

/** As abas da tela de um bot, na ordem; a aba fica na URL (`?tab=`). */
export const BOT_TABS = ["overview", "runs", "history"] as const;
export type BotTab = (typeof BOT_TABS)[number];

export const TRIGGER_EVENTS: readonly TriggerEvent[] = [
  "pull_opened", "pull_updated", "pull_merged", "checks_failed", "checks_passed", "task_failed", "work_item_added", "plugin_event",
];

/** Evento do CI de um PR: o pedido também pode citar os checks. */
const isChecksEvent = (event: TriggerEvent) => event === "checks_failed" || event === "checks_passed";

/** Evento de PR (a vigia dos PRs, que lê as origens dos vínculos). */
export const isPullEvent = (event: TriggerEvent) => event === "pull_opened" || event === "pull_updated" || event === "pull_merged" || isChecksEvent(event);

/** Variáveis aceitas no pedido de um gatilho, pelo evento (o daemon troca na hora). */
export function triggerVariables(event: TriggerEvent): string[] {
  const own = isPullEvent(event)
    ? ["{{pull.url}}", "{{pull.title}}", "{{pull.number}}", "{{pull.repo}}", ...(isChecksEvent(event) ? ["{{pull.checks}}"] : [])]
    : event === "task_failed"
      ? ["{{task.title}}", "{{task.id}}", "{{task.error}}"]
      : event === "plugin_event"
        ? ["{{event.name}}", "{{event.title}}", "{{event.url}}", "{{event.body}}"]
      : ["{{item.title}}", "{{item.url}}", "{{item.id}}", "{{item.provider}}"];
  return [...own, "{{bot.name}}", "{{project.name}}"];
}

/** Variáveis do gatilho de PR (o padrão). */
export const TRIGGER_VARIABLES = triggerVariables("pull_opened");

/** Para o texto traduzido manter as variáveis do gatilho em vez de o i18next tentar trocá-las. */
export const KEEP_VARIABLES = {
  pull: { url: "{{pull.url}}", title: "{{pull.title}}", number: "{{pull.number}}", repo: "{{pull.repo}}", checks: "{{pull.checks}}" },
  task: { title: "{{task.title}}", id: "{{task.id}}", error: "{{task.error}}" },
  item: { title: "{{item.title}}", url: "{{item.url}}", id: "{{item.id}}", provider: "{{item.provider}}" },
  event: { name: "{{event.name}}", title: "{{event.title}}", url: "{{event.url}}", body: "{{event.body}}" },
  bot: { name: "{{bot.name}}" },
  project: { name: "{{project.name}}" },
};

/** O exemplo de pedido de um gatilho `run`, pelo evento. */
export function triggerPlaceholder(t: TFunction, event: TriggerEvent): string {
  if (event === "task_failed") return t("bots.template.failure_investigator.prompt", KEEP_VARIABLES);
  if (event === "work_item_added") return t("bots.template.item_triage.prompt", KEEP_VARIABLES);
  if (event === "plugin_event") return t("bots.trigger.pluginPlaceholder", KEEP_VARIABLES);
  if (event === "checks_failed") return t("bots.template.ci_fixer.prompt", KEEP_VARIABLES);
  if (event === "checks_passed") return t("bots.trigger.checksPassedPlaceholder", KEEP_VARIABLES);
  return t("bots.template.pr_review.prompt", KEEP_VARIABLES);
}

/** Um evento de plugin que um gatilho pode escolher. */
export interface PluginEventOption {
  value: string;
  label: string;
  source: PluginTrigger;
}

export const pluginEventKey = (source: PluginTrigger) => `${source.plugin}/${source.trigger}`;

/** Os eventos que os plugins ligados avisam. */
export function pluginEvents(plugins: readonly PluginInfo[] | undefined): PluginEventOption[] {
  return (plugins ?? []).filter((p) => p.enabled && p.status === "enabled").flatMap((plugin) =>
    (plugin.manifest?.contributes.triggers ?? []).map((event) => {
      const source = { plugin: plugin.id, trigger: event.id };
      return { value: pluginEventKey(source), label: `${plugin.manifest!.name}: ${event.label}`, source };
    }));
}

export type BotTemplateId = "pr_review" | "ci_fixer" | "failure_investigator" | "item_triage" | "daily_report" | "blank";
export const BOT_TEMPLATES: readonly BotTemplateId[] = ["pr_review", "ci_fixer", "failure_investigator", "item_triage", "daily_report", "blank"];

const newId = () => crypto.randomUUID();

export function newTrigger(event: TriggerEvent = "pull_opened", prompt = ""): BotTrigger {
  return { id: newId(), event, enabled: true, action: "run", prompt };
}

/** Agendamento que ainda espera o bot ser salvo para ganhar o alvo (o `bot_id` vazio). */
export type ScheduleDraft = ScheduleInput & { key: string };

export type BotDraft = { input: BotInput; schedules: ScheduleDraft[] };

/** O rascunho de um modelo, com os textos no idioma do app (o usuário muda tudo depois). */
export function templateDraft(t: TFunction, id: BotTemplateId): BotDraft {
  const base: BotInput = {
    name: id === "blank" ? "" : t(`bots.template.${id}.name`),
    description: id === "blank" ? "" : t(`bots.template.${id}.description`),
    instructions: id === "blank" ? "" : t(`bots.template.${id}.instructions`),
    triggers: [],
    link_ids: [],
    paused: false,
  };
  switch (id) {
    case "pr_review":
      return { input: { ...base, triggers: [newTrigger("pull_opened", t("bots.template.pr_review.prompt", KEEP_VARIABLES))] }, schedules: [] };
    case "ci_fixer":
      return { input: { ...base, triggers: [newTrigger("checks_failed", triggerPlaceholder(t, "checks_failed"))] }, schedules: [] };
    case "failure_investigator":
      return { input: { ...base, triggers: [newTrigger("task_failed", triggerPlaceholder(t, "task_failed"))] }, schedules: [] };
    case "item_triage":
      return { input: { ...base, triggers: [newTrigger("work_item_added", triggerPlaceholder(t, "work_item_added"))] }, schedules: [] };
    case "daily_report":
      return {
        input: base,
        schedules: [{
          key: newId(),
          name: t("bots.template.daily_report.schedule"),
          enabled: true,
          recurrence: { every: "daily", time: "09:00", weekdays: [...WORKDAYS] },
          target: { kind: "bot", bot_id: "", prompt: t("bots.template.daily_report.prompt") },
          catch_up: false,
          skip_if_running: true,
        }],
      };
    case "blank":
      return { input: base, schedules: [] };
  }
}

/** Limites do daemon (`crates/core/src/bots/mod.rs` e `manager/bot_registry.rs`), para avisar antes de salvar. */
export const MAX_BOT_DESCRIPTION = 500;
export const MAX_TRIGGERS = 20;

/** Campos do bot que apontam para um preset ou projeto. */
export type BotRefField = "preset_id" | "home_project";
const PRESET_REFS = ["preset_id"] as const;

/** As listas que o app já tem; uma lista que ainda não chegou não apaga nada. */
export type KnownRefs = {
  presets?: readonly Pick<Preset, "id">[];
  projects?: readonly Pick<Project, "id">[];
};

/**
 * Os presets e o projeto da casa que o bot aponta e que não existem mais (apagar um preset ou projeto não limpa
 * o bot, e o daemon recusa salvar com eles).
 */
export function missingRefs(input: Pick<BotInput, BotRefField>, known: KnownRefs): BotRefField[] {
  const missing: BotRefField[] = [];
  if (known.presets) {
    for (const field of PRESET_REFS) {
      const id = input[field];
      if (id && !known.presets.some((p) => p.id === id)) missing.push(field);
    }
  }
  if (known.projects && input.home_project && !known.projects.some((p) => p.id === input.home_project)) missing.push("home_project");
  return missing;
}

/** A entrada sem as referências que sumiram: o preset vira o padrão e a casa, a origem do primeiro vínculo. */
export function withoutMissing(input: BotInput, known: KnownRefs): BotInput {
  const missing = missingRefs(input, known);
  if (missing.length === 0) return input;
  const next = { ...input };
  for (const field of missing) delete next[field];
  return next;
}

/** A entrada de um bot salvo; com `known`, sem os presets e o projeto que foram apagados. */
export function botInputOf(bot: Bot, known: KnownRefs = {}): BotInput {
  return withoutMissing(baseInputOf(bot), known);
}

function baseInputOf(bot: Bot): BotInput {
  return {
    name: bot.name,
    description: bot.description ?? "",
    avatar: bot.avatar ?? undefined,
    preset_id: bot.preset_id ?? undefined,
    instructions: bot.instructions ?? "",
    home_project: bot.home_project ?? undefined,
    triggers: bot.triggers ?? [],
    link_ids: bot.link_ids ?? bot.links.map((l) => l.id),
    paused: bot.paused,
  };
}

/** De onde veio a execução: a `meta` `bot.source` que o daemon grava (sem ela, pedido direto). */
export function runSource(task: Pick<Task, "meta">): RunSource {
  const source = task.meta?.["bot.source"];
  return source === "schedule" ? source : (TRIGGER_EVENTS.find((event) => event === source) ?? "manual");
}

const list = (items: readonly string[]) =>
  new Intl.ListFormat(i18n.resolvedLanguage, { style: "long", type: "conjunction" }).format([...new Set(items)]);

/** Até três padrões e "+N" para o resto, para a frase não virar parágrafo. */
function patterns(globs: readonly string[]): string {
  const shown = globs.slice(0, 3).join(", ");
  return globs.length > 3 ? `${shown} +${globs.length - 3}` : shown;
}

type Named = readonly Pick<Project, "id" | "name">[] | undefined;

/** O nome do vínculo, ou "origem → destino" quando ele não tem nome. */
export function linkTitle(link: Pick<BotLink, "from_project" | "to_project"> & { name?: string }, projects: Named): string {
  return link.name?.trim() || `${projectName(projects, link.from_project)} → ${projectName(projects, link.to_project)}`;
}

/** O que o vínculo permite, uma frase por assunto, em linguagem simples. */
export function linkSentences(t: TFunction, link: BotLinkInput, projects: Named): string[] {
  const source = projectName(projects, link.from_project);
  const target = projectName(projects, link.to_project);
  const sentences = [
    link.from_project && link.from_project === link.to_project
      ? t("links.explain.self", { project: source })
      : t("links.explain.pair", { source, target }),
    link.read.length > 0 ? t("links.explain.read", { target, patterns: patterns(link.read) }) : t("links.explain.readDefault", { target }),
    t(`links.explain.edit.${link.edit}`, { target }),
  ];
  return sentences;
}

export type SummaryContext = {
  projects: Named;
  presets: readonly Pick<Preset, "id" | "name">[] | undefined;
  /** Os vínculos do bot, já resolvidos. */
  links: readonly BotLink[];
  /** Os agendamentos que rodam este bot (os já salvos e os do rascunho). */
  schedules: readonly Pick<ScheduleInput, "enabled" | "recurrence" | "target">[];
};

const lowerFirst = (text: string) => text.charAt(0).toLocaleLowerCase(i18n.resolvedLanguage) + text.slice(1);

/**
 * Resume os gatilhos e agendamentos para a revisão e a visão geral do bot.
 */
export function botSentences(t: TFunction, input: BotInput, ctx: SummaryContext): string[] {
  const name = input.name.trim() || t("bots.summary.unnamed");
  const sentences: string[] = [];
  const home = input.home_project ?? ctx.links[0]?.from_project;
  const preset = ctx.presets?.find((p) => p.id === input.preset_id);
  sentences.push(t("bots.summary.direct", { name }));
  const agent = preset ? preset.name : t("bots.summary.defaultAgent");
  sentences.push(home
    ? t("bots.summary.where", { project: projectName(ctx.projects, home), agent })
    : t("bots.summary.whereAny", { agent }));

  const sources = list(ctx.links.map((l) => projectName(ctx.projects, l.from_project)));
  // Onde valem os eventos de tarefa e de item: a casa e as duas pontas dos vínculos.
  const reach = list([
    ...(input.home_project ? [projectName(ctx.projects, input.home_project)] : []),
    ...ctx.links.flatMap((l) => [projectName(ctx.projects, l.from_project), projectName(ctx.projects, l.to_project)]),
  ]);
  const triggers = input.triggers ?? [];
  for (const trigger of triggers.filter((tr) => tr.enabled !== false)) {
    const when = trigger.event === "plugin_event"
      ? t("bots.summary.when.plugin_event", { event: trigger.source ? pluginEventKey(trigger.source) : t("bots.trigger.pluginNone") })
      : isPullEvent(trigger.event)
      ? t(`bots.summary.when.${trigger.event}`, { projects: sources || t("bots.summary.noSources") })
      : t(`bots.summary.when.${trigger.event}`, { projects: reach || t("bots.summary.noReach") });
    if (trigger.workflow) {
      sentences.push(t("bots.summary.runWorkflow", { when, workflow: trigger.workflow.name }));
    } else if (trigger.prompt.trim()) {
      sentences.push(t("bots.summary.runPrompt", { when, name, prompt: trigger.prompt.trim() }));
    } else {
      sentences.push(t("bots.summary.runMission", { when, name }));
    }
  }
  const on = triggers.filter((tr) => tr.enabled !== false);
  if (on.some((tr) => isPullEvent(tr.event)) && ctx.links.length === 0) sentences.push(t("bots.summary.noLinksWarning"));
  if (on.some((tr) => !isPullEvent(tr.event)) && !reach) sentences.push(t("bots.summary.noReachWarning"));

  for (const schedule of ctx.schedules.filter((s) => s.enabled !== false)) {
    const prompt = targetPrompt(schedule.target);
    const when = recurrenceText(t, schedule.recurrence);
    sentences.push(prompt ? t("bots.summary.schedulePrompt", { when, name, prompt }) : t("bots.summary.scheduleMission", { when, name }));
  }

  const off = triggers.filter((tr) => tr.enabled === false).length + ctx.schedules.filter((s) => s.enabled === false).length;
  if (off > 0) sentences.push(t("bots.summary.off", { count: off }));
  if (input.paused) sentences.push(t("bots.summary.paused"));
  return sentences;
}

/** Uma frase só do gatilho, para a lista da visão geral ("Quando um PR for aberto: revisa a documentação"). */
export function triggerText(t: TFunction, trigger: BotTrigger): string {
  const event = t(`bots.trigger.event.${trigger.event}`);
  const when = trigger.source ? `${event} (${pluginEventKey(trigger.source)})` : event;
  const what = trigger.workflow
    ? t("bots.trigger.does.runWorkflow", { workflow: trigger.workflow.name })
    : trigger.prompt.trim()
      ? t("bots.trigger.does.runPrompt", { prompt: trigger.prompt.trim() })
      : t("bots.trigger.does.runMission");
  return `${when}: ${lowerFirst(what)}`;
}

/** A recorrência de um agendamento do bot, para a lista ("Dias úteis às 09:00: “Faça o relatório”"). */
export function scheduleLine(t: TFunction, schedule: { recurrence: Recurrence; target: ScheduleTarget }): string {
  const when = recurrenceText(t, schedule.recurrence);
  const prompt = targetPrompt(schedule.target);
  return prompt ? t("bots.schedule.line", { when, prompt }) : when;
}
