// O plano que o agent mantém enquanto trabalha (ADR 0030), acima do campo da conversa.
import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { ListChecksIcon, XIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { toast } from "@ui-sdk/react/toast";
import type { Task } from "@/api";
import { cx } from "@/lib/cx";
import { useAnnotateTask } from "@/lib/daemon";
import type { AgentPlan } from "@/lib/plan";
import { useUserSettings, useUpdateUserSettings } from "@/lib/settings-context";
import { FOLD_DONE, FoldDone, StepBox, StepLine, Steps } from "./StepBox";

/**
 * Os passos com o que já foi feito; a linha fechada diz quantos e o passo de agora. Nada gira: o plano é progresso, e quem diz
 * que o agent trabalha é a conversa. O plano encerrado (`ended`) recolhe e
 * só diz quantos o agent marcou: o app não sabe se os outros foram feitos.
 */
export function PlanBox({ plan, running, task, onDismissed, children, covered = false, onOpen }: {
  plan: AgentPlan;
  running: boolean;
  task: Pick<Task, "id">;
  onDismissed?: () => void;
  /** O que o turno faz agora, na mesma faixa, abaixo dos passos. */
  children?: ReactNode;
  /** Outra caixa aberta o recolheu: aberto na tela é `open && !covered`. */
  covered?: boolean;
  onOpen?: () => void;
}) {
  const { t } = useTranslation();
  const annotate = useAnnotateTask();
  const { items } = plan;
  const ended = plan.phase === "ended";
  const { planOpen } = useUserSettings();
  const update = useUpdateUserSettings();
  const [open, setOpen] = useState(running && !ended && planOpen);
  const shown = open && !covered;
  // Mudou de fase com a faixa na tela: recolhe ao encerrar e abre se o agent voltar ao plano.
  const [seen, setSeen] = useState(ended);
  if (seen !== ended) {
    setSeen(ended);
    setOpen(running && !ended && planOpen);
  }
  // Com o agent trabalhando, a escolha vale para as outras conversas e para a próxima vez. O encerrado abre só para olhar.
  // Recolhido por outra caixa, abrir só descobre: o valor interno não mudou, então a preferência não é gravada.
  const toggle = (next: boolean) => {
    if (next) onOpen?.();
    if (next === open) return;
    setOpen(next);
    if (running && !ended) update({ planOpen: next });
  };
  const leading = items.findIndex((item) => item.status !== "completed");
  const folded = leading >= FOLD_DONE ? leading : 0;
  const [showDone, setShowDone] = useState(false);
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
    <StepBox box="plan" open={shown} onOpenChange={toggle} footer={children}
      trigger={<>
        <ListChecksIcon aria-hidden className="size-3.5 shrink-0" />
        <span className={cx("font-medium", !ended && "text-fg/80")}>{t(ended ? "plan.ended" : "plan.title", { done, total: items.length })}</span>
        {now && !shown && <span className="min-w-0 truncate">· {now.text}</span>}
        {/* Só para os olhos: a quem ouve, o botão já diz se está aberto. */}
        <span aria-hidden className="ms-auto shrink-0 ps-2 underline-offset-2 group-hover:underline">{t(shown ? "assistant.actions.minimize" : "plan.expand")}</span>
      </>}
      action={!running && (
        <Button
          aria-label={t("plan.dismiss")}
          title={t("plan.dismiss")}
          onClick={dismiss}
          className="text-muted-fg hover:text-fg mr-1.5 size-6 shrink-0 border-transparent bg-transparent p-0 shadow-none"
        >
          <XIcon aria-hidden className="size-3.5" />
        </Button>
      )}>
      <Steps now={items.findIndex((item) => item.status === "in_progress")} label={t("plan.list")}>
        {folded > 0 && <FoldDone count={folded} open={showDone} onToggle={() => setShowDone(!showDone)} />}
        {items.map((item, i) => {
          if (i < folded && !showDone) return null;
          const status = ended && item.status !== "completed" ? "unmarked" : item.status;
          return <StepLine key={`${i}:${item.text}`} status={status}>{item.text}</StepLine>;
        })}
      </Steps>
    </StepBox>
  );
}
