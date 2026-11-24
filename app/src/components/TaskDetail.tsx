import { useLayoutEffect, useRef, useState } from "react";
import { ChevronRightIcon, RotateCcwIcon, SquareIcon } from "lucide-react";
import { toast } from "sonner";
import { api, isTerminal, type Task, type TaskEvent } from "@/api";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/components/ui/collapsible";
import { Label } from "@/components/ui/label";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import { cost, duration, shortId } from "@/format";
import { useNow, usePersistentState } from "@/hooks/use-orchestrator";
import { cn } from "@/lib/utils";
import { AgentBadge, StatusBadge } from "./StatusBadge";
import { Markdown, Timeline } from "./Timeline";

const AUTONOMY_LABEL = { read_only: "Somente leitura", edit: "Pode editar", full: "Total" };

interface Props {
  task: Task;
  events: TaskEvent[];
  onRetried: (t: Task) => void;
  onSelect: (id: string) => void;
}

export function TaskDetail({ task, events, onRetried, onSelect }: Props) {
  const now = useNow();
  const [busy, setBusy] = useState(false);
  const [technical, setTechnical] = usePersistentState("av.showTechnical", false);
  const scroller = useRef<HTMLDivElement>(null);
  const stickToBottom = useRef(true);
  const running = task.status === "running";

  // Acompanha o fim da atividade enquanto o usuário não rolar para cima.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stickToBottom.current) el.scrollTop = el.scrollHeight;
  }, [events.length, task.id, technical]);

  const act = async (fn: () => Promise<unknown>, failure: string) => {
    setBusy(true);
    try {
      await fn();
    } catch (e) {
      toast.error(failure, { description: (e as Error).message });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section
      ref={scroller}
      onScroll={(e) => {
        const el = e.currentTarget;
        stickToBottom.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48;
      }}
      className="min-h-0 overflow-y-auto"
    >
      <div className="mx-auto flex max-w-4xl flex-col gap-5 px-4 py-5 md:px-8">
        <header className="flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-3">
              <h2
                className={cn(
                  "font-heading truncate text-xl font-semibold",
                  task.role ? "capitalize" : "text-muted-foreground",
                )}
              >
                {task.role || "Sem função"}
              </h2>
              <StatusBadge status={task.status} className="text-sm" />
            </div>
            <div className="text-muted-foreground mt-2 flex flex-wrap items-center gap-2 text-sm">
              <AgentBadge agent={task.agent} />
              <code className="font-mono text-xs">{shortId(task.id)}</code>
              {task.retry_of && (
                <Button
                  variant="link"
                  size="xs"
                  className="h-auto p-0"
                  onClick={() => onSelect(task.retry_of!)}
                >
                  reenvio de {shortId(task.retry_of)}
                </Button>
              )}
            </div>
          </div>
          {isTerminal(task.status) ? (
            <Button
              variant="outline"
              disabled={busy}
              onClick={() =>
                act(async () => onRetried(await api.retry(task.id)), "Não foi possível reenviar")
              }
            >
              <RotateCcwIcon /> Reenviar
            </Button>
          ) : (
            <Button
              variant="destructive"
              disabled={busy}
              onClick={() => act(() => api.cancel(task.id), "Não foi possível cancelar")}
            >
              <SquareIcon /> Cancelar
            </Button>
          )}
        </header>

        <dl className="grid grid-cols-2 gap-x-8 gap-y-3 text-sm sm:flex sm:flex-wrap">
          <Meta label="Diretório" value={task.cwd} mono wide />
          <Meta label="Autonomia" value={AUTONOMY_LABEL[task.autonomy]} />
          <Meta label="Modelo" value={task.model || "padrão"} />
          <Meta label="Duração" value={duration(task, now)} />
          {task.cost_usd != null && <Meta label="Custo" value={cost(task.cost_usd)!} />}
        </dl>

        <Collapsible defaultOpen={events.length < 3} key={task.id}>
          <CollapsibleTrigger className="group/prompt text-muted-foreground hover:text-foreground flex items-center gap-1 text-sm">
            <ChevronRightIcon className="size-4 transition-transform group-aria-expanded/prompt:rotate-90" />
            Instruções delegadas
          </CollapsibleTrigger>
          <CollapsibleContent>
            <p className="bg-muted/50 mt-2 rounded-lg border p-3 text-sm leading-relaxed whitespace-pre-wrap">
              {task.prompt}
            </p>
          </CollapsibleContent>
        </Collapsible>

        {isTerminal(task.status) && task.summary && (
          <Card
            size="sm"
            className={cn(
              "ring-1",
              task.status === "completed" ? "ring-completed/40" : "ring-failed/40",
            )}
          >
            <CardHeader>
              <CardTitle className="text-muted-foreground text-xs font-medium tracking-wide uppercase">
                {task.status === "completed" ? "Resultado" : "Motivo"}
              </CardTitle>
            </CardHeader>
            <CardContent className="max-h-72 overflow-y-auto">
              <Markdown text={task.summary} />
            </CardContent>
          </Card>
        )}

        <Separator />

        <div className="flex items-center justify-between">
          <h3 className="text-muted-foreground text-xs font-medium tracking-wide uppercase">
            Atividade
          </h3>
          <div className="flex items-center gap-2">
            <Switch id="technical" size="sm" checked={technical} onCheckedChange={setTechnical} />
            <Label htmlFor="technical" className="text-muted-foreground text-xs font-normal">
              Detalhes técnicos
            </Label>
          </div>
        </div>

        <div className="pb-8">
          <Timeline events={events} running={running} showTechnical={technical} />
        </div>
      </div>
    </section>
  );
}

function Meta({
  label,
  value,
  mono,
  wide,
}: {
  label: string;
  value: string;
  mono?: boolean;
  wide?: boolean;
}) {
  return (
    <div className={cn("min-w-0", wide && "col-span-2 sm:max-w-md")}>
      <dt className="text-muted-foreground text-xs">{label}</dt>
      <dd className={cn("mt-0.5 truncate tabular-nums", mono && "font-mono text-xs leading-5")} title={value}>
        {value}
      </dd>
    </div>
  );
}
