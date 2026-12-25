// Os tokens da tarefa em "Contexto e custo", com o uso por modelo (`Task.usage_by_model`): tokens, cache, turnos e o
// custo que a CLI informou em cada modelo. Com um modelo só, tudo cabe num bloco (o "Por modelo" repetiria os
// totais); com vários, os totais ficam à vista e o detalhe por modelo abre por baixo. Uma tarefa pode trocar de
// modelo ou chamar subagents de outro; o total junta tudo.
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronRightIcon } from "lucide-react";
import type { Task } from "@/api";
import { useModels } from "@/lib/daemon";
import { count, money } from "@/lib/format";
import { Meta } from "./DetailMeta";
import { TokenBreakdown } from "./TokenBreakdown";

type ModelUsage = NonNullable<Task["usage_by_model"]>[number];

export function TaskModelUsage({ task }: { task: Task }) {
  const { t } = useTranslation();
  const { data: models } = useModels(task.agent, false, task.account);
  const byModel = task.usage_by_model ?? [];
  const nameOf = (usage: ModelUsage) =>
    usage.model ? (models?.find((m) => m.id === usage.model)?.name ?? usage.model) : t("task.byModelUnknown");
  const facts = (usage: ModelUsage) => (
    <span className="text-muted-fg flex shrink-0 items-baseline gap-2 text-xs tabular-nums">
      {t("task.byModelTurns", { count: usage.turns, turns: count(usage.turns) })}
      {usage.reported_usd != null && <span title={t("task.byModelReportedHint")}>{money(usage.reported_usd)}</span>}
    </span>
  );

  if (byModel.length === 1) {
    const only = byModel[0]!;
    return (
      <Meta label={t("task.tokens")} wide value={
        <span className="flex min-w-0 flex-col gap-0.5">
          {/* O total da tarefa vale mais que o do modelo: tarefa antiga pode ter o uso por modelo parcial. */}
          <TokenBreakdown tokens={task.tokens ?? only.tokens} showCache vertical />
          <span className="flex min-w-0 items-baseline gap-2">
            {only.model && only.model !== (task.model_used ?? task.model) && (
              <span className="text-muted-fg min-w-0 truncate text-xs" title={only.model}>{nameOf(only)}</span>
            )}
            {facts(only)}
          </span>
        </span>
      } />
    );
  }

  return (
    <>
      {task.tokens && <Meta label={t("task.tokens")} value={<TokenBreakdown tokens={task.tokens} showCache vertical />} wide />}
      {byModel.length > 1 && (
        // Dentro do `dl`, só `div` com `dt`/`dd`: o recolhível fica no `dd`.
        <div className="col-span-2 min-w-0 sm:max-w-md">
          <dt className="sr-only">{t("task.byModel")}</dt>
          <Collapsible render={<dd />}>
            <CollapsibleTrigger className="group text-muted-fg hover:text-fg flex h-auto w-full items-center gap-1.5 border-0 bg-transparent p-0 text-start text-xs shadow-none [&_svg]:size-3.5 [&_svg]:shrink-0">
              <ChevronRightIcon aria-hidden className="group-aria-expanded:rotate-90" />
              {t("task.byModelCount", { count: byModel.length })}
            </CollapsibleTrigger>
            <CollapsiblePanel>
              <ul aria-label={t("task.byModel")} className="flex flex-col gap-1 pt-1 text-sm">
                {byModel.map((usage) => (
                  <li key={usage.model} className="min-w-0">
                    <span className="flex min-w-0 items-baseline gap-2">
                      <span className="min-w-0 truncate font-medium" title={usage.model || undefined}>{nameOf(usage)}</span>
                      <span className="ms-auto">{facts(usage)}</span>
                    </span>
                    <TokenBreakdown tokens={usage.tokens} showCache vertical />
                  </li>
                ))}
              </ul>
            </CollapsiblePanel>
          </Collapsible>
        </div>
      )}
    </>
  );
}
