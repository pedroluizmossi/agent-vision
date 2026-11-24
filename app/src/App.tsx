import { useEffect, useMemo, useState } from "react";
import { BotIcon, PlusIcon } from "lucide-react";
import { toast } from "sonner";
import { DAEMON_ADDR, type Task } from "@/api";
import { Button } from "@/components/ui/button";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { Kbd } from "@/components/ui/kbd";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { DelegateDialog } from "@/components/DelegateDialog";
import { TaskDetail } from "@/components/TaskDetail";
import { applyFilter, TaskList, type Filter } from "@/components/TaskList";
import {
  useOrchestrator,
  usePersistentState,
  useTaskEvents,
  type Connection,
} from "@/hooks/use-orchestrator";
import { cn } from "@/lib/utils";

export function App() {
  const orch = useOrchestrator();
  const [filter, setFilter] = usePersistentState<Filter>("av.filter", "all");
  const [selected, setSelected] = useState<string | null>(null);
  const [delegating, setDelegating] = useState(false);
  const events = useTaskEvents(selected, orch.subscribe);
  const online = orch.connection === "online";

  const counts = useMemo(
    () => ({
      active: applyFilter(orch.tasks, "active").length,
      all: orch.tasks.length,
      failed: applyFilter(orch.tasks, "failed").length,
    }),
    [orch.tasks],
  );
  const running = orch.tasks.filter((t) => t.status === "running").length;
  const completed = orch.tasks.filter((t) => t.status === "completed").length;
  const task = selected ? orch.byId.get(selected) : undefined;

  // Seleciona a tarefa mais recente ao abrir.
  useEffect(() => {
    if (!selected && orch.tasks.length) setSelected(orch.tasks[0].id);
  }, [selected, orch.tasks]);

  // Atalho N para delegar.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = (e.target as HTMLElement).closest("input, textarea, [contenteditable]");
      if (e.key === "n" && !e.ctrlKey && !e.metaKey && !e.altKey && !typing && online) {
        e.preventDefault();
        setDelegating(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [online]);

  const focus = (t: Task) => {
    orch.upsert(t);
    setSelected(t.id);
  };

  return (
    <div className="flex h-dvh flex-col">
      <header className="bg-card flex items-center gap-4 border-b px-4 py-2.5 md:gap-6">
        <div className="flex items-center gap-2 font-semibold tracking-tight">
          <span className="bg-brand/15 text-brand grid size-7 place-items-center rounded-lg">
            <BotIcon className="size-4" />
          </span>
          agent-vision
        </div>
        <div className="text-muted-foreground hidden items-center gap-4 text-sm sm:flex">
          <Stat value={running} label="rodando" className="text-running" />
          <Stat value={completed} label="concluídas" className="text-completed" />
          <Stat value={counts.failed} label="falhas" className="text-failed" />
        </div>
        <div className="ml-auto flex items-center gap-3">
          <ConnectionIndicator connection={orch.connection} />
          <Tooltip>
            <TooltipTrigger asChild>
              <Button onClick={() => setDelegating(true)} disabled={!online}>
                <PlusIcon /> Delegar tarefa
              </Button>
            </TooltipTrigger>
            <TooltipContent>
              Atalho <Kbd>N</Kbd>
            </TooltipContent>
          </Tooltip>
        </div>
      </header>

      {orch.connection === "offline" && (
        <div className="bg-failed/10 border-b px-4 py-2 text-sm">
          Não foi possível conectar ao daemon em <code className="font-mono">{DAEMON_ADDR}</code>.
          Rode <code className="font-mono">av daemon</code> ou abra pelo app desktop. Tentando
          novamente…
        </div>
      )}

      <main className="grid min-h-0 flex-1 grid-rows-[40%_1fr] md:grid-cols-[minmax(300px,380px)_1fr] md:grid-rows-1">
        <TaskList
          tasks={applyFilter(orch.tasks, filter)}
          filter={filter}
          onFilter={setFilter}
          selected={selected}
          onSelect={setSelected}
          counts={counts}
        />
        {task ? (
          <TaskDetail task={task} events={events} onRetried={focus} onSelect={setSelected} />
        ) : (
          <Empty>
            <EmptyHeader>
              <EmptyMedia variant="icon">
                <BotIcon />
              </EmptyMedia>
              <EmptyTitle>Nenhuma tarefa selecionada</EmptyTitle>
              <EmptyDescription>
                Delegue uma tarefa para um agent e acompanhe tudo por aqui.
              </EmptyDescription>
            </EmptyHeader>
            <EmptyContent>
              <Button onClick={() => setDelegating(true)} disabled={!online}>
                <PlusIcon /> Delegar tarefa
              </Button>
            </EmptyContent>
          </Empty>
        )}
      </main>

      <DelegateDialog
        open={delegating}
        onOpenChange={setDelegating}
        agents={orch.agents}
        onCreated={(t) => {
          setDelegating(false);
          focus(t);
          toast.success("Tarefa delegada", {
            description: t.role ? `${t.role} · ${t.prompt.slice(0, 60)}` : t.prompt.slice(0, 80),
          });
        }}
      />
    </div>
  );
}

function Stat({ value, label, className }: { value: number; label: string; className: string }) {
  return (
    <span>
      <strong className={cn("font-semibold tabular-nums", className)}>{value}</strong> {label}
    </span>
  );
}

function ConnectionIndicator({ connection }: { connection: Connection }) {
  const label = { online: "conectado", connecting: "conectando…", offline: "daemon offline" }[
    connection
  ];
  return (
    <span
      className="text-muted-foreground flex items-center gap-1.5 text-xs"
      title={`daemon em ${DAEMON_ADDR}`}
    >
      <span
        aria-hidden
        className={cn(
          "size-2 rounded-full",
          connection === "online" && "bg-completed",
          connection === "connecting" && "bg-queued animate-pulse",
          connection === "offline" && "bg-failed",
        )}
      />
      {label}
    </span>
  );
}
