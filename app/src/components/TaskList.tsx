import { useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { Listbox, ListboxItem } from "@ui-sdk/react/listbox";
import { SegmentedControl, SegmentedControlIndicator, SegmentedControlItem } from "@ui-sdk/react/segmented-control";
import { isTerminal, type Task } from "@/api";
import { useNow } from "@/hooks/use-now";
import { useTasks } from "@/lib/daemon";
import { cx } from "@/lib/cx";
import { basename, duration, relative } from "@/lib/format";
import { FILTERS, type Filter } from "@/router-search";
import { AgentChip, STATUS_BG, StatusBadge } from "./StatusBadge";

export function applyFilter(tasks: Task[], filter: Filter): Task[] {
  if (filter === "active") return tasks.filter((t) => !isTerminal(t.status));
  if (filter === "failed") return tasks.filter((t) => t.status === "failed");
  return tasks;
}

const LABEL: Record<Filter, string> = { active: "Ativas", all: "Todas", failed: "Falhas" };

export function TaskList() {
  const { data: tasks = [] } = useTasks();
  const filter = useSearch({ from: "__root__" }).filter ?? "all";
  const params = useParams({ strict: false });
  const navigate = useNavigate();
  const now = useNow();
  const visible = applyFilter(tasks, filter);

  return (
    <aside className="flex min-h-0 flex-col border-b border-line md:border-r md:border-b-0">
      <div className="border-b border-line p-3">
        <SegmentedControl
          aria-label="Filtrar tarefas"
          value={filter}
          onValueChange={(value) =>
            value && navigate({ to: ".", search: (s) => ({ ...s, filter: value as Filter }) })
          }
          className="w-full"
        >
          <SegmentedControlIndicator />
          {FILTERS.map((f) => (
            <SegmentedControlItem key={f} value={f} className="flex-1 gap-1.5">
              {LABEL[f]}
              <span aria-hidden className="text-muted-fg tabular-nums">
                {applyFilter(tasks, f).length}
              </span>
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>

      <div className="relative min-h-0 flex-1 overflow-y-auto p-2">
        {visible.length === 0 ? (
          <p className="text-muted-fg px-2 py-8 text-center text-sm">
            {filter === "active" ? "Nenhum agent trabalhando agora." : "Nenhuma tarefa."}
          </p>
        ) : (
          <Listbox
            aria-label="Tarefas"
            className="task-list"
            value={params.taskId ?? null}
            onValueChange={(id) =>
              typeof id === "string" &&
              navigate({ to: "/tasks/$taskId", params: { taskId: id }, search: (s) => s })
            }
          >
            {visible.map((t) => (
              <ListboxItem
                key={t.id}
                value={t.id}
                label={t.role || t.prompt}
                className={cx(
                  "group relative flex w-full flex-col gap-1.5 overflow-hidden rounded-lg border border-line py-2.5 pr-3 pl-4 text-left",
                  "data-highlighted:bg-muted data-selected:border-primary data-selected:ring-1 data-selected:ring-primary",
                )}
              >
                <span aria-hidden className={cx("absolute inset-y-0 left-0 w-1", STATUS_BG[t.status])} />
                <span className="flex items-center justify-between gap-2">
                  <span
                    className={cx(
                      "truncate text-sm font-medium",
                      t.role ? "capitalize" : "text-muted-fg",
                    )}
                  >
                    {t.role || "Sem função"}
                  </span>{" "}
                  <StatusBadge status={t.status} />
                </span>{" "}
                <span className="text-muted-fg line-clamp-2 text-sm leading-snug">{t.prompt}</span>{" "}
                <span className="text-muted-fg flex items-center gap-2 text-xs">
                  <AgentChip agent={t.agent} />{" "}
                  <span className="truncate">{basename(t.cwd)}</span>{" "}
                  {t.turns > 1 && <span className="tabular-nums">{t.turns} turnos</span>}{" "}
                  <span className="ml-auto shrink-0 tabular-nums">
                    {isTerminal(t.status) ? relative(t.created_at, now) : duration(t, now)}
                  </span>
                </span>
              </ListboxItem>
            ))}
          </Listbox>
        )}
      </div>
    </aside>
  );
}
