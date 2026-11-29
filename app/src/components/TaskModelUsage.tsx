// Uso da tarefa por modelo (`Task.usage_by_model`): tokens, turnos e o custo que a CLI informou em cada
// modelo. Uma tarefa pode trocar de modelo ou chamar subagents de outro; o total do cabeçalho junta tudo.
import { useTranslation } from "react-i18next";
import type { Task } from "@/api";
import { useModels } from "@/lib/daemon";
import { count, money } from "@/lib/format";

export function TaskModelUsage({ task }: { task: Task }) {
  const { t } = useTranslation();
  const { data: models } = useModels(task.agent, false);
  const byModel = task.usage_by_model ?? [];
  if (byModel.length === 0) return null;
  return (
    <div className="col-span-2 min-w-0 sm:max-w-md">
      <dt className="text-muted-fg text-xs">{t("task.byModel")}</dt>
      <dd className="mt-0.5">
        <ul className="flex flex-col gap-1 text-sm">
          {byModel.map((usage) => {
            const name = usage.model ? (models?.find((m) => m.id === usage.model)?.name ?? usage.model) : t("task.byModelUnknown");
            const cache = (usage.tokens.cached ?? 0) > 0 || (usage.tokens.cache_write ?? 0) > 0;
            return (
              <li key={usage.model} className="min-w-0">
                <span className="flex min-w-0 items-baseline gap-2">
                  <span className="min-w-0 truncate font-medium" title={usage.model || undefined}>{name}</span>
                  {usage.reported_usd != null && (
                    <span className="text-muted-fg ms-auto shrink-0 text-xs tabular-nums" title={t("task.byModelReportedHint")}>
                      {money(usage.reported_usd)}
                    </span>
                  )}
                </span>
                <span className="text-muted-fg block text-xs tabular-nums">
                  {t("task.tokensValue", { input: count(usage.tokens.input), output: count(usage.tokens.output) })}
                  {" · "}
                  {t("task.byModelTurns", { count: usage.turns, turns: count(usage.turns) })}
                  {cache && ` · ${t("task.byModelCache", { cached: count(usage.tokens.cached ?? 0), written: count(usage.tokens.cache_write ?? 0) })}`}
                </span>
              </li>
            );
          })}
        </ul>
      </dd>
    </div>
  );
}
