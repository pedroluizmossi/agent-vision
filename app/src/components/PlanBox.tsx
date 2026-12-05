// O plano que o agent mantém enquanto trabalha (ADR 0030), acima do campo da conversa.
import { useTranslation } from "react-i18next";
import { CheckCircle2Icon, ChevronRightIcon, CircleIcon, ListChecksIcon, LoaderCircleIcon } from "lucide-react";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { PlanItem } from "@/api";
import { cx } from "@/lib/cx";

/** Os passos com o que já foi feito; a linha fechada diz quantos e o passo de agora. */
export function PlanBox({ plan, running }: { plan: PlanItem[]; running: boolean }) {
  const { t } = useTranslation();
  const done = plan.filter((item) => item.status === "completed").length;
  const now = plan.find((item) => item.status === "in_progress");
  return (
    <Collapsible defaultOpen={running} className="border-line rounded-lg border">
      <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto w-full items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
        <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
        <ListChecksIcon aria-hidden className="size-3.5 shrink-0" />
        <span className="text-fg/80 font-medium">{t("plan.title", { done, total: plan.length })}</span>
        {now && <span className="min-w-0 truncate">· {now.text}</span>}
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ol aria-label={t("plan.list")} className="flex flex-col gap-1 px-3 pb-2.5">
          {plan.map((item, i) => (
            <li key={`${i}:${item.text}`} className="flex items-start gap-2 text-sm">
              <span className="sr-only">{t(`plan.status.${item.status}`)}</span>
              {item.status === "completed" ? (
                <CheckCircle2Icon aria-hidden className="text-completed mt-0.5 size-4 shrink-0" />
              ) : item.status === "in_progress" ? (
                <LoaderCircleIcon aria-hidden className={cx("text-running mt-0.5 size-4 shrink-0", running && "animate-spin motion-reduce:animate-none")} />
              ) : (
                <CircleIcon aria-hidden className="text-muted-fg mt-0.5 size-4 shrink-0" />
              )}
              <span className={cx(item.status === "completed" && "text-muted-fg line-through", item.status === "in_progress" && "font-medium")}>{item.text}</span>
            </li>
          ))}
        </ol>
      </CollapsiblePanel>
    </Collapsible>
  );
}
