import { isTerminal, type Task } from "@/api";
import { ScrollArea } from "@/components/ui/scroll-area";
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { basename, duration, relative } from "@/format";
import { useNow } from "@/hooks/use-orchestrator";
import { cn } from "@/lib/utils";
import { AgentBadge, STATUS_BG, StatusBadge } from "./StatusBadge";

export type Filter = "active" | "all" | "failed";

const FILTERS: { id: Filter; label: string }[] = [
  { id: "active", label: "Ativas" },
  { id: "all", label: "Todas" },
  { id: "failed", label: "Falhas" },
];

export function applyFilter(tasks: Task[], filter: Filter): Task[] {
  switch (filter) {
    case "active":
      return tasks.filter((t) => !isTerminal(t.status));
    case "failed":
      return tasks.filter((t) => t.status === "failed");
    default:
      return tasks;
  }
}

interface Props {
  tasks: Task[];
  filter: Filter;
  onFilter: (f: Filter) => void;
  selected: string | null;
  onSelect: (id: string) => void;
  counts: Record<Filter, number>;
}

export function TaskList({ tasks, filter, onFilter, selected, onSelect, counts }: Props) {
  const now = useNow();
  return (
    <aside className="flex min-h-0 flex-col border-b md:border-r md:border-b-0">
      <div className="border-b p-3">
        <Tabs value={filter} onValueChange={(v) => onFilter(v as Filter)}>
          <TabsList className="w-full">
            {FILTERS.map((f) => (
              <TabsTrigger key={f.id} value={f.id}>
                {f.label}
                <span className="text-muted-foreground tabular-nums">{counts[f.id]}</span>
              </TabsTrigger>
            ))}
          </TabsList>
        </Tabs>
      </div>
      <ScrollArea className="min-h-0 flex-1">
        <ul className="flex flex-col gap-1.5 p-2">
          {tasks.length === 0 && (
            <li className="text-muted-foreground px-2 py-8 text-center text-sm">
              {filter === "active" ? "Nenhum agent trabalhando agora." : "Nenhuma tarefa."}
            </li>
          )}
          {tasks.map((t) => (
            <li key={t.id}>
              <button
                onClick={() => onSelect(t.id)}
                aria-current={selected === t.id}
                className={cn(
                  "group relative flex w-full flex-col gap-1.5 overflow-hidden rounded-lg border bg-card py-2.5 pr-3 pl-4 text-left transition-colors",
                  "hover:bg-accent/50 focus-visible:ring-ring/50 outline-none focus-visible:ring-3",
                  selected === t.id && "border-brand/60 bg-brand/5 hover:bg-brand/10",
                )}
              >
                <span
                  aria-hidden
                  className={cn("absolute inset-y-0 left-0 w-1", STATUS_BG[t.status])}
                />
                <span className="flex items-center justify-between gap-2">
                  <span
                    className={cn(
                      "truncate text-sm font-medium",
                      t.role ? "capitalize" : "text-muted-foreground",
                    )}
                  >
                    {t.role || "Sem função"}
                  </span>
                  <StatusBadge status={t.status} />
                </span>
                <span className="text-muted-foreground line-clamp-2 text-sm leading-snug">
                  {t.prompt}
                </span>
                <span className="text-muted-foreground flex items-center gap-2 text-xs">
                  <AgentBadge agent={t.agent} />
                  <span className="truncate" title={t.cwd}>
                    {basename(t.cwd)}
                  </span>
                  <span className="ml-auto shrink-0 tabular-nums">
                    {isTerminal(t.status) ? relative(t.created_at, now) : duration(t, now)}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      </ScrollArea>
    </aside>
  );
}
