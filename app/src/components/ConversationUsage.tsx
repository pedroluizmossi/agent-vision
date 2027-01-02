// O anel de uso da conversa, na linha abaixo do campo: quanto falta para a CLI compactar ou para a janela do modelo encher. Clicar mostra os números,
// o que ocupa o contexto e os limites do plano da conta que responde.
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Link, useNavigate } from "@tanstack/react-router";
import type { UIMessage } from "@tanstack/ai";
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from "@ui-sdk/react/popover";
import type { Task } from "@/api";
import { useLimits } from "@/lib/daemon";
import { conversationRoute } from "@/lib/chats";
import { contextCeiling, contextFill } from "@/lib/compaction";
import { askContextDetails } from "@/lib/context-details";
import { CONTEXT_TONE } from "@/lib/context-tone";
import { count } from "@/lib/format";
import { cx } from "@/lib/cx";
import { useUpdateUserSettings, useUserSettings } from "@/lib/settings-context";
import { ContextSummary } from "./ConversationContext";
import { PlanLimits } from "./UsageLimits";

const RADIUS = 6;
const LENGTH = 2 * Math.PI * RADIUS;

export function ConversationUsage({ task, messages }: { task: Task; messages: ReadonlyArray<UIMessage> }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  // "Ver detalhes" leva o foco para a seção: o popover não o devolve ao anel.
  const [toDetails, setToDetails] = useState(false);
  const { detailLayout } = useUserSettings();
  const update = useUpdateUserSettings();
  const navigate = useNavigate();
  const plan = useLimits().data?.find((l) => l.agent === task.agent && (l.account ?? null) === (task.account || null));
  const used = task.context?.used;
  const window = contextCeiling(task.context);
  if (used == null && !plan?.limits.length) return null;
  const fill = contextFill(task.context);
  const percent = fill?.percent ?? null;
  const label = used == null ? t("limits.title")
    : percent == null ? t("task.context.tokens", { used: count(used) })
    : t("task.context.window", { percent: count(percent), used: count(used), window: count(window!) });
  const tone = fill ? CONTEXT_TONE[fill.level].text : "text-muted-fg";
  const showDetails = () => {
    setToDetails(true);
    setOpen(false);
    update({ detailsOpen: true, detailLayout: { ...detailLayout, expanded: { ...detailLayout.expanded, usage: true } } });
    askContextDetails(task.id);
    // No painel de baixo e no cartão não há Detalhes: a seção abre na tela da conversa.
    void navigate({ to: conversationRoute(task), params: { taskId: task.id }, search: (s) => s });
  };
  return (
    <Popover open={open} onOpenChange={(next) => {
      setToDetails(false);
      setOpen(next);
    }}>
      <PopoverTrigger aria-label={label} title={label}
        className="hover:bg-muted ms-auto inline-flex h-auto shrink-0 items-center border-transparent bg-transparent p-1 shadow-none">
        <svg aria-hidden viewBox="0 0 16 16" className={cx("size-4 -rotate-90", tone)} fill="none" stroke="currentColor" strokeWidth={2.5}>
          <circle cx={8} cy={8} r={RADIUS} className="opacity-25" />
          {percent != null && percent > 0 && (
            <circle cx={8} cy={8} r={RADIUS} strokeDasharray={`${(LENGTH * percent) / 100} ${LENGTH}`} />
          )}
        </svg>
      </PopoverTrigger>
      <PopoverContent className="max-h-[85dvh] w-[min(20rem,90vw)] overflow-y-auto" finalFocus={toDetails ? "none" : undefined}>
        <PopoverTitle className="sr-only">{t("task.context.usage")}</PopoverTitle>
        {used != null && <ContextSummary task={task} messages={messages} onDetails={showDetails} onLeave={() => setOpen(false)} />}
        {plan && plan.limits.length > 0 && (
          <section aria-label={t("limits.title")} className={cx("flex flex-col gap-2", used != null && "border-line border-t pt-3")}>
            <div className="text-muted-fg flex items-center justify-between gap-2 text-xs">
              <span className="min-w-0 truncate">{t("limits.title")}{plan.plan && ` · ${plan.plan}`}</span>
              <Link to="/usage" onClick={() => setOpen(false)} className="text-fg shrink-0 no-underline hover:underline">{t("task.context.seeAll")}</Link>
            </div>
            <PlanLimits entry={plan} />
          </section>
        )}
      </PopoverContent>
    </Popover>
  );
}
