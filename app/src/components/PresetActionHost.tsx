import { useTranslation } from "react-i18next";
import { toast } from "@ui-sdk/react/toast";
import type { Preset } from "@/api";
import { useBusyKeys, useTargetHandler } from "@/lib/action-host";
import { runAction } from "@/lib/actions";
import { presetOf } from "@/lib/actions/presets";
import { useDeletePreset, useDuplicatePreset } from "@/lib/daemon";
import { useTemplateHandlers } from "./TemplatesDialog";

/**
 * Quem executa as ações de preset e de modelo (`lib/actions/presets.ts`) em qualquer lugar, montado uma vez no
 * shell. O editor de presets e o diálogo de modelos registram os mesmos handlers enquanto abertos, com o que fazer
 * depois (abrir a cópia, escolher o próximo, fechar o diálogo): o último a montar tem a vez.
 */
export function PresetActionHost() {
  usePresetHandlers();
  useTemplateHandlers();
  return null;
}

/** `active` falso não registra: o editor só assume as ações enquanto está à vista. */
export function usePresetHandlers(after: { deleted?: (preset: Preset) => void; duplicated?: (copy: Preset) => void; used?: () => void } = {},
  active = true) {
  const on = (id: string) => (active ? id : null);
  const { t } = useTranslation();
  const remove = useDeletePreset();
  const duplicate = useDuplicatePreset();
  const { busy, track } = useBusyKeys();
  useTargetHandler(on("preset.useNow"), presetOf, ({ preset }) => {
    after.used?.();
    // Depois de fechar o diálogo (quando há um): dois diálogos modais não abrem juntos.
    setTimeout(() => runAction("tasks.delegate", { kind: "prefill", prompt: "", cwd: "", role: preset.name }), 0);
  });
  // Uma cópia de cada vez, como antes no editor.
  useTargetHandler(on("preset.duplicate"), presetOf, ({ preset }) => track("duplicate", () => duplicate.mutateAsync(preset.id)).then(
    (copy) => {
      after.duplicated?.(copy);
      toast.success(t("presets.duplicated", { name: copy.name }));
    },
    (e: Error) => void toast.error(t("presets.duplicateError"), { description: e.message }),
  ), () => !busy.has("duplicate"));
  useTargetHandler(on("preset.delete"), presetOf, ({ preset }) => track(`delete:${preset.id}`, () => remove.mutateAsync(preset.id)).then(
    () => after.deleted?.(preset),
    (e: Error) => void toast.error(t("presets.deleteError"), { description: e.message }),
  ), ({ preset }) => !busy.has(`delete:${preset.id}`));
}
