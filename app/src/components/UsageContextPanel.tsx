// O bloco Contexto da tela Uso: as tarefas cujo contexto mais cresce no período e, na escolhida, os turnos dela.
import type { Origin } from "@/lib/origin";
import { useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Link } from "@tanstack/react-router";
import { ChevronRightIcon } from "lucide-react";
import type { ContextTask } from "@/api";
import { useOnScreen } from "@/hooks/use-on-screen";
import { useContextTasks } from "@/lib/daemon";
import { basename, count, percent, shortId } from "@/lib/format";
import { cx } from "@/lib/cx";
import { contextCap } from "@/lib/usage-context";
import { compact, compactChange } from "@/lib/usage-format";
import { usageHistoryRange } from "@/lib/usage-history";
import { PlainButton } from "./PlainButton";
import { AgentChip } from "./StatusBadge";
import { UsageContextDetail } from "./UsageContextDetail";

const SHOWN = 10;
/** Quantos pixels antes de o bloco aparecer a lista já é pedida. */
const NEAR = 300;
/** As colunas dos números, iguais no cabeçalho e nas linhas. */
const COLUMNS = "@3xl:grid @3xl:grid-cols-[minmax(0,1fr)_3.5rem_5rem_6.5rem_9rem_6.5rem] @3xl:gap-x-3";

export function UsageContextPanel({ days, project, origin }: { days: number; project: string | undefined; /** Só os turnos que esta origem pediu. */ origin?: Origin }) {
  const { t } = useTranslation();
  const [ref, seen] = useOnScreen<HTMLElement>(NEAR);
  // Depois de pedida, a lista fica: rolar para longe e voltar não a busca de novo.
  const [wanted, setWanted] = useState(false);
  if (seen && !wanted) setWanted(true);
  const { from } = usageHistoryRange("tasks", days)();
  const query = useContextTasks(from, project, SHOWN, wanted, origin);
  const [open, setOpen] = useState<string | null>(null);
  const tasks = query.data?.tasks ?? [];
  return (
    <section ref={ref} aria-labelledby="usage-context" aria-busy={query.isPlaceholderData} className="@container flex min-w-0 flex-col gap-2">
      <h2 id="usage-context" className="text-sm font-semibold">{t("usage.context.title")}</h2>
      <p className="text-muted-fg text-xs">{t("usage.context.hint")}</p>
      {query.isError && <p role="alert" className="text-failed text-sm">{t("usage.context.error")}</p>}
      {query.isPending ? (
        <p role="status" className="text-muted-fg text-sm">{t("usage.context.loading")}</p>
      ) : query.isSuccess && tasks.length === 0 ? (
        <p className="text-muted-fg border-line rounded-lg border border-dashed px-3 py-4 text-sm">{t("usage.context.empty")}</p>
      ) : tasks.length > 0 && (
        <div className="border-line rounded-lg border text-sm">
          {/* Cada número leva o próprio rótulo; com largura, o nome da coluna aparece uma vez só, aqui. */}
          <div aria-hidden className={cx("text-muted-fg hidden px-3 py-2 text-xs", COLUMNS)}>
            <span className="ps-8">{t("usage.context.task")}</span>
            {(["turns", "growth", "largest", "peak", "compactions"] as const).map((key) => (
              <span key={key} className="text-right">{t(`usage.context.${key}`)}</span>
            ))}
          </div>
          <ol aria-label={t("usage.context.title")} className="divide-line @3xl:border-line divide-y @3xl:border-t">
            {tasks.map((task) => (
              <TaskRow key={task.task_id} task={task} from={from} origin={origin} open={open === task.task_id}
                onToggle={() => setOpen((old) => (old === task.task_id ? null : task.task_id))} />
            ))}
          </ol>
        </div>
      )}
      {tasks.some((task) => task.reconstructed) && <p className="text-muted-fg text-xs">{t("usage.context.atLeastHint")}</p>}
      {query.data?.more_tasks && <p className="text-muted-fg text-xs">{t("usage.context.more", { shown: count(tasks.length) })}</p>}
    </section>
  );
}

