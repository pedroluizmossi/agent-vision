import { useTranslation } from "react-i18next";
import { isIdle, type ModelInfo, type Task } from "@/api";
import { resolveModel } from "./model-variants";

type Entry = Pick<ModelInfo, "id" | "default" | "efforts" | "default_effort" | "effort_without_model">;
type Catalog = readonly Entry[];

/**
 * O esforço em vigor e se alguém o escolheu (`chosen`) ou se é o padrão da CLI. `"unknown"`: a CLI não informa, e a tela diz
 * isso. `null`: nada a dizer, porque o catálogo ainda não chegou ou o modelo não tem níveis.
 */
export type EffortInUse = { effort: string; chosen: boolean } | "unknown" | null;

/** O esforço com que o modelo roda quando ninguém escolhe um. Sem `model`, o do modelo padrão da CLI. */
export function defaultEffort(catalog: Catalog, model: string | null): EffortInUse {
  const target = model ? resolveModel(catalog, model)?.model : catalog.find((m) => m.default);
  if (!target) return "unknown";
  const effort = (!model && target.effort_without_model) || target.default_effort;
  if (effort) return { effort, chosen: false };
  return target.efforts.length ? "unknown" : null;
}

/**
 * O esforço de uma tarefa: o que a CLI gravou no último turno, ou o escolhido. O padrão de hoje só vale para o turno que
 * ainda vai responder: num turno que já acabou, a configuração pode ter mudado desde então.
 */
export function taskEffort(
  task: Pick<Task, "status" | "model" | "effort" | "model_used" | "effort_used">,
  catalog: Catalog | undefined,
): EffortInUse {
  // Tarefas antigas guardam a variante de um esforço no modelo (`gemini-4-neon-high`).
  const variant = task.model ? resolveModel(catalog, task.model)?.effort : null;
  const chosen = task.effort || variant;
  if (task.effort_used) return { effort: task.effort_used, chosen: !!chosen };
  if (chosen) return { effort: chosen, chosen: true };
  if (!isIdle(task.status)) return catalog ? defaultEffort(catalog, task.model) : null;
  const used = resolveModel(catalog, task.model_used || task.model || "");
  if (used?.effort) return { effort: used.effort, chosen: false };
  return used && !used.model.efforts.length ? null : "unknown";
}

/** Os textos de um esforço: o nome do nível, o valor curto de uma linha e o valor com a origem. */
export function useEffortText() {
  const { t } = useTranslation();
  const name = (id: string) => t(`delegate.effort.${id}`, { defaultValue: id });
  return {
    name,
    short: (value: EffortInUse) => (value === "unknown" ? t("effort.unknown") : value ? name(value.effort) : ""),
    full: (value: EffortInUse) => (value === "unknown" ? t("effort.unknown")
      : !value ? "" : value.chosen ? name(value.effort) : t("effort.default", { name: name(value.effort) })),
    hint: (value: EffortInUse) => (value === "unknown" ? t("effort.unknownHint") : value && !value.chosen ? t("effort.defaultHint") : undefined),
    /** A opção de não escolher, com o que ela quer dizer neste modelo. */
    unchosen: (value: EffortInUse) => (value === "unknown" ? t("delegate.defaultEffortUnknown")
      : value ? t("delegate.defaultEffortNamed", { name: name(value.effort) }) : t("delegate.defaultEffort")),
  };
}
