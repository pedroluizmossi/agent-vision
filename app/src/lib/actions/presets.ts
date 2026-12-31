import { CopyIcon, SendIcon, Trash2Icon } from "lucide-react";
import type { Preset } from "@/api";
import { resourceAction, targetReader } from "./resource";

/**
 * As operações de um preset, declaradas uma vez. O alvo é só dado. Quem executa em qualquer lugar é o
 * `PresetActionHost`; o editor de presets trata as mesmas ações enquanto está aberto (`usePresetHandlers`), para
 * também abrir a cópia ou escolher o próximo. Criar, editar e salvar são o formulário dele.
 */
export type PresetTarget = { kind: "preset"; preset: Preset };

export const presetOf = targetReader<PresetTarget>("preset", "preset");
const preset = resourceAction("preset", presetOf, "tasks");

export const PRESET_ACTIONS = [
  preset("preset.useNow", "presets.useNow", SendIcon, [0, 0]),
  preset("preset.duplicate", "presets.duplicate", CopyIcon, [0, 1]),
  // Sem diálogo próprio: a tarefa já criada não muda, e o agent confirma pelo texto.
  preset("preset.delete", "presets.delete", Trash2Icon, [1, 0], {
    destructive: true,
    confirm: (ctx) => { const target = presetOf(ctx); return target && ["presets.deleteConfirm", { name: target.preset.name }]; },
  }),
];