function TaskRow({ task, from, origin, open, onToggle }: { task: ContextTask; from: string; origin?: Origin; open: boolean; onToggle: () => void }) {
  const { t } = useTranslation();
  const detail = useId();
  const title = task.title?.split("\n", 1)[0] || shortId(task.task_id);
  const project = task.project.label ?? (task.project.path ? basename(task.project.path) : t("usage.noProject"));
  const cap = contextCap(task);
  const atLeast = task.reconstructed ? "≥ " : "";
  return (
    <li className="flex min-w-0 flex-col">
      <div className={cx("flex flex-col gap-2 px-3 py-2", COLUMNS)}>
        <div className="flex min-w-0 items-start gap-1.5">
          <PlainButton aria-label={t(open ? "usage.context.close" : "usage.context.open", { title })} aria-expanded={open}
            aria-controls={open ? detail : undefined} onClick={onToggle}
            className="hover:bg-muted focus-visible:outline-primary -my-0.5 flex size-6 shrink-0 items-center justify-center rounded-md focus-visible:outline-2">
            <ChevronRightIcon aria-hidden className={cx("size-3.5 transition-transform motion-reduce:transition-none", open && "rotate-90")} />
          </PlainButton>
          <div className="flex min-w-0 flex-1 flex-col gap-1">
            {task.title == null ? (
              <span className="text-muted-fg truncate italic">{t("usage.context.deleted", { id: shortId(task.task_id) })}</span>
            ) : (
              <Link to="/tasks/$taskId" params={{ taskId: task.task_id }} title={title}
                className="min-w-0 truncate underline-offset-2 hover:underline">{title}</Link>
            )}
            <span className="flex min-w-0 items-center gap-2 text-xs">
              <AgentChip agent={task.agent} />
              <span className="text-muted-fg min-w-0 truncate" title={task.project.path ?? undefined}>{project}</span>
            </span>
          </div>
        </div>
        <dl className="grid grid-cols-2 gap-x-4 gap-y-1 ps-8 text-xs @md:grid-cols-3 @3xl:contents @3xl:text-sm">
          <Figure label={t("usage.context.turns")}>{count(task.turns)}</Figure>
          <Figure label={t("usage.context.growth")} title={task.growth == null ? t("usage.context.noGrowth") : count(task.growth)}>
            <Growth value={task.growth} />
          </Figure>
          <Figure label={t("usage.context.largest")} title={task.largest_growth == null ? undefined : count(task.largest_growth)}>
            <Growth value={task.largest_growth} />
          </Figure>
          <Figure label={t("usage.context.peak")} title={task.peak == null ? undefined : count(task.peak)}>
            {task.peak == null ? "—" : `${atLeast}${compact(task.peak)}`}
            {cap && task.peak != null && (
              <span className="text-muted-fg block text-xs">
                {t(`usage.context.of.${cap.kind}`, { percent: percent(Math.round((task.peak / cap.tokens) * 100)), total: compact(cap.tokens) })}
              </span>
            )}
          </Figure>
          <Figure label={t("usage.context.compactions")}>{count(task.compactions)}</Figure>
        </dl>
      </div>
      {open && <div id={detail} className="border-line border-t px-3 py-3"><UsageContextDetail task={task} title={title} from={from} origin={origin} /></div>}
    </li>
  );
}

function Figure({ label, title, children }: { label: string; title?: string; children: ReactNode }) {
  return (
    <div className="min-w-0 @3xl:text-right" title={title}>
      <dt className="text-muted-fg @3xl:sr-only">{label}</dt>
      <dd className="tabular-nums">{children}</dd>
    </div>
  );
}

/** Sem turno que se compare não há crescimento: um traço, nunca zero. */
function Growth({ value }: { value: number | null }) {
  const { t } = useTranslation();
  if (value != null) return compactChange(value);
  return <><span aria-hidden>—</span><span className="sr-only">{t("usage.context.noGrowth")}</span></>;
}
