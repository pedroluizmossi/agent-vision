// O plano que o agent mantém enquanto trabalha (ADR 0030), acima do campo da conversa.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CheckCircle2Icon, ChevronRightIcon, CircleIcon, ListChecksIcon, LoaderCircleIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { toast } from "@ui-sdk/react/toast";
import type { Task } from "@/api";
import { cx } from "@/lib/cx";
import { useAnnotateTask } from "@/lib/daemon";
import type { AgentPlan } from "@/lib/plan";

/**
 * Os passos com o que já foi feito; a linha fechada diz quantos e o passo de agora. O plano encerrado (`ended`) recolhe e
 * só diz quantos o agent marcou: o app não sabe se os outros foram feitos.
 */
export function PlanBox({ plan, running, task, onDismissed }: { plan: AgentPlan; running: boolean; task: Pick<Task, "id">; onDismissed?: () => void }) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const { items } = plan;
  const ended = plan.phase === "ended";
  const [open, setOpen] = useState(running && !ended);
  // Mudou de fase com a faixa na tela: recolhe ao encerrar e abre se o agent voltar ao plano.
  const [seen, setSeen] = useState(ended);
  if (seen !== ended) {
    setSeen(ended);
    setOpen(running && !ended);
  }
  const done = items.filter((item) => item.status === "completed").length;
  const now = ended ? undefined : items.find((item) => item.status === "in_progress");
  const dismiss = () => {
    // Sem `disabled` no botão enquanto grava: ele perderia o foco se o daemon recusasse.
    if (annotate.isPending) return;
    // `mutateAsync`: o `onSuccess` do `mutate` não roda com a faixa já fora da tela, e o foco que estava nela se perderia.
    annotate.mutateAsync({ id: task.id, dismissed_plan: plan.id }).then(
      () => onDismissed?.(),
      (e: Error) => void toast.error(t("task.annotateError"), { description: e.message }),
    );
  };
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="border-line rounded-lg border">
      <div className="flex items-center">
        <CollapsibleTrigger className="text-muted-fg hover:text-fg group flex h-auto min-w-0 flex-1 items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          <ListChecksIcon aria-hidden className="size-3.5 shrink-0" />
          <span className={cx("font-medium", !ended && "text-fg/80")}>{t(ended ? "plan.ended" : "plan.title", { done, total: items.length })}</span>
          {now && <span className="min-w-0 truncate">· {now.text}</span>}
        </CollapsibleTrigger>
        {!running && (
          <Button
            aria-label={t("plan.dismiss")}
            title={t("plan.dismiss")}
            onClick={dismiss}
            className="text-muted-fg hover:text-fg mr-1.5 size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
          >
            <XIcon aria-hidden className="size-3.5" />
          </Button>
        )}
      </div>
      <CollapsiblePanel>
        <ol aria-label={t("plan.list")} className="flex flex-col gap-1 px-3 pb-2.5">
          {items.map((item, i) => {
            const status = ended && item.status !== "completed" ? "unmarked" : item.status;
            return (
              <li key={`${i}:${item.text}`} className="flex items-start gap-2 text-sm">
                <span className="sr-only">{t(`plan.status.${status}`)}</span>
                {status === "completed" ? (
                  <CheckCircle2Icon aria-hidden className="text-completed mt-0.5 size-4 shrink-0" />
                ) : status === "in_progress" ? (
                  <LoaderCircleIcon aria-hidden className={cx("text-running mt-0.5 size-4 shrink-0", running && "animate-spin motion-reduce:animate-none")} />
                ) : (
                  <CircleIcon aria-hidden className="text-muted-fg mt-0.5 size-4 shrink-0" />
                )}
                <span className={cx(status === "completed" && "text-muted-fg line-through", status === "in_progress" && "font-medium")}>{item.text}</span>
              </li>
            );
          })}
        </ol>
      </CollapsiblePanel>
    </Collapsible>
  );
}
