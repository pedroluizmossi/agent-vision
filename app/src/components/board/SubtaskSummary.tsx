import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { Collapsible, CollapsiblePanel, CollapsibleTrigger } from "@ui-sdk/react/collapsible";
import { ChevronDownIcon, ChevronRightIcon } from "lucide-react";
import { AGENT_LABEL, AGENT_SHORT_LABEL, type Task } from "@/api";
import { AGENT_BRAND } from "@/lib/brands";
import { cx } from "@/lib/cx";
import { count } from "@/lib/format";
import { taskTitle } from "@/lib/task-actions";
import { STATUS_BG } from "@/components/StatusBadge";

/** Quantos chips de subtarefa o cartão mostra antes de resumir em "+N". */
const SUBTASK_CHIPS = 6;

/**
 * As subtarefas no cartão da mãe: um chip por subtarefa (agent e estado) e quantas concluíram;
 * um clique abre a lista com o link de cada uma. Aberto ou fechado fica só na memória.
 */
export function SubtaskSummary({ subtasks }: { subtasks: Task[] }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const done = subtasks.filter((s) => s.status === "completed").length;
  const extra = subtasks.length - SUBTASK_CHIPS;
  return (
    <Collapsible open={open} onOpenChange={setOpen} className="relative z-1 flex flex-col gap-1">
      <CollapsibleTrigger
        aria-label={t("board.subtasks.toggle", { count: subtasks.length, done })}
        className="text-muted-fg hover:text-fg h-auto min-w-0 flex-wrap justify-start gap-1 self-start border-transparent bg-transparent p-0 text-xs shadow-none"
      >
        {open ? <ChevronDownIcon aria-hidden className="size-3 shrink-0" /> : <ChevronRightIcon aria-hidden className="size-3 shrink-0" />}
        {subtasks.slice(0, SUBTASK_CHIPS).map((s) => (
          <span
            key={s.id}
            aria-hidden
            data-brand={AGENT_BRAND[s.agent]}
            title={`${AGENT_LABEL[s.agent]} · ${t(`task.status.${s.status}`)}`}
            className="text-brand border-brand/40 bg-brand/10 inline-flex items-center gap-1 rounded-pill border px-1.5 leading-4"
          >
            <span
              className={cx(
                "size-1.5 rounded-pill",
                STATUS_BG[s.status],
                s.status === "running" && "animate-pulse motion-reduce:animate-none",
              )}
            />
            {AGENT_SHORT_LABEL[s.agent]}
          </span>
        ))}
        {extra > 0 && <span aria-hidden className="tabular-nums">+{count(extra)}</span>}
        <span aria-hidden className="tabular-nums">{t("board.tree.done", { count: subtasks.length, done })}</span>
      </CollapsibleTrigger>
      <CollapsiblePanel>
        <ul aria-label={t("board.subtasks.list")} className="border-line flex flex-col gap-1 border-s ps-2">
          {subtasks.map((s) => (
            <li key={s.id} className="flex min-w-0 items-center gap-1.5 text-xs">
              <span aria-hidden className={cx("size-2 shrink-0 rounded-pill", STATUS_BG[s.status])} />
              <span className="sr-only">{t(`task.status.${s.status}`)}:</span>
              <Link
                to="/tasks/$taskId"
                params={{ taskId: s.id }}
                search={(q) => q}
                draggable={false}
                className="min-w-0 flex-1 truncate no-underline hover:underline"
              >
                {taskTitle(s)}
              </Link>
              <span className="text-muted-fg shrink-0">{AGENT_SHORT_LABEL[s.agent]}</span>
            </li>
          ))}
        </ul>
      </CollapsiblePanel>
    </Collapsible>
  );
}
