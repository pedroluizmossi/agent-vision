// Tentativas do histórico de uso (decisão 0015): cada execução de tarefa no período, com reenvio e
// subtarefa marcados. Só carrega ao abrir o bloco, e o fim do recorte fica fixo para a paginação não andar.
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Button } from "@ui-sdk/react/button";
import { api, type UsageAttempt, type UsageHistoryScope } from "@/api";
import { useTasks } from "@/lib/daemon";
import { basename, dateTime, elapsed, shortId } from "@/lib/format";
import type { Origin } from "@/lib/origin";
import { usageHistoryRange } from "@/lib/usage-history";
import { AgentChip, StatusBadge } from "./StatusBadge";
import { Disclosure } from "@/components/Disclosure";

const PAGE = 30;

export function UsageAttemptsPanel({ source, days, origin }: { source: UsageHistoryScope["source"]; days: number; origin?: Origin }) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const { from } = usageHistoryRange(source, days)();
  const scope = useMemo<UsageHistoryScope>(() => ({ source, from, to: new Date().toISOString(), ...(origin && { origin }) }), [source, from, origin]);
  const query = useInfiniteQuery({
    queryKey: ["usage-attempts", scope],
    queryFn: ({ pageParam }) => api.usageAttempts(scope, pageParam, PAGE),
    initialPageParam: 0,
    getNextPageParam: (last, pages) => (last.more_attempts ? pages.length * PAGE : undefined),
    enabled: open,
  });
  const titles = useTitles(open);
  const attempts = query.data?.pages.flatMap((page) => page.attempts) ?? [];

  return (
    <Disclosure className="border-line rounded-lg border p-3" onOpenChange={setOpen}
      triggerClassName="p-0 text-sm font-semibold" summary={t("usage.attempts.title")}>
      <p className="text-muted-fg mt-1 text-xs">{t("usage.attempts.hint")}</p>
      {query.isError && <p role="alert" className="text-failed mt-2 text-sm">{t("usage.attempts.error")}</p>}
      {query.isLoading ? (
        <p role="status" className="text-muted-fg mt-2 text-sm">{t("usage.loading")}</p>
      ) : query.isSuccess && attempts.length === 0 ? (
        <p className="text-muted-fg mt-2 text-sm">{t("usage.attempts.empty")}</p>
      ) : attempts.length > 0 && (
        <div className="mt-2 overflow-x-auto">
          <table className="w-full text-xs">
            <thead className="text-muted-fg text-left">
              <tr>
                <th className="py-1 pe-2 font-normal">{t("usage.attempts.task")}</th>
                <th className="py-1 pe-2 font-normal">{t("usage.attempts.project")}</th>
                <th className="py-1 pe-2 font-normal">{t("usage.attempts.preset")}</th>
                <th className="py-1 pe-2 font-normal">{t("usage.attempts.result")}</th>
                <th className="py-1 pe-2 font-normal">{t("usage.attempts.started")}</th>
                <th className="py-1 text-right font-normal">{t("usage.attempts.duration")}</th>
              </tr>
            </thead>
            <tbody>
              {attempts.map((attempt) => (
                <AttemptRow key={attempt.task_id} attempt={attempt} title={titles.get(attempt.task_id)} />
              ))}
            </tbody>
          </table>
        </div>
      )}
      {query.hasNextPage && (
        <Button className="mt-2" onClick={() => void query.fetchNextPage()} disabled={query.isFetchingNextPage}>
          {t("usage.attempts.more")}
        </Button>
      )}
    </Disclosure>
  );
}

function AttemptRow({ attempt, title }: { attempt: UsageAttempt; title: string | undefined }) {
  const { t } = useTranslation();
  const project = attempt.project.label ?? (attempt.project.path ? basename(attempt.project.path) : null);
  const took = attempt.started_at && attempt.finished_at
    ? elapsed(Date.parse(attempt.finished_at) - Date.parse(attempt.started_at))
    : "—";
  return (
    <tr className="border-line border-t align-top">
      <td className="max-w-64 py-1 pe-2">
        <span className="flex min-w-0 items-center gap-1.5">
          <AgentChip agent={attempt.agent} />
          <Link
            to="/tasks/$taskId"
            params={{ taskId: attempt.task_id }}
            className="min-w-0 truncate underline-offset-2 hover:underline"
            title={title}
          >
            {title ?? <span className="font-mono">{shortId(attempt.task_id)}</span>}
          </Link>
        </span>
        {(attempt.retry_of || attempt.parent_id || attempt.partial) && (
          <span className="text-muted-fg flex flex-wrap gap-x-2">
            {attempt.retry_of && <span>{t("usage.attempts.retry")}</span>}
            {attempt.parent_id && <span>{t("usage.attempts.subtask")}</span>}
            {attempt.partial && <span>{t("usage.attempts.partial")}</span>}
          </span>
        )}
      </td>
      <td className="max-w-40 truncate py-1 pe-2" title={attempt.project.path ?? undefined}>
        {project ?? <span className="text-muted-fg italic">{t("usage.attempts.removed")}</span>}
      </td>
      <td className="max-w-32 truncate py-1 pe-2">{attempt.preset_label ?? "—"}</td>
      <td className="py-1 pe-2"><StatusBadge status={attempt.result} /></td>
      <td className="py-1 pe-2 whitespace-nowrap tabular-nums">{attempt.started_at ? dateTime(attempt.started_at) : "—"}</td>
      <td className="py-1 text-right whitespace-nowrap tabular-nums">{took}</td>
    </tr>
  );
}

/** Títulos das tarefas que ainda estão no cache; o histórico não guarda título. */
function useTitles(enabled: boolean): Map<string, string> {
  const { data } = useTasks(enabled);
  return useMemo(() => new Map((data ?? []).flatMap((task) => (task.title ? [[task.id, task.title] as const] : []))), [data]);
}
