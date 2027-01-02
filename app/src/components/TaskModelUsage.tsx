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
import { catalogName } from "@/lib/model-variants";
import { Meta } from "./DetailMeta";
import { TokenBreakdown } from "./TokenBreakdown";

type ModelUsage = NonNullable<Task["usage_by_model"]>[number];

export function TaskModelUsage({ task }: { task: Task }) {
  const { t } = useTranslation();
  const { data: models } = useModels(task.agent, false, task.account);
  const byModel = task.usage_by_model ?? [];
  const nameOf = (usage: ModelUsage) =>
    usage.model ? (catalogName(models, usage.model) ?? usage.model) : t("task.byModelUnknown");
  const facts = (usage: ModelUsage) => (
    <span className="text-muted-fg flex shrink-0 items-baseline gap-2 text-xs tabular-nums">
      {t("task.byModelTurns", { count: usage.turns, turns: count(usage.turns) })}
      {usage.reported_usd != null && <span title={t("task.byModelReportedHint")}>{money(usage.reported_usd)}</span>}
    </span>
  );

  if (byModel.length === 1) {
    const only = byModel[0]!;
    return (
      <Meta label={t("task.tokensTotal")} wide value={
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

  const totalReported = byModel.reduce((acc, usage) => acc + (usage.reported_usd ?? 0), 0);
  const byCost = totalReported > 0;
  const totalTokens = byModel.reduce((acc, usage) => acc + usage.tokens.input + usage.tokens.output, 0);
  const shareOf = (usage: ModelUsage) => {
    if (byCost) return ((usage.reported_usd ?? 0) / totalReported) * 100;
    return totalTokens > 0 ? ((usage.tokens.input + usage.tokens.output) / totalTokens) * 100 : 0;
  };

  return (
    <>
      {task.tokens && <Meta label={t("task.tokensTotal")} value={<TokenBreakdown tokens={task.tokens} showCache vertical />} wide />}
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
              <ul aria-label={t("task.byModel")} className="divide-y divide-[var(--av-border-subtle)] pt-1.5 text-sm">
                {byModel.map((usage) => {
                  const share = shareOf(usage);
                  return (
                    <li key={usage.model} className="flex min-w-0 flex-col gap-1.5 py-2 first:pt-0.5 last:pb-0">
                      <span className="flex min-w-0 items-baseline gap-2">
                        <span className="min-w-0 truncate text-xs font-medium" title={usage.model || undefined}>{nameOf(usage)}</span>
                        <span className="ms-auto">{facts(usage)}</span>
                      </span>
                      <span
                        className="bg-muted block h-1 w-full overflow-hidden rounded-pill"
                        title={t(byCost ? "task.byModelShare" : "task.byModelShareTokens", { percent: Math.round(share) })}
                      >
                        <span
                          className="bg-primary/80 block h-full rounded-pill"
                          style={{ width: share > 0 ? `${Math.max(share, 1.5)}%` : "0%" }}
                        />
                      </span>
                      <TokenBreakdown tokens={usage.tokens} showCache />
                    </li>
                  );
                })}
              </ul>
            </CollapsiblePanel>
          </Collapsible>
        </div>
      )}
    </>
  );
}
