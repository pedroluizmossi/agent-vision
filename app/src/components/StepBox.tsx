// A casca das caixas de passos acima do campo da conversa: o plano do agent (`PlanBox`) e os trabalhos que a conversa chamou.
import { useLayoutEffect, useRef, type ReactNode, type Ref, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { CheckCircle2Icon, ChevronRightIcon, CircleAlertIcon, CircleDotIcon, CircleIcon, CircleQuestionMarkIcon } from "lucide-react";
import { Button } from "@ui-sdk/react/button";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import type { PlanStatus } from "@/api";
import { cx } from "@/lib/cx";
import { scaleOf } from "@/lib/scale";

/** `unmarked`: o plano encerrado deixou o passo sem marca do agent. */
export type StepState = PlanStatus | "waiting" | "failed" | "skipped" | "cancelled" | "unmarked";

/** A partir de quantos passos feitos no começo da lista eles viram uma linha só. */
export const FOLD_DONE = 3;

/** Borda, seta, gatilho, ação à direita, corpo e rodapé: o que as caixas de passos compartilham. */
export function StepBox({ open, onOpenChange, label, box, trigger, action, footer, children, rootRef }: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Com rótulo, a casca é uma `<section>` com esse nome; sem ele, um `div`. */
  label?: string;
  box: "plan" | "works";
  trigger: ReactNode;
  action?: ReactNode;
  footer?: ReactNode;
  children?: ReactNode;
  rootRef?: Ref<HTMLElement>;
}) {
  return (
    <Collapsible open={open} onOpenChange={onOpenChange}
      render={label ? <section aria-label={label} ref={rootRef} /> : undefined}
      data-plan={box === "plan" ? "" : undefined}
      data-works={box === "works" ? "" : undefined}
      className="border-line rounded-lg border">
      <div className="flex items-center">
        <CollapsibleTrigger data-step-trigger="" className="text-muted-fg hover:text-fg group flex h-auto min-w-0 flex-1 items-center gap-2 border-0 bg-transparent px-3 py-2 text-start text-xs">
          <ChevronRightIcon aria-hidden className="size-3.5 shrink-0 group-data-open:rotate-90" />
          {trigger}
        </CollapsibleTrigger>
        {action}
      </div>
      <CollapsiblePanel>{children}</CollapsiblePanel>
      {footer && <div className="border-line border-t px-3 py-1.5">{footer}</div>}
    </Collapsible>
  );
}

/** Rola a área de uma caixa até o passo de agora (`[data-now]`), no meio dela. */
export function useScrollToNow(root: RefObject<HTMLElement | null>, now: number) {
  useLayoutEffect(() => {
    const box = root.current;
    const step = box?.querySelector<HTMLElement>("[data-now]");
    if (box && step) box.scrollTop += (step.getBoundingClientRect().top - box.getBoundingClientRect().top) / scaleOf(box) - (box.clientHeight - step.offsetHeight) / 2;
  }, [root, now]);
}

/** Os passos, com altura máxima: um plano longo rola aqui dentro, já no passo de agora, em vez de empurrar o campo para fora da tela. */
export function Steps({ now, label, children }: { now: number; label: string; children: ReactNode }) {
  const list = useRef<HTMLOListElement>(null);
  useScrollToNow(list, now);
  return (
    <ol ref={list} aria-label={label} className="mb-2.5 flex max-h-[min(14rem,30vh)] flex-col gap-1 overflow-y-auto overscroll-y-contain px-3">
      {children}
    </ol>
  );
}

/** A linha que dobra os primeiros passos já feitos (`FOLD_DONE` ou mais). */
export function FoldDone({ count, open, onToggle }: { count: number; open: boolean; onToggle: () => void }) {
  const { t } = useTranslation();
  return (
    <li>
      <Button
        aria-expanded={open}
        onClick={onToggle}
        className="text-muted-fg hover:text-fg h-auto w-full justify-start gap-2 border-0 bg-transparent p-0 text-sm font-normal shadow-none"
      >
        <CheckCircle2Icon aria-hidden className="text-completed size-4 shrink-0" />
        {t(open ? "plan.hideDone" : "plan.showDone", { count })}
      </Button>
    </li>
  );
}

/** Um passo do plano ou de uma execução: estado, texto e, à direita, o que o chamador quiser mostrar. */
export function StepLine({ status, trailing, children, as: Tag = "li" }: {
  status: StepState;
  trailing?: ReactNode;
  children: ReactNode;
  /** `div` quando a linha já mora dentro de um item de lista, como nos passos de uma execução. */
  as?: "li" | "div";
}) {
  const { t } = useTranslation();
  const label = status === "waiting" ? t("workflows.step.waiting_human")
    : status === "failed" ? t("workflows.step.failed")
    : status === "skipped" || status === "cancelled" ? t(`workflows.step.${status}`)
    : t(`plan.status.${status}`);
  return (
    <Tag data-now={status === "in_progress" || status === "waiting" ? "" : undefined}
      className={cx("flex items-start gap-2 text-sm", status === "waiting" && "text-waiting",
        status === "failed" && "text-failed", (status === "skipped" || status === "cancelled") && "text-muted-fg")}>
      <span className="sr-only">{label}</span>
      {status === "completed" ? (
        <CheckCircle2Icon aria-hidden className="text-completed mt-0.5 size-4 shrink-0" />
      ) : status === "in_progress" ? (
        <CircleDotIcon aria-hidden className="text-running mt-0.5 size-4 shrink-0" />
      ) : status === "waiting" ? (
        <CircleQuestionMarkIcon aria-hidden className="text-waiting mt-0.5 size-4 shrink-0" />
      ) : status === "failed" ? (
        <CircleAlertIcon aria-hidden className="text-failed mt-0.5 size-4 shrink-0" />
      ) : (
        <CircleIcon aria-hidden className="text-muted-fg mt-0.5 size-4 shrink-0" />
      )}
      <span className={cx("min-w-0", status === "completed" && "text-muted-fg line-through", status === "in_progress" && "font-medium")}>{children}</span>
      {trailing}
    </Tag>
  );
}
