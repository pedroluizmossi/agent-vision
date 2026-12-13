import { CopyIcon, PlayIcon, SendIcon, Trash2Icon } from "lucide-react";
import type { Preset, TaskTemplate } from "@/api";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações de um preset e de um modelo de tarefa, declaradas uma vez. O alvo é só dado. Quem executa em
 * qualquer lugar é o `PresetActionHost`; o editor de presets e o diálogo de modelos tratam as mesmas ações
 * enquanto estão abertos (`usePresetHandlers`, `useTemplateHandlers`), para também abrir a cópia ou escolher o
 * próximo. Criar, editar e salvar são o formulário de cada um; "Usar modelo" no Delegar só preenche o formulário.
 */
export type PresetTarget = { kind: "preset"; preset: Preset };
export type TemplateTarget = { kind: "template"; template: TaskTemplate };

export const presetOf = targetReader<PresetTarget>("preset", "preset");
export const templateOf = targetReader<TemplateTarget>("template", "template");
const preset = resourceAction("preset", presetOf, "tasks");
const template = resourceAction("template", templateOf, "tasks");

export const PRESET_ACTIONS = [
  preset("preset.useNow", "presets.useNow", SendIcon, [0, 0]),
  preset("preset.duplicate", "presets.duplicate", CopyIcon, [0, 1]),
  // Sem diálogo próprio: a tarefa já criada não muda, e o agent confirma pelo texto.
  preset("preset.delete", "presets.delete", Trash2Icon, [1, 0], {
    destructive: true,
    confirm: (ctx) => { const target = presetOf(ctx); return target && ["presets.deleteConfirm", { name: target.preset.name }]; },
  }),
  template("template.run", "templates.menu.run", PlayIcon, [0, 0]),
  template("template.duplicate", "templates.menu.duplicate", CopyIcon, [0, 1]),
  template("template.delete", "templates.menu.delete", Trash2Icon, [1, 0], {
    destructive: true,
    confirm: (ctx) => { const target = templateOf(ctx); return target && ["templates.delete", { name: target.template.name }]; },
  }),
];
